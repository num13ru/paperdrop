//! Native application orchestration.
//!
//! Display and touch remain on the calling thread. Radio, network and file I/O
//! run on one independent Tokio worker so E-Ink waits cannot delay reception.

use std::io;

use crate::config::Config;

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::thread;
    use std::time::{Duration, Instant};

    use kindle_ui::display::{Display, Rect};
    use kindle_ui::input::Touch;
    use kindle_ui::power::{PowerEvent, PowerMonitor};
    use kindle_ui::wait::{EventNotifier, EventWait};
    use kindle_ui::window::Window;
    use tokio::sync::mpsc;

    use crate::app::{App, AppEvent, Layout, Phase, UiAction};
    use crate::ui::{Frame, Renderer};
    use crate::{radio, receiver};

    const IDLE_FRAME: Duration = Duration::from_millis(500);
    const PROGRESS_FRAME: Duration = Duration::from_millis(500);
    const PROGRESS_REFRESH: Duration = Duration::from_millis(300);

    #[derive(Clone)]
    struct EventPublisher {
        events: mpsc::UnboundedSender<AppEvent>,
        notifier: EventNotifier,
    }

    impl EventPublisher {
        fn send(&self, event: AppEvent) {
            if self.events.send(event).is_ok()
                && let Err(error) = self.notifier.notify()
            {
                eprintln!("paperdrop: UI notification failed: {error}");
            }
        }
    }

    pub fn run(config: Config) -> io::Result<()> {
        // On startup errors, let Display restore its snapshot before the cover closes.
        let mut window;
        let mut display = Display::open().map_err(io::Error::other)?;
        let width = display.info().width;
        let height = display.info().height;
        let mut renderer = Renderer::new()?;
        let mut frame = Frame::new(width, height)?;
        window = match Window::open(width, height) {
            Ok(window) => Some(window),
            Err(error) => {
                display.leave_for_firmware();
                return Err(io::Error::other(format!("open Kindle X11 cover: {error}")));
            }
        };
        eprintln!("paperdrop: mapped backgroundless Kindle X11 cover ({width}x{height})");
        let startup = (|| -> io::Result<(Touch, EventWait, EventNotifier)> {
            let touch = Touch::open_exclusive(width, height).map_err(io::Error::other)?;
            let (wait, notifier) = EventWait::new(touch.raw_fd())?;
            Ok((touch, wait, notifier))
        })();
        let (mut touch, wait, notifier) = match startup {
            Ok(started) => started,
            Err(error) => {
                show_startup_error(&mut display, &mut renderer, &mut frame, &config, &error);
                return Err(error);
            }
        };

        let mut app = App::new(config.receiver_name.clone());
        present(&mut display, &mut renderer, &mut frame, &app, None)?;
        let (actions, action_rx) = mpsc::unbounded_channel();
        let (events, event_rx) = mpsc::unbounded_channel();
        let publisher = EventPublisher {
            events,
            notifier: notifier.clone(),
        };
        let worker_config = config.clone();
        let worker_notifier = notifier.clone();
        let worker_actions = actions.clone();
        let worker_publisher = publisher.clone();
        let worker = thread::Builder::new()
            .name("paperdrop-receiver".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .and_then(|runtime| {
                        runtime.block_on(run_receiver(
                            worker_config,
                            action_rx,
                            worker_actions,
                            worker_publisher.clone(),
                        ))
                    });
                match &result {
                    Ok(()) => worker_publisher.send(AppEvent::Exited),
                    Err(error) => worker_publisher.send(AppEvent::Failed {
                        message: error.to_string(),
                        fatal: true,
                    }),
                }
                drop(worker_publisher);
                let _ = worker_notifier.notify();
                result
            })?;
        drop(publisher);

        let mut power = match PowerMonitor::start() {
            Ok(power) => Some(power),
            Err(error) => {
                eprintln!("paperdrop: power observation unavailable: {error:#}");
                None
            }
        };
        let mut leave_for_firmware = false;
        let loop_result = event_loop(
            &mut app,
            &mut display,
            &mut renderer,
            &mut frame,
            &mut touch,
            &wait,
            event_rx,
            &actions,
            &mut power,
            &mut window,
            &mut leave_for_firmware,
        );
        if loop_result.is_err() {
            let _ = actions.send(UiAction::Exit {
                cancel_transfer: true,
            });
        }
        drop(actions);
        let worker_result = worker
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("receiver worker panicked")));
        let touch_result = touch.release();
        let display_result = if leave_for_firmware {
            display.leave_for_firmware();
            Ok(())
        } else {
            display.restore().map_err(io::Error::other)
        };
        drop(window);
        combine(
            loop_result,
            combine(worker_result, combine(touch_result, display_result)),
        )
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "Explicit single-owner UI resources"
    )]
    fn event_loop(
        app: &mut App,
        display: &mut Display,
        renderer: &mut Renderer,
        frame: &mut Frame,
        touch: &mut Touch,
        wait: &EventWait,
        mut events: mpsc::UnboundedReceiver<AppEvent>,
        actions: &mpsc::UnboundedSender<UiAction>,
        power: &mut Option<PowerMonitor>,
        window: &mut Option<Window>,
        leave_for_firmware: &mut bool,
    ) -> io::Result<()> {
        let mut full_redraw = false;
        let mut progress_dirty = false;
        let mut last_idle_frame = Instant::now();
        let mut last_progress = Instant::now()
            .checked_sub(PROGRESS_REFRESH)
            .unwrap_or_else(Instant::now);
        let mut worker_done = false;
        let mut worker_error = None;
        loop {
            let now = Instant::now();
            let mut deadline = app.next_deadline();
            if app.phase() == Phase::Discoverable {
                deadline = earliest(deadline, last_idle_frame + IDLE_FRAME);
            }
            if app.phase() == Phase::Receiving && app.progress.expected_bytes.is_none() {
                deadline = earliest(deadline, now + PROGRESS_FRAME);
            }
            if progress_dirty {
                deadline = earliest(deadline, last_progress + PROGRESS_REFRESH);
            }
            let ready = wait.wait_with_window(
                deadline,
                power.as_ref().map(PowerMonitor::fd),
                window.as_ref().map(Window::fd),
            )?;
            if ready.power.is_some() {
                let event = power
                    .as_mut()
                    .expect("power readiness requires a monitor")
                    .read_event()
                    .map_err(io::Error::other)?;
                *power = None;
                if event == PowerEvent::EnteringSleep {
                    *leave_for_firmware = true;
                    window.take();
                    touch.release()?;
                    app.apply(AppEvent::Stopping, Instant::now());
                    let _ = actions.send(UiAction::Exit {
                        cancel_transfer: true,
                    });
                    full_redraw = false;
                }
            }
            if ready.window.any() {
                let surface = window.as_mut().expect("X11 readiness requires a window");
                match surface.events() {
                    Ok(events)
                        if !events.lost
                            && !ready.window.error
                            && !ready.window.hung_up
                            && !ready.window.invalid =>
                    {
                        full_redraw |= events.exposed;
                    }
                    outcome => {
                        *leave_for_firmware = true;
                        window.take();
                        if let Err(error) = touch.release() {
                            eprintln!("paperdrop: release touch after losing X11 cover: {error}");
                        }
                        return Err(outcome.err().unwrap_or_else(|| {
                            io::Error::new(io::ErrorKind::BrokenPipe, "Kindle X11 cover was lost")
                        }));
                    }
                }
            }
            if !*leave_for_firmware && ready.input.any() {
                if ready.input.readable {
                    for input in touch.drain()? {
                        let before = (app.phase(), app.confirm_exit);
                        let previous_press = app.pressed_control();
                        let action = app.handle_touch(input, frame.width(), frame.height());
                        let pressed = app.pressed_control();
                        if before != (app.phase(), app.confirm_exit) {
                            full_redraw = true;
                        }
                        if previous_press != pressed && (!full_redraw || pressed.is_some()) {
                            // Paint both edges even when a short tap arrives in one drain.
                            let layout = Layout::new(frame.width(), frame.height());
                            let region = match (previous_press, pressed, full_redraw) {
                                (Some(control), None, false) | (None, Some(control), false) => {
                                    Some(layout.button_rect(control))
                                }
                                _ => None,
                            };
                            present(display, renderer, frame, app, region)?;
                        }
                        if let Some(action) = action {
                            if matches!(action, UiAction::Exit { .. }) && worker_done {
                                return worker_error.map_or(Ok(()), Err);
                            }
                            actions.send(action).map_err(|_| {
                                io::Error::new(io::ErrorKind::BrokenPipe, "receiver worker closed")
                            })?;
                            full_redraw = true;
                        }
                    }
                }
                if ready.input.error || ready.input.hung_up || ready.input.invalid {
                    return Err(io::Error::new(
                        io::ErrorKind::BrokenPipe,
                        "touch input became unavailable",
                    ));
                }
            }
            if ready.notified || worker_done {
                loop {
                    match events.try_recv() {
                        Ok(event) => {
                            if matches!(event, AppEvent::Exited) {
                                app.apply(event, Instant::now());
                                return Ok(());
                            }
                            if let AppEvent::Failed {
                                message,
                                fatal: true,
                            } = &event
                            {
                                worker_error = Some(io::Error::other(message.clone()));
                            }
                            let file_changed = match &event {
                                AppEvent::Progress(progress) => {
                                    progress.file_index != app.progress.file_index
                                }
                                _ => false,
                            };
                            let is_progress = matches!(event, AppEvent::Progress(_));
                            app.apply(event, Instant::now());
                            if is_progress && !file_changed {
                                progress_dirty = true;
                            } else {
                                full_redraw = true;
                                progress_dirty = false;
                            }
                        }
                        Err(mpsc::error::TryRecvError::Empty) => break,
                        Err(mpsc::error::TryRecvError::Disconnected) => {
                            worker_done = true;
                            if app.phase() != Phase::Exited && worker_error.is_none() {
                                worker_error = Some(io::Error::other(
                                    "receiver worker stopped without a completion event",
                                ));
                                app.apply(
                                    AppEvent::Failed {
                                        message: "Receiver stopped unexpectedly".into(),
                                        fatal: true,
                                    },
                                    Instant::now(),
                                );
                                full_redraw = true;
                            }
                            break;
                        }
                    }
                }
            }
            let before_tick = (app.phase(), app.pressed_control());
            if let Some(action) = app.tick(Instant::now()) {
                if matches!(action, UiAction::Exit { .. }) && worker_done {
                    return worker_error.map_or(Ok(()), Err);
                }
                actions.send(action).map_err(|_| {
                    io::Error::new(io::ErrorKind::BrokenPipe, "receiver worker closed")
                })?;
            }
            if (app.phase(), app.pressed_control()) != before_tick {
                full_redraw = true;
            }

            if *leave_for_firmware {
                full_redraw = false;
                progress_dirty = false;
                continue;
            }
            if full_redraw {
                present(display, renderer, frame, app, None)?;
                full_redraw = false;
                progress_dirty = false;
                last_progress = Instant::now();
                last_idle_frame = last_progress;
            } else if Instant::now() >= last_idle_frame + IDLE_FRAME && app.advance_animation() {
                let region = Layout::new(frame.width(), frame.height()).animation;
                present(display, renderer, frame, app, Some(region))?;
                last_idle_frame = Instant::now();
            } else {
                progress_dirty |= app.advance_indeterminate();
                if progress_dirty && last_progress.elapsed() >= PROGRESS_REFRESH {
                    let region = Layout::new(frame.width(), frame.height()).progress;
                    present(display, renderer, frame, app, Some(region))?;
                    progress_dirty = false;
                    last_progress = Instant::now();
                }
            }
        }
    }

    fn earliest(left: Option<Instant>, right: Instant) -> Option<Instant> {
        Some(left.map_or(right, |left| left.min(right)))
    }

    fn screen(frame: &Frame) -> Rect {
        Rect {
            x: 0,
            y: 0,
            width: u32::from(frame.width()),
            height: u32::from(frame.height()),
        }
    }

    fn present(
        display: &mut Display,
        renderer: &mut Renderer,
        frame: &mut Frame,
        app: &App,
        region: Option<Rect>,
    ) -> io::Result<()> {
        renderer.render(app, frame)?;
        display
            .present_changed(
                frame.pixels(),
                frame.stride(),
                region.unwrap_or_else(|| screen(frame)),
            )
            .map_err(io::Error::other)
    }

    async fn run_receiver(
        config: Config,
        actions: mpsc::UnboundedReceiver<UiAction>,
        action_sender: mpsc::UnboundedSender<UiAction>,
        publisher: EventPublisher,
    ) -> io::Result<()> {
        publisher.send(AppEvent::RadioPreparing);
        forward_signals(action_sender);
        let mut native = config
            .native_radio_enabled
            .then(radio::NativeSession::prepare_interactive)
            .transpose()?;
        let result = match radio::start_pw6(&config, native.as_ref()).await {
            Err(blocked) => Err(io::Error::other(format!(
                "native radio unavailable ({:?}): {}",
                blocked.reason, blocked.detail
            ))),
            Ok(mut transport) => {
                let (receiver_events, mut receiver_event_rx) = mpsc::unbounded_channel();
                let forwarder = publisher.clone();
                tokio::spawn(async move {
                    while let Some(event) = receiver_event_rx.recv().await {
                        forwarder.send(event);
                    }
                });
                let result = tokio::select! {
                    result = receiver::serve_controlled(
                        &config,
                        "paperdrop0",
                        config.app_idle_seconds,
                        actions,
                        receiver_events,
                    ) => result,
                    result = transport.wait() => result,
                    result = async {
                        loop {
                            if let Some(native) = &mut native {
                                native.maintain_interactive()?;
                            }
                            tokio::time::sleep(Duration::from_secs(1)).await;
                        }
                        #[allow(unreachable_code)]
                        { Ok::<(), io::Error>(()) }
                    } => result,
                };
                result.and(transport.stop().await)
            }
        };
        let restored = match native {
            Some(native) => native.cleanup(),
            None => Ok(()),
        };
        result.and(restored)
    }

    fn forward_signals(actions: mpsc::UnboundedSender<UiAction>) {
        for kind in [
            tokio::signal::unix::SignalKind::interrupt(),
            tokio::signal::unix::SignalKind::terminate(),
        ] {
            let actions = actions.clone();
            tokio::spawn(async move {
                if let Ok(mut signal) = tokio::signal::unix::signal(kind) {
                    signal.recv().await;
                    let _ = actions.send(UiAction::Exit {
                        cancel_transfer: true,
                    });
                }
            });
        }
    }

    fn show_startup_error(
        display: &mut Display,
        renderer: &mut Renderer,
        frame: &mut Frame,
        config: &Config,
        error: &io::Error,
    ) {
        let mut app = App::new(config.receiver_name.clone());
        app.apply(
            AppEvent::Failed {
                message: error.to_string(),
                fatal: true,
            },
            Instant::now(),
        );
        if let Err(display_error) = present(display, renderer, frame, &app, None) {
            eprintln!("paperdrop: could not display startup error: {display_error}");
        } else {
            thread::sleep(Duration::from_secs(3));
        }
        if let Err(restore_error) = display.restore() {
            eprintln!("paperdrop: startup display restoration failed: {restore_error:#}");
        }
    }

    fn combine(first: io::Result<()>, second: io::Result<()>) -> io::Result<()> {
        match (first, second) {
            (Err(error), Err(other)) => {
                eprintln!("paperdrop: additional cleanup failure: {other}");
                Err(error)
            }
            (Err(error), _) => Err(error),
            (_, Err(error)) => Err(error),
            (Ok(()), Ok(())) => Ok(()),
        }
    }
}

#[cfg(target_os = "linux")]
pub use platform::run;

#[cfg(not(target_os = "linux"))]
pub fn run(_config: Config) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the native application requires Kindle Linux",
    ))
}
