//! Application state and touch dispatch, independent of radio and display I/O.

use std::time::{Duration, Instant};

use kindle_ui::display::Rect;
use kindle_ui::input::{Point, TouchEvent};

pub const RESPONSE_TIMEOUT: Duration = Duration::from_secs(15);
pub const RESULT_VISIBLE: Duration = Duration::from_secs(3);
pub(crate) const IDLE_RING_COUNT: u8 = 5;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Starting,
    PreparingRadio,
    Discoverable,
    IncomingTransfer,
    Receiving,
    Finalizing,
    Completed,
    TransferFailed,
    Stopping,
    FatalError,
    Exited,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OfferedFile {
    pub name: String,
    pub size: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConflictPolicy {
    KeepBoth,
    ReplaceExisting,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileConflict {
    pub name: String,
    pub keep_both_name: String,
    pub replaceable: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IncomingTransfer {
    pub id: u64,
    pub sender: String,
    pub files: Vec<OfferedFile>,
    pub total_bytes: Option<u64>,
    pub acceptable: bool,
    pub rejection_reason: Option<String>,
    pub conflicts: Vec<FileConflict>,
}

impl IncomingTransfer {
    pub(crate) fn can_replace(&self) -> bool {
        self.conflicts.iter().any(|conflict| conflict.replaceable)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TransferProgress {
    pub received_bytes: u64,
    pub expected_bytes: Option<u64>,
    pub current_file: Option<String>,
    pub file_index: Option<usize>,
    pub file_count: usize,
}

impl TransferProgress {
    pub fn percent(&self) -> Option<u8> {
        let expected = self.expected_bytes.filter(|total| *total > 0)?;
        let percent = (u128::from(self.received_bytes) * 100 / u128::from(expected)).min(100);
        Some(percent as u8)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompletedTransfer {
    pub files: Vec<String>,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AppEvent {
    RadioPreparing,
    Discoverable,
    Incoming(IncomingTransfer),
    TransferStarted,
    Progress(TransferProgress),
    Finalizing,
    Completed(CompletedTransfer),
    TransferDeclined,
    Failed { message: String, fatal: bool },
    Stopping,
    Exited,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UiAction {
    Accept(u64),
    Resolve(u64, ConflictPolicy),
    Decline(u64),
    Exit { cancel_transfer: bool },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Control {
    Accept,
    KeepBoth,
    ReplaceExisting,
    Decline,
    Exit,
    ContinueReceiving,
    CancelAndExit,
}

#[derive(Clone, Copy, Debug)]
struct PressedControl {
    control: Control,
    generation: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub animation: Rect,
    pub progress: Rect,
    decline: Rect,
    accept: Rect,
    keep_both: Rect,
    continue_receiving: Rect,
    cancel_and_exit: Rect,
    exit: Rect,
}

impl Layout {
    pub fn new(width: u16, height: u16) -> Self {
        let width = u32::from(width);
        let height = u32::from(height);
        let margin = (width / 16).clamp(16, 72);
        let footer_height = (height / 16).clamp(64, 104);
        let exit = Rect {
            x: margin,
            y: height.saturating_sub(margin + footer_height),
            width: width.saturating_sub(margin * 2),
            height: footer_height,
        };
        let action_y = exit.y.saturating_sub(footer_height + 24);
        let action_width = exit.width.saturating_sub(24) / 2;
        let ring = (width.min(height) / 3).clamp(160, 360);
        Self {
            animation: Rect {
                x: (width - ring) / 2,
                y: (height / 5).min(height.saturating_sub(ring)),
                width: ring,
                height: ring,
            },
            progress: Rect {
                x: margin,
                y: height / 2,
                width: exit.width,
                height: 260,
            },
            decline: Rect {
                x: margin,
                y: action_y,
                width: action_width,
                height: footer_height,
            },
            accept: Rect {
                x: margin + action_width + 24,
                y: action_y,
                width: action_width,
                height: footer_height,
            },
            keep_both: Rect {
                x: margin,
                y: action_y.saturating_sub(footer_height + 20),
                width: exit.width,
                height: footer_height,
            },
            continue_receiving: Rect {
                x: margin,
                y: action_y.saturating_sub(footer_height + 20),
                width: exit.width,
                height: footer_height,
            },
            cancel_and_exit: Rect {
                x: margin,
                y: action_y,
                width: exit.width,
                height: footer_height,
            },
            exit,
        }
    }

    pub(crate) fn button_rect(self, control: Control) -> Rect {
        match control {
            Control::Accept => self.accept,
            Control::KeepBoth => self.keep_both,
            Control::ReplaceExisting => self.accept,
            Control::Decline => self.decline,
            Control::Exit => self.exit,
            Control::ContinueReceiving => self.continue_receiving,
            Control::CancelAndExit => self.cancel_and_exit,
        }
    }

    fn control_at(self, app: &App, point: Point) -> Option<Control> {
        let point = Point {
            x: point.x.min(u16::MAX - 1),
            y: point.y.min(u16::MAX - 1),
        };
        let hits = |control| contains(self.button_rect(control), point);
        if app.confirm_exit {
            if hits(Control::ContinueReceiving) {
                return Some(Control::ContinueReceiving);
            }
            if hits(Control::CancelAndExit) {
                return Some(Control::CancelAndExit);
            }
            return hits(Control::Exit).then_some(Control::Exit);
        }
        if app.phase == Phase::IncomingTransfer && app.answered.is_none() {
            if hits(Control::Decline) {
                return Some(Control::Decline);
            }
            if let Some(incoming) = app.incoming.as_ref().filter(|incoming| incoming.acceptable) {
                if incoming.conflicts.is_empty() && hits(Control::Accept) {
                    return Some(Control::Accept);
                }
                if !incoming.conflicts.is_empty() && hits(Control::KeepBoth) {
                    return Some(Control::KeepBoth);
                }
                if incoming.can_replace() && hits(Control::ReplaceExisting) {
                    return Some(Control::ReplaceExisting);
                }
            }
        }
        (app.phase != Phase::Stopping && app.phase != Phase::Exited && hits(Control::Exit))
            .then_some(Control::Exit)
    }
}

fn contains(rect: Rect, point: Point) -> bool {
    let x = u32::from(point.x);
    let y = u32::from(point.y);
    x >= rect.x
        && y >= rect.y
        && x < rect.x.saturating_add(rect.width)
        && y < rect.y.saturating_add(rect.height)
}

pub(crate) enum Screen<'a> {
    Starting,
    PreparingRadio,
    Discoverable(DiscoverableScreen<'a>),
    Incoming(Option<&'a IncomingTransfer>),
    Receiving {
        progress: &'a TransferProgress,
        frame: u8,
    },
    Finalizing,
    Completed(Option<&'a CompletedTransfer>),
    TransferFailed(Option<&'a str>),
    FatalError(Option<&'a str>),
    Stopping,
    Exited,
    ConfirmExit,
}

pub(crate) struct DiscoverableScreen<'a> {
    pub receiver_name: &'a str,
    pub animation_frame: u8,
    pub last_received: Option<&'a CompletedTransfer>,
}

pub struct App {
    phase: Phase,
    receiver_name: String,
    incoming: Option<IncomingTransfer>,
    progress: TransferProgress,
    last_received: Option<CompletedTransfer>,
    message: Option<String>,
    confirm_exit: bool,
    animation_frame: u8,
    progress_frame: u8,
    pub exit_error: Option<String>,
    answered: Option<bool>,
    deadline: Option<Instant>,
    pressed: Option<PressedControl>,
    generation: u64,
}

impl App {
    pub fn new(receiver_name: impl Into<String>) -> Self {
        Self {
            phase: Phase::Starting,
            receiver_name: receiver_name.into(),
            incoming: None,
            progress: TransferProgress::default(),
            last_received: None,
            message: None,
            confirm_exit: false,
            animation_frame: 0,
            progress_frame: 0,
            exit_error: None,
            answered: None,
            deadline: None,
            pressed: None,
            generation: 0,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn receiver_name(&self) -> &str {
        &self.receiver_name
    }

    pub(crate) fn screen(&self) -> Screen<'_> {
        if self.confirm_exit {
            return Screen::ConfirmExit;
        }
        match self.phase {
            Phase::Starting => Screen::Starting,
            Phase::PreparingRadio => Screen::PreparingRadio,
            Phase::Discoverable => Screen::Discoverable(DiscoverableScreen {
                receiver_name: self.receiver_name(),
                animation_frame: self.animation_frame,
                last_received: self.last_received.as_ref(),
            }),
            Phase::IncomingTransfer => Screen::Incoming(self.incoming.as_ref()),
            Phase::Receiving => Screen::Receiving {
                progress: &self.progress,
                frame: self.progress_frame,
            },
            Phase::Finalizing => Screen::Finalizing,
            Phase::Completed => Screen::Completed(self.last_received.as_ref()),
            Phase::TransferFailed => Screen::TransferFailed(self.message.as_deref()),
            Phase::FatalError => Screen::FatalError(self.message.as_deref()),
            Phase::Stopping => Screen::Stopping,
            Phase::Exited => Screen::Exited,
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn is_confirming_exit(&self) -> bool {
        self.confirm_exit
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn progress_file_changed(&self, progress: &TransferProgress) -> bool {
        progress.file_index != self.progress.file_index
    }

    pub(crate) fn has_indeterminate_progress(&self) -> bool {
        self.phase == Phase::Receiving && self.progress.expected_bytes.is_none()
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.deadline
    }

    pub fn apply(&mut self, event: AppEvent, now: Instant) {
        match event {
            AppEvent::RadioPreparing => self.set_phase(Phase::PreparingRadio),
            AppEvent::Discoverable => {
                self.incoming = None;
                self.answered = None;
                self.progress = TransferProgress::default();
                self.message = None;
                self.deadline = None;
                self.set_phase(Phase::Discoverable);
            }
            AppEvent::Incoming(incoming) => {
                if !matches!(
                    self.phase,
                    Phase::Discoverable | Phase::Completed | Phase::TransferFailed
                ) {
                    return;
                }
                self.answered = None;
                self.deadline = Some(now + RESPONSE_TIMEOUT);
                self.incoming = Some(incoming);
                self.set_phase(Phase::IncomingTransfer);
            }
            AppEvent::TransferStarted => {
                let expected_bytes = self
                    .incoming
                    .as_ref()
                    .and_then(|incoming| incoming.total_bytes);
                let file_count = self
                    .incoming
                    .as_ref()
                    .map_or(0, |incoming| incoming.files.len());
                self.incoming = None;
                self.answered = None;
                self.deadline = None;
                self.progress = TransferProgress {
                    expected_bytes,
                    file_count,
                    ..TransferProgress::default()
                };
                self.message = None;
                self.set_phase(Phase::Receiving);
            }
            AppEvent::Progress(progress) => {
                if self.phase == Phase::Receiving {
                    self.progress = progress;
                }
            }
            AppEvent::Finalizing => {
                self.deadline = None;
                self.set_phase(Phase::Finalizing);
            }
            AppEvent::Completed(completed) => {
                self.last_received = Some(completed);
                self.deadline = Some(now + RESULT_VISIBLE);
                self.set_phase(Phase::Completed);
            }
            AppEvent::TransferDeclined => {
                self.incoming = None;
                self.answered = None;
                self.deadline = None;
                self.message = Some("Transfer declined".into());
                self.set_phase(Phase::Discoverable);
            }
            AppEvent::Failed { message, fatal } => {
                self.message = Some(message);
                self.deadline = (!fatal).then_some(now + RESULT_VISIBLE);
                self.set_phase(if fatal {
                    Phase::FatalError
                } else {
                    Phase::TransferFailed
                });
            }
            AppEvent::Stopping => self.set_phase(Phase::Stopping),
            AppEvent::Exited => {
                self.deadline = None;
                self.set_phase(Phase::Exited);
            }
        }
    }

    pub(crate) fn pressed_control(&self) -> Option<Control> {
        self.pressed.map(|pressed| pressed.control)
    }

    pub fn handle_touch(&mut self, event: TouchEvent, width: u16, height: u16) -> Option<UiAction> {
        match event {
            TouchEvent::Cancel => {
                self.pressed = None;
                None
            }
            TouchEvent::Press(point) => {
                self.pressed = Layout::new(width, height)
                    .control_at(self, point)
                    .map(|control| PressedControl {
                        control,
                        generation: self.generation,
                    });
                None
            }
            TouchEvent::Release(point) => {
                let pressed = self.pressed.take()?;
                if pressed.generation != self.generation {
                    return None;
                }
                let control = Layout::new(width, height).control_at(self, point)?;
                if control != pressed.control {
                    return None;
                }
                self.activate(control)
            }
        }
    }

    pub fn tick(&mut self, now: Instant) -> Option<UiAction> {
        let deadline = self.deadline?;
        if now < deadline {
            return None;
        }
        match self.phase {
            Phase::IncomingTransfer if self.answered.is_none() => {
                let id = self.incoming.as_ref()?.id;
                self.answered = Some(false);
                self.invalidate_touch();
                Some(UiAction::Decline(id))
            }
            Phase::Completed | Phase::TransferFailed => {
                self.apply(AppEvent::Discoverable, now);
                None
            }
            _ => None,
        }
    }

    pub fn advance_animation(&mut self) -> bool {
        if self.phase != Phase::Discoverable {
            return false;
        }
        self.animation_frame = (self.animation_frame + 1) % IDLE_RING_COUNT;
        true
    }

    pub fn advance_indeterminate(&mut self) -> bool {
        if !self.has_indeterminate_progress() {
            return false;
        }
        self.progress_frame = (self.progress_frame + 1) % 6;
        true
    }

    fn activate(&mut self, control: Control) -> Option<UiAction> {
        match control {
            Control::Accept | Control::KeepBoth | Control::ReplaceExisting => {
                let incoming = self.incoming.as_ref()?;
                if !incoming.acceptable || self.answered.is_some() {
                    return None;
                }
                let id = incoming.id;
                self.answered = Some(true);
                self.invalidate_touch();
                Some(match control {
                    Control::KeepBoth => UiAction::Resolve(id, ConflictPolicy::KeepBoth),
                    Control::ReplaceExisting => {
                        UiAction::Resolve(id, ConflictPolicy::ReplaceExisting)
                    }
                    _ => UiAction::Accept(id),
                })
            }
            Control::Decline => {
                let incoming = self.incoming.as_ref()?;
                if self.answered.is_some() {
                    return None;
                }
                let id = incoming.id;
                self.answered = Some(false);
                self.invalidate_touch();
                Some(UiAction::Decline(id))
            }
            Control::ContinueReceiving => {
                self.confirm_exit = false;
                self.invalidate_touch();
                None
            }
            Control::CancelAndExit => self.begin_stop(true),
            Control::Exit if self.confirm_exit => self.begin_stop(true),
            Control::Exit => {
                if self.phase == Phase::Receiving {
                    self.confirm_exit = true;
                    self.invalidate_touch();
                    None
                } else {
                    self.begin_stop(self.phase == Phase::IncomingTransfer)
                }
            }
        }
    }

    fn begin_stop(&mut self, cancel_transfer: bool) -> Option<UiAction> {
        if self.phase == Phase::Stopping || self.phase == Phase::Exited {
            return None;
        }
        self.confirm_exit = false;
        self.set_phase(Phase::Stopping);
        Some(UiAction::Exit { cancel_transfer })
    }

    fn set_phase(&mut self, phase: Phase) {
        if self.phase != phase {
            self.phase = phase;
            self.confirm_exit = false;
            self.invalidate_touch();
        }
    }

    fn invalidate_touch(&mut self) {
        self.pressed = None;
        self.generation = self.generation.wrapping_add(1);
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn incoming(id: u64) -> IncomingTransfer {
        IncomingTransfer {
            id,
            sender: "MacBook".into(),
            files: vec![OfferedFile {
                name: "book.epub".into(),
                size: Some(1000),
            }],
            total_bytes: Some(1000),
            acceptable: true,
            rejection_reason: None,
            conflicts: Vec::new(),
        }
    }

    fn discoverable() -> App {
        let mut app = App::new("PaperDrop");
        app.apply(AppEvent::RadioPreparing, Instant::now());
        app.apply(AppEvent::Discoverable, Instant::now());
        app
    }

    fn tap(app: &mut App, rect: Rect) -> Option<UiAction> {
        let point = Point {
            x: u16::try_from(rect.x + rect.width / 2).unwrap(),
            y: u16::try_from(rect.y + rect.height / 2).unwrap(),
        };
        assert_eq!(app.handle_touch(TouchEvent::Press(point), 1272, 1696), None);
        app.handle_touch(TouchEvent::Release(point), 1272, 1696)
    }

    #[test]
    fn transfer_lifecycle_supports_sequential_files() {
        let now = Instant::now();
        let mut app = discoverable();
        app.apply(AppEvent::Incoming(incoming(4)), now);
        app.apply(AppEvent::TransferStarted, now);
        app.apply(
            AppEvent::Progress(TransferProgress {
                received_bytes: 500,
                expected_bytes: Some(1000),
                current_file: Some("book.epub".into()),
                file_index: Some(1),
                file_count: 1,
            }),
            now,
        );
        assert_eq!(app.progress.percent(), Some(50));
        app.apply(AppEvent::Finalizing, now);
        let completed = CompletedTransfer {
            files: vec!["book.epub".into()],
            total_bytes: 1000,
        };
        app.apply(AppEvent::Completed(completed.clone()), now);
        assert_eq!(app.phase(), Phase::Completed);
        app.apply(AppEvent::Discoverable, now + RESULT_VISIBLE);
        assert_eq!(app.last_received, Some(completed));
        app.apply(AppEvent::Incoming(incoming(5)), now + RESULT_VISIBLE);
        assert_eq!(app.phase(), Phase::IncomingTransfer);
    }

    #[test]
    fn accept_and_decline_require_matched_release_and_suppress_duplicates() {
        let mut app = discoverable();
        app.apply(AppEvent::Incoming(incoming(8)), Instant::now());
        let layout = Layout::new(1272, 1696);
        assert_eq!(tap(&mut app, layout.accept), Some(UiAction::Accept(8)));
        assert_eq!(tap(&mut app, layout.accept), None);
        app.apply(AppEvent::TransferStarted, Instant::now());
        assert_eq!(app.phase(), Phase::Receiving);

        let mut app = discoverable();
        app.apply(AppEvent::Incoming(incoming(9)), Instant::now());
        assert_eq!(
            tap(&mut app, Layout::new(1272, 1696).decline),
            Some(UiAction::Decline(9))
        );
        assert_eq!(tap(&mut app, Layout::new(1272, 1696).decline), None);
    }

    #[test]
    fn cancelled_and_stale_contacts_do_not_activate_controls() {
        let now = Instant::now();
        let mut app = discoverable();
        app.apply(AppEvent::Incoming(incoming(10)), now);
        let layout = Layout::new(1272, 1696);
        let point = Point {
            x: (layout.accept.x + 10) as u16,
            y: (layout.accept.y + 10) as u16,
        };
        app.handle_touch(TouchEvent::Press(point), 1272, 1696);
        assert_eq!(app.handle_touch(TouchEvent::Cancel, 1272, 1696), None);
        assert_eq!(
            app.handle_touch(TouchEvent::Release(point), 1272, 1696),
            None
        );

        app.handle_touch(TouchEvent::Press(point), 1272, 1696);
        app.apply(
            AppEvent::Failed {
                message: "sender cancelled".into(),
                fatal: false,
            },
            now,
        );
        assert_eq!(
            app.handle_touch(TouchEvent::Release(point), 1272, 1696),
            None
        );
    }

    #[test]
    fn unsupported_accept_never_enters_the_pressed_state() {
        let mut app = discoverable();
        let mut offer = incoming(10);
        offer.acceptable = false;
        app.apply(AppEvent::Incoming(offer), Instant::now());
        let layout = Layout::new(1272, 1696);
        assert_eq!(tap(&mut app, layout.accept), None);
        assert_eq!(app.pressed_control(), None);
        let point = Point {
            x: (layout.accept.x + 10) as u16,
            y: (layout.accept.y + 10) as u16,
        };
        assert_eq!(app.handle_touch(TouchEvent::Press(point), 1272, 1696), None);
        assert_eq!(app.pressed_control(), None);
    }

    #[test]
    fn confirmation_expires_with_one_decline() {
        let now = Instant::now();
        let mut app = discoverable();
        app.apply(AppEvent::Incoming(incoming(11)), now);
        assert_eq!(
            app.tick(now + RESPONSE_TIMEOUT - Duration::from_millis(1)),
            None
        );
        assert_eq!(
            app.tick(now + RESPONSE_TIMEOUT),
            Some(UiAction::Decline(11))
        );
        assert_eq!(app.tick(now + RESPONSE_TIMEOUT * 2), None);
    }

    #[test]
    fn conflict_dialog_routes_policy_decline_and_exit() {
        let layout = Layout::new(1272, 1696);
        let mut offer = incoming(21);
        offer.conflicts.push(FileConflict {
            name: "book.epub".into(),
            keep_both_name: "book (1).epub".into(),
            replaceable: true,
        });
        for (rect, action) in [
            (
                layout.keep_both,
                UiAction::Resolve(21, ConflictPolicy::KeepBoth),
            ),
            (
                layout.accept,
                UiAction::Resolve(21, ConflictPolicy::ReplaceExisting),
            ),
            (layout.decline, UiAction::Decline(21)),
            (
                layout.exit,
                UiAction::Exit {
                    cancel_transfer: true,
                },
            ),
        ] {
            let mut app = discoverable();
            app.apply(AppEvent::Incoming(offer.clone()), Instant::now());
            assert_eq!(tap(&mut app, rect), Some(action));
        }
        offer.conflicts[0].replaceable = false;
        let mut app = discoverable();
        app.apply(AppEvent::Incoming(offer), Instant::now());
        assert_eq!(tap(&mut app, layout.accept), None);
        assert_eq!(
            tap(&mut app, layout.keep_both),
            Some(UiAction::Resolve(21, ConflictPolicy::KeepBoth))
        );
    }

    #[test]
    fn exit_is_available_and_idempotent_in_every_interactive_phase() {
        for phase in [
            Phase::Starting,
            Phase::PreparingRadio,
            Phase::Discoverable,
            Phase::IncomingTransfer,
            Phase::Receiving,
            Phase::Finalizing,
            Phase::Completed,
            Phase::TransferFailed,
            Phase::FatalError,
        ] {
            let mut app = discoverable();
            match phase {
                Phase::Starting => app = App::new("PaperDrop"),
                Phase::PreparingRadio => app.apply(AppEvent::RadioPreparing, Instant::now()),
                Phase::IncomingTransfer => {
                    app.apply(AppEvent::Incoming(incoming(12)), Instant::now())
                }
                Phase::Receiving => {
                    app.apply(AppEvent::Incoming(incoming(12)), Instant::now());
                    app.apply(AppEvent::TransferStarted, Instant::now());
                }
                Phase::Finalizing => app.apply(AppEvent::Finalizing, Instant::now()),
                Phase::Completed => app.apply(
                    AppEvent::Completed(CompletedTransfer {
                        files: vec![],
                        total_bytes: 0,
                    }),
                    Instant::now(),
                ),
                Phase::TransferFailed => app.apply(
                    AppEvent::Failed {
                        message: "failed".into(),
                        fatal: false,
                    },
                    Instant::now(),
                ),
                Phase::FatalError => app.apply(
                    AppEvent::Failed {
                        message: "fatal".into(),
                        fatal: true,
                    },
                    Instant::now(),
                ),
                Phase::Discoverable => {}
                _ => unreachable!(),
            }
            let layout = Layout::new(1272, 1696);
            let first = tap(&mut app, layout.exit);
            if phase == Phase::Receiving {
                assert_eq!(first, None);
                assert!(app.confirm_exit);
                assert_eq!(
                    tap(&mut app, layout.cancel_and_exit),
                    Some(UiAction::Exit {
                        cancel_transfer: true
                    })
                );
            } else {
                assert_eq!(
                    first,
                    Some(UiAction::Exit {
                        cancel_transfer: phase == Phase::IncomingTransfer
                    })
                );
            }
            assert_eq!(app.phase(), Phase::Stopping);
            assert_eq!(tap(&mut app, layout.exit), None);
        }
    }

    #[test]
    fn footer_exit_remains_actionable_during_exit_confirmation() {
        let mut app = discoverable();
        app.apply(AppEvent::Incoming(incoming(13)), Instant::now());
        app.apply(AppEvent::TransferStarted, Instant::now());
        let layout = Layout::new(1272, 1696);
        assert_eq!(tap(&mut app, layout.exit), None);
        assert!(app.confirm_exit);
        assert_eq!(
            tap(&mut app, layout.exit),
            Some(UiAction::Exit {
                cancel_transfer: true
            })
        );
    }

    #[test]
    fn unknown_and_zero_totals_are_indeterminate() {
        assert_eq!(
            TransferProgress {
                received_bytes: 10,
                expected_bytes: None,
                ..Default::default()
            }
            .percent(),
            None
        );
        assert_eq!(
            TransferProgress {
                received_bytes: 0,
                expected_bytes: Some(0),
                ..Default::default()
            }
            .percent(),
            None
        );
        assert_eq!(
            TransferProgress {
                received_bytes: 2000,
                expected_bytes: Some(1000),
                ..Default::default()
            }
            .percent(),
            Some(100)
        );
    }

    #[test]
    fn results_return_to_discoverable_and_animation_is_scoped_to_idle() {
        let now = Instant::now();
        let mut app = discoverable();
        assert!(app.advance_animation());
        app.apply(
            AppEvent::Completed(CompletedTransfer {
                files: vec!["a.txt".into()],
                total_bytes: 1,
            }),
            now,
        );
        assert!(!app.advance_animation());
        assert_eq!(app.tick(now + RESULT_VISIBLE), None);
        assert_eq!(app.phase(), Phase::Discoverable);
        assert!(app.advance_animation());
    }

    #[test]
    fn byte_formatting_is_human_readable() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(999), "999 B");
        assert_eq!(format_bytes(1000), "1.0 KB");
        assert_eq!(format_bytes(10_000_000), "10.0 MB");
    }
}
