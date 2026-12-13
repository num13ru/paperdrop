//! Local PaperDrop monochrome renderer and offline state previews.

mod canvas;
mod text;

use std::io;
use std::path::Path;
use std::time::Instant;

use kindle_ui::display::Rect;
use kindle_ui::input::{Point, TouchEvent};

use crate::app::{
    App, AppEvent, CompletedTransfer, Control, DiscoverableScreen, IDLE_RING_COUNT,
    IncomingTransfer, Layout, OfferedFile, Phase, Screen, TransferProgress, format_bytes,
};
use canvas::{BLACK, Canvas, WHITE};
use text::{Align, Font, TextRenderer};

pub use canvas::Canvas as Frame;

pub struct Renderer {
    text: TextRenderer,
}

impl Renderer {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            text: TextRenderer::new()?,
        })
    }

    pub fn render(&mut self, app: &App, canvas: &mut Canvas) -> io::Result<()> {
        canvas.clear();
        let width = canvas.width();
        let height = canvas.height();
        let layout = Layout::new(width, height);
        let title_size = (u32::from(width) / 22).clamp(30, 54) as u16;
        let heading_size = (u32::from(width) / 30).clamp(26, 42) as u16;
        let body_size = (u32::from(width) / 40).clamp(19, 32) as u16;
        let small_size = (u32::from(width) / 52).clamp(16, 24) as u16;
        let exit = layout.button_rect(Control::Exit);
        let margin = exit.x;
        let phase = app.phase();
        let pressed = app.pressed_control();
        let content = Rect {
            x: margin,
            y: u32::from(title_size + small_size + 72),
            width: exit.width,
            height: layout
                .button_rect(Control::Decline)
                .y
                .saturating_sub(u32::from(title_size + small_size + 96)),
        };

        self.text.draw(
            canvas,
            "PaperDrop",
            Rect {
                x: margin,
                y: 20,
                width: content.width,
                height: u32::from(title_size + 12),
            },
            title_size,
            title_size + 8,
            Font::Sans,
            Align::Center,
            1,
            BLACK,
        )?;
        self.text.draw(
            canvas,
            status_label(phase),
            Rect {
                x: margin,
                y: u32::from(title_size + 32),
                width: content.width,
                height: u32::from(small_size + 10),
            },
            small_size,
            small_size + 6,
            Font::Mono,
            Align::Center,
            1,
            BLACK,
        )?;

        match app.screen() {
            Screen::ConfirmExit => {
                self.exit_confirmation(canvas, pressed, layout, content, heading_size, body_size)?
            }
            Screen::Starting => self.message_screen(
                canvas,
                content,
                "Starting PaperDrop",
                "Preparing display and touch input",
                heading_size,
                body_size,
            )?,
            Screen::PreparingRadio => self.message_screen(
                canvas,
                content,
                "Preparing wireless receiver",
                "The previous network and sleep settings will be restored on exit",
                heading_size,
                body_size,
            )?,
            Screen::Discoverable(screen) => self.discoverable(
                canvas,
                screen,
                layout,
                content,
                heading_size,
                body_size,
                small_size,
            )?,
            Screen::Incoming(Some(incoming)) => self.incoming(
                canvas,
                incoming,
                pressed,
                layout,
                content,
                heading_size,
                body_size,
                small_size,
            )?,
            Screen::Incoming(None) => {}
            Screen::Receiving { progress, frame } => self.receiving(
                canvas,
                progress,
                frame,
                layout,
                content,
                heading_size,
                body_size,
            )?,
            Screen::Finalizing => self.message_screen(
                canvas,
                content,
                "Finalizing transfer",
                "Validating and publishing received files",
                heading_size,
                body_size,
            )?,
            Screen::Completed(completed) => {
                self.completed(canvas, completed, content, heading_size, body_size)?
            }
            Screen::TransferFailed(message) | Screen::FatalError(message) => self.message_screen(
                canvas,
                content,
                if phase == Phase::FatalError {
                    "Receiver stopped"
                } else {
                    "Transfer failed"
                },
                message.unwrap_or("No diagnostic detail available"),
                heading_size,
                body_size,
            )?,
            Screen::Stopping => self.message_screen(
                canvas,
                content,
                "Stopping PaperDrop…",
                "Closing AirDrop session\nRestoring Kindle Wi-Fi",
                heading_size,
                body_size,
            )?,
            Screen::Exited => self.message_screen(
                canvas,
                content,
                "PaperDrop exited",
                "Restoring the Kindle interface",
                heading_size,
                body_size,
            )?,
        }

        if phase != Phase::Exited {
            self.button(
                canvas,
                exit,
                "EXIT",
                pressed == Some(Control::Exit),
                body_size,
            )?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments, reason = "Shared explicit layout metrics")]
    fn discoverable(
        &mut self,
        canvas: &mut Canvas,
        screen: DiscoverableScreen<'_>,
        layout: Layout,
        content: Rect,
        heading: u16,
        body: u16,
        small: u16,
    ) -> io::Result<()> {
        let ring = layout.animation;
        let center_x = ring.x + ring.width / 2;
        let center_y = ring.y + ring.height / 2;
        let outer_radius = ring.width.min(ring.height) / 2 - 8;
        let inner_radius = outer_radius * 2 / 5;
        canvas.ring(center_x, center_y, 14, 14)?;
        for index in 0..IDLE_RING_COUNT {
            let ring_radius = inner_radius
                + (outer_radius - inner_radius) * u32::from(index) / u32::from(IDLE_RING_COUNT - 1);
            let thickness = if index == screen.animation_frame {
                8
            } else {
                2
            };
            canvas.ring(center_x, center_y, ring_radius, thickness)?;
        }
        let text_y = ring.y + ring.height + 24;
        self.text.draw(
            canvas,
            "Ready to receive",
            Rect {
                y: text_y,
                height: u32::from(heading + 12),
                ..content
            },
            heading,
            heading + 10,
            Font::Sans,
            Align::Center,
            1,
            BLACK,
        )?;
        self.text.draw(
            canvas,
            &format!("Select {} in AirDrop", screen.receiver_name),
            Rect {
                y: text_y + u32::from(heading + 28),
                height: u32::from(body * 2 + 12),
                ..content
            },
            body,
            body + 8,
            Font::Sans,
            Align::Center,
            2,
            BLACK,
        )?;
        if let Some(last) = screen.last_received {
            let summary = format!(
                "Last received: {} · {}",
                file_summary(&last.files),
                format_bytes(last.total_bytes)
            );
            self.text.draw(
                canvas,
                &summary,
                Rect {
                    y: layout.progress.y + 80,
                    height: u32::from(small * 2 + 8),
                    ..content
                },
                small,
                small + 6,
                Font::Mono,
                Align::Center,
                2,
                BLACK,
            )?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments, reason = "Shared explicit layout metrics")]
    fn incoming(
        &mut self,
        canvas: &mut Canvas,
        incoming: &IncomingTransfer,
        pressed: Option<Control>,
        layout: Layout,
        content: Rect,
        heading: u16,
        body: u16,
        small: u16,
    ) -> io::Result<()> {
        self.heading(canvas, "Incoming AirDrop", content, heading)?;
        let mut y = content.y + u32::from(heading + 54);
        let sender = format!("From: {}", incoming.sender);
        self.paragraph(canvas, &sender, content, y, body, 2)?;
        y += u32::from(body * 2 + 34);
        self.button(
            canvas,
            layout.button_rect(Control::Decline),
            "DECLINE",
            pressed == Some(Control::Decline),
            body,
        )?;
        if !incoming.conflicts.is_empty() {
            self.conflicts(canvas, incoming, content, y, body, small)?;
            self.button(
                canvas,
                layout.button_rect(Control::KeepBoth),
                "KEEP BOTH",
                pressed == Some(Control::KeepBoth),
                body,
            )?;
            if incoming.can_replace() {
                let replace = layout.button_rect(Control::ReplaceExisting);
                let replace_size = small.min((replace.width.saturating_sub(24) / 10).max(1) as u16);
                self.button(
                    canvas,
                    replace,
                    "REPLACE EXISTING",
                    pressed == Some(Control::ReplaceExisting),
                    replace_size,
                )?;
            }
            return Ok(());
        }
        let names = incoming
            .files
            .iter()
            .map(|file| file.name.as_str())
            .take(3)
            .collect::<Vec<_>>()
            .join("\n");
        self.text.draw(
            canvas,
            &names,
            Rect {
                y,
                height: u32::from(body * 3 + 16),
                ..content
            },
            body,
            body + 8,
            Font::Sans,
            Align::Left,
            3,
            BLACK,
        )?;
        y += u32::from(body * 3 + 30);
        let total = incoming
            .total_bytes
            .map_or("Size unknown".into(), format_bytes);
        let count = format!("{} file(s) · {total}", incoming.files.len());
        self.paragraph(canvas, &count, content, y, small, 2)?;
        if let Some(reason) = &incoming.rejection_reason {
            self.paragraph(
                canvas,
                reason,
                content,
                y + u32::from(small * 2 + 16),
                small,
                2,
            )?;
        }
        self.button(
            canvas,
            layout.button_rect(Control::Accept),
            if incoming.acceptable {
                "ACCEPT"
            } else {
                "NOT SUPPORTED"
            },
            incoming.acceptable && pressed == Some(Control::Accept),
            body,
        )
    }

    fn conflicts(
        &mut self,
        canvas: &mut Canvas,
        incoming: &IncomingTransfer,
        content: Rect,
        mut y: u32,
        body: u16,
        small: u16,
    ) -> io::Result<()> {
        let count = incoming.conflicts.len();
        let heading = if incoming.files.len() == 1 {
            "File already exists".into()
        } else {
            format!(
                "File already exists · {count} of {} files",
                incoming.files.len()
            )
        };
        self.paragraph(canvas, &heading, content, y, body, 2)?;
        y += u32::from((body + 8) * 2 + 12);

        let conflict = &incoming.conflicts[0];
        let size = incoming
            .files
            .iter()
            .find(|file| file.name == conflict.name)
            .and_then(|file| file.size)
            .map_or_else(|| "Size unknown".into(), format_bytes);
        self.paragraph(canvas, &conflict.name, content, y, small, 2)?;
        y += u32::from((small + 8) * 2);
        self.paragraph(canvas, &size, content, y, small, 1)?;
        y += u32::from(small + 12);

        let proposed = format!("Keep both as {}", conflict.keep_both_name);
        self.paragraph(canvas, &proposed, content, y, small, 2)?;
        if incoming
            .conflicts
            .iter()
            .any(|conflict| !conflict.replaceable)
        {
            y += u32::from((small + 8) * 2 + 12);
            let note = if incoming.can_replace() {
                "Conflicts ineligible for replacement keep both copies."
            } else {
                "These entries can only be kept both."
            };
            self.paragraph(canvas, note, content, y, small, 3)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments, reason = "Shared explicit layout metrics")]
    fn receiving(
        &mut self,
        canvas: &mut Canvas,
        progress: &TransferProgress,
        frame: u8,
        layout: Layout,
        content: Rect,
        heading: u16,
        body: u16,
    ) -> io::Result<()> {
        self.heading(canvas, "Receiving AirDrop", content, heading)?;
        let file = progress
            .current_file
            .as_deref()
            .unwrap_or("Waiting for file data");
        self.paragraph(
            canvas,
            file,
            content,
            content.y + u32::from(heading + 56),
            body,
            3,
        )?;
        let bar = Rect {
            x: layout.progress.x,
            y: layout.progress.y,
            width: layout.progress.width,
            height: 56,
        };
        canvas.stroke_rect(bar, 3, BLACK)?;
        let inner = Rect {
            x: bar.x + 8,
            y: bar.y + 8,
            width: bar.width - 16,
            height: bar.height - 16,
        };
        if let Some(percent) = progress.percent() {
            let fill_width = (u128::from(inner.width) * u128::from(percent) / 100) as u32;
            if fill_width > 0 {
                canvas.fill_rect(
                    Rect {
                        width: fill_width,
                        ..inner
                    },
                    BLACK,
                )?;
            }
            self.text.draw(
                canvas,
                &format!("{percent}%"),
                Rect {
                    y: bar.y + 78,
                    height: u32::from(heading + 12),
                    ..content
                },
                heading,
                heading + 10,
                Font::Mono,
                Align::Center,
                1,
                BLACK,
            )?;
        } else {
            let segments = 12;
            let segment_width = inner.width / segments;
            let active = usize::from(frame);
            for index in 0..segments as usize {
                let distance = index
                    .abs_diff(active)
                    .min(segments as usize - index.abs_diff(active));
                if distance <= 1 {
                    canvas.fill_rect(
                        Rect {
                            x: inner.x + index as u32 * segment_width,
                            width: segment_width.saturating_sub(6),
                            ..inner
                        },
                        BLACK,
                    )?;
                }
            }
            self.text.draw(
                canvas,
                "Receiving · size unknown",
                Rect {
                    y: bar.y + 78,
                    height: u32::from(body + 12),
                    ..content
                },
                body,
                body + 8,
                Font::Sans,
                Align::Center,
                1,
                BLACK,
            )?;
        }
        let received = format_bytes(progress.received_bytes);
        let measurement = progress.expected_bytes.map_or(received.clone(), |total| {
            format!("{received} of {}", format_bytes(total))
        });
        self.paragraph(canvas, &measurement, content, bar.y + 146, body, 2)
    }

    fn completed(
        &mut self,
        canvas: &mut Canvas,
        completed: Option<&CompletedTransfer>,
        content: Rect,
        heading: u16,
        body: u16,
    ) -> io::Result<()> {
        let center_x = content.x + content.width / 2;
        let center_y = content.y + 90;
        canvas.ring(center_x, center_y, 58, 5)?;
        for offset in 0..4 {
            canvas.line(
                (center_x as i32 - 24 + offset, center_y as i32),
                (center_x as i32 - 5 + offset, center_y as i32 + 20),
                BLACK,
            );
            canvas.line(
                (center_x as i32 - 5 + offset, center_y as i32 + 20),
                (center_x as i32 + 30 + offset, center_y as i32 - 24),
                BLACK,
            );
        }
        self.heading(
            canvas,
            "Received successfully",
            Rect {
                y: center_y + 90,
                ..content
            },
            heading,
        )?;
        if let Some(completed) = completed {
            let mut names = completed.files.iter().take(3).cloned().collect::<Vec<_>>();
            if completed.files.len() > names.len() {
                names.push(format!("+ {} more", completed.files.len() - names.len()));
            }
            let summary = format!(
                "{}\n{}\nSaved in /mnt/us/documents/",
                names.join("\n"),
                format_bytes(completed.total_bytes)
            );
            self.paragraph(
                canvas,
                &summary,
                content,
                center_y + 170,
                body,
                names.len() + 2,
            )?;
        }
        Ok(())
    }

    fn exit_confirmation(
        &mut self,
        canvas: &mut Canvas,
        pressed: Option<Control>,
        layout: Layout,
        content: Rect,
        heading: u16,
        body: u16,
    ) -> io::Result<()> {
        self.heading(canvas, "Exit PaperDrop?", content, heading)?;
        self.paragraph(
            canvas,
            "The current transfer will be cancelled.\nIncomplete files will remain unpublished.",
            content,
            content.y + u32::from(heading + 70),
            body,
            4,
        )?;
        self.button(
            canvas,
            layout.button_rect(Control::ContinueReceiving),
            "CONTINUE RECEIVING",
            pressed == Some(Control::ContinueReceiving),
            body,
        )?;
        self.button(
            canvas,
            layout.button_rect(Control::CancelAndExit),
            "CANCEL TRANSFER & EXIT",
            pressed == Some(Control::CancelAndExit),
            body,
        )
    }

    fn message_screen(
        &mut self,
        canvas: &mut Canvas,
        content: Rect,
        title: &str,
        message: &str,
        heading: u16,
        body: u16,
    ) -> io::Result<()> {
        let centered = Rect {
            y: content.y + content.height / 5,
            height: content.height.saturating_sub(content.height / 5),
            ..content
        };
        self.heading(canvas, title, centered, heading)?;
        self.paragraph(
            canvas,
            message,
            centered,
            centered.y + u32::from(heading + 50),
            body,
            5,
        )
    }

    fn heading(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        area: Rect,
        size: u16,
    ) -> io::Result<()> {
        self.text.draw(
            canvas,
            text,
            Rect {
                height: u32::from(size * 2 + 12),
                ..area
            },
            size,
            size + 10,
            Font::Sans,
            Align::Center,
            2,
            BLACK,
        )
    }

    fn paragraph(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        area: Rect,
        y: u32,
        size: u16,
        lines: usize,
    ) -> io::Result<()> {
        self.text.draw(
            canvas,
            text,
            Rect {
                y,
                height: u32::from(size) * lines as u32 + 16,
                ..area
            },
            size,
            size + 8,
            Font::Sans,
            Align::Center,
            lines,
            BLACK,
        )
    }

    fn button(
        &mut self,
        canvas: &mut Canvas,
        rect: Rect,
        label: &str,
        pressed: bool,
        size: u16,
    ) -> io::Result<()> {
        if pressed {
            canvas.fill_rect(rect, BLACK)?;
        } else {
            canvas.stroke_rect(rect, 3, BLACK)?;
        }
        self.text.draw(
            canvas,
            label,
            button_text_area(rect, size),
            size,
            size + 8,
            Font::Mono,
            Align::Center,
            1,
            if pressed { WHITE } else { BLACK },
        )
    }
}

fn button_text_area(rect: Rect, size: u16) -> Rect {
    Rect {
        x: rect.x + 12,
        y: rect.y + (rect.height.saturating_sub(u32::from(size))) / 2,
        width: rect.width.saturating_sub(24),
        height: u32::from(size + 8),
    }
}

fn file_summary(files: &[String]) -> String {
    match files {
        [] => "Received files".into(),
        [file] => file.clone(),
        [first, rest @ ..] => format!("{} + {} more", first, rest.len()),
    }
}

fn status_label(phase: Phase) -> &'static str {
    match phase {
        Phase::Starting => "STARTING",
        Phase::PreparingRadio => "PREPARING RADIO",
        Phase::Discoverable => "DISCOVERABLE",
        Phase::IncomingTransfer => "INCOMING TRANSFER",
        Phase::Receiving => "RECEIVING",
        Phase::Finalizing => "FINALIZING",
        Phase::Completed => "COMPLETED",
        Phase::TransferFailed => "TRANSFER FAILED",
        Phase::Stopping => "STOPPING",
        Phase::FatalError => "FATAL ERROR",
        Phase::Exited => "EXITED",
    }
}

const PREVIEW_SIZE: (u16, u16) = (400, 800);

/// Write deterministic host previews without opening Kindle devices or radio.
pub fn write_previews(directory: &Path) -> io::Result<()> {
    std::fs::create_dir_all(directory)?;
    let now = Instant::now();
    let mut renderer = Renderer::new()?;
    let (width, height) = PREVIEW_SIZE;
    for (name, app) in preview_apps(now) {
        let mut canvas = Canvas::new(width, height)?;
        renderer.render(&app, &mut canvas)?;
        let mut encoded = format!("P5\n{} {}\n255\n", canvas.width(), canvas.height()).into_bytes();
        encoded.extend_from_slice(canvas.pixels());
        std::fs::write(directory.join(format!("{name}.pgm")), encoded)?;
    }
    Ok(())
}

fn preview_apps(now: Instant) -> Vec<(&'static str, App)> {
    let incoming = IncomingTransfer {
        id: 1,
        sender: "MacBook Pro with a very long sender name".into(),
        files: vec![
            OfferedFile {
                name: "Neuromancer — a long filename.epub".into(),
                size: Some(5_000_000),
            },
            OfferedFile {
                name: "notes.txt".into(),
                size: Some(5_000_000),
            },
        ],
        total_bytes: Some(10_000_000),
        acceptable: true,
        rejection_reason: None,
        conflicts: Vec::new(),
    };
    let completed = CompletedTransfer {
        files: vec!["Neuromancer.epub".into()],
        total_bytes: 10_000_000,
    };
    let mut apps = Vec::new();
    apps.push(("01-starting", App::new("PaperDrop")));
    let mut preparing = App::new("PaperDrop");
    preparing.apply(AppEvent::RadioPreparing, now);
    apps.push(("02-preparing-radio", preparing));
    let mut discoverable = App::new("PaperDrop");
    discoverable.apply(AppEvent::Completed(completed.clone()), now);
    discoverable.apply(AppEvent::Discoverable, now);
    apps.push(("03-discoverable", discoverable));
    let mut incoming_app = App::new("PaperDrop");
    incoming_app.apply(AppEvent::Discoverable, now);
    incoming_app.apply(AppEvent::Incoming(incoming.clone()), now);
    apps.push(("04-incoming", incoming_app));
    let mut conflict = incoming.clone();
    conflict.conflicts.push(crate::app::FileConflict {
        name: conflict.files[0].name.clone(),
        keep_both_name: "Neuromancer — a long filename (1).epub".into(),
        replaceable: true,
    });
    let mut conflict_app = App::new("PaperDrop");
    conflict_app.apply(AppEvent::Discoverable, now);
    conflict_app.apply(AppEvent::Incoming(conflict), now);
    apps.push(("04-conflict", conflict_app));
    let mut receiving = App::new("PaperDrop");
    receiving.apply(AppEvent::Discoverable, now);
    receiving.apply(AppEvent::Incoming(incoming.clone()), now);
    receiving.apply(AppEvent::TransferStarted, now);
    receiving.apply(
        AppEvent::Progress(TransferProgress {
            received_bytes: 4_700_000,
            expected_bytes: Some(10_000_000),
            current_file: Some("Neuromancer — a long filename.epub".into()),
            file_index: Some(1),
            file_count: 2,
        }),
        now,
    );
    apps.push(("05-receiving-47-percent", receiving));
    let mut indeterminate = App::new("PaperDrop");
    indeterminate.apply(AppEvent::Discoverable, now);
    indeterminate.apply(AppEvent::TransferStarted, now);
    indeterminate.apply(
        AppEvent::Progress(TransferProgress {
            received_bytes: 720_000,
            expected_bytes: None,
            current_file: Some("unknown-size.bin".into()),
            file_index: Some(1),
            file_count: 1,
        }),
        now,
    );
    apps.push(("06-receiving-unknown-size", indeterminate));
    let mut finalizing = App::new("PaperDrop");
    finalizing.apply(AppEvent::Finalizing, now);
    apps.push(("07-finalizing", finalizing));
    let mut complete = App::new("PaperDrop");
    complete.apply(AppEvent::Completed(completed), now);
    apps.push(("08-completed", complete));
    let mut failed = App::new("PaperDrop");
    failed.apply(
        AppEvent::Failed {
            message: "A file with the same name already exists. Rename it and try again.".into(),
            fatal: false,
        },
        now,
    );
    apps.push(("09-transfer-failed", failed));
    let mut stopping = App::new("PaperDrop");
    stopping.apply(AppEvent::Stopping, now);
    apps.push(("10-stopping", stopping));
    let mut confirmation = App::new("PaperDrop");
    confirmation.apply(AppEvent::Discoverable, now);
    confirmation.apply(AppEvent::Incoming(incoming), now);
    confirmation.apply(AppEvent::TransferStarted, now);
    let (width, height) = PREVIEW_SIZE;
    let exit = Layout::new(width, height).button_rect(Control::Exit);
    let point = Point {
        x: (exit.x + exit.width / 2) as u16,
        y: (exit.y + exit.height / 2) as u16,
    };
    let _ = confirmation.handle_touch(TouchEvent::Press(point), width, height);
    let _ = confirmation.handle_touch(TouchEvent::Release(point), width, height);
    apps.push(("11-exit-confirmation", confirmation));
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_fill_only_while_pressed_and_clear_on_release_or_cancel() {
        let (width, height) = (1272, 1696);
        let layout = Layout::new(width, height);
        let mut renderer = Renderer::new().unwrap();
        let mut rest = Canvas::new(width, height).unwrap();
        let mut frame = Canvas::new(width, height).unwrap();
        let corner = |rect: Rect| (rect.y as usize + 5) * usize::from(width) + rect.x as usize + 5;

        for (name, mut app) in preview_apps(Instant::now()) {
            let controls: &[Control] = match name {
                "04-incoming" => &[Control::Accept, Control::Decline, Control::Exit],
                "11-exit-confirmation" => &[
                    Control::ContinueReceiving,
                    Control::CancelAndExit,
                    Control::Exit,
                ],
                _ => continue,
            };
            renderer.render(&app, &mut rest).unwrap();
            for &control in controls {
                let rect = layout.button_rect(control);
                let point = Point {
                    x: (rect.x + rect.width / 2) as u16,
                    y: (rect.y + rect.height / 2) as u16,
                };
                assert_eq!(rest.pixels()[corner(rect)], WHITE, "{control:?} at rest");
                for release in [
                    TouchEvent::Release(Point { x: 0, y: 0 }),
                    TouchEvent::Cancel,
                ] {
                    assert_eq!(
                        app.handle_touch(TouchEvent::Press(point), width, height),
                        None
                    );
                    renderer.render(&app, &mut frame).unwrap();
                    assert_eq!(frame.pixels()[corner(rect)], BLACK, "{control:?} pressed");
                    for &other in controls.iter().filter(|&&other| other != control) {
                        assert_eq!(frame.pixels()[corner(layout.button_rect(other))], WHITE);
                    }
                    assert_eq!(app.handle_touch(release, width, height), None);
                    renderer.render(&app, &mut frame).unwrap();
                    assert!(
                        frame.pixels() == rest.pixels(),
                        "{control:?} remained pressed"
                    );
                }
            }
        }
    }

    #[test]
    fn idle_pulse_stays_inside_its_refresh_region_and_leaves_a_gap_above_text() {
        let mut renderer = Renderer::new().unwrap();
        for (width, height) in [(400, 800), (1272, 1696)] {
            let mut app = App::new("PaperDrop");
            app.apply(AppEvent::Discoverable, Instant::now());
            let region = Layout::new(width, height).animation;
            let mut previous = Canvas::new(width, height).unwrap();
            let mut next = Canvas::new(width, height).unwrap();
            let stride = previous.stride();
            let gap_start = (region.y + region.height) as usize * stride;
            let gap_end = gap_start + 24 * stride;
            let center = (region.y + region.height / 2) as usize * stride
                + (region.x + region.width / 2) as usize;
            let radial_end = center + (region.width / 2) as usize;
            renderer.render(&app, &mut previous).unwrap();

            for _ in 0..IDLE_RING_COUNT {
                let ink_runs = previous.pixels()[center..radial_end]
                    .split(|&pixel| pixel == WHITE)
                    .filter(|run| !run.is_empty())
                    .count();
                assert_eq!(ink_runs, 6, "expected the center dot and five rings");
                assert!(
                    previous.pixels()[gap_start..gap_end]
                        .iter()
                        .all(|&pixel| pixel == WHITE)
                );
                assert!(app.advance_animation());
                renderer.render(&app, &mut next).unwrap();
                let mut changed = false;
                for (offset, (before, after)) in
                    previous.pixels().iter().zip(next.pixels()).enumerate()
                {
                    if before != after {
                        let x = (offset % stride) as u32;
                        let y = (offset / stride) as u32;
                        assert!(x >= region.x && x < region.x + region.width);
                        assert!(y >= region.y && y < region.y + region.height);
                        changed = true;
                    }
                }
                assert!(changed);
                std::mem::swap(&mut previous, &mut next);
            }
            assert!(matches!(
                app.screen(),
                Screen::Discoverable(DiscoverableScreen {
                    animation_frame: 0,
                    ..
                })
            ));
        }
    }

    #[test]
    fn every_preview_renders_a_bounded_pgm() {
        let directory = tempfile::tempdir().unwrap();
        write_previews(directory.path()).unwrap();
        for (name, _) in preview_apps(Instant::now()) {
            let bytes = std::fs::read(directory.path().join(format!("{name}.pgm"))).unwrap();
            assert!(bytes.starts_with(b"P5\n400 800\n255\n"));
            assert_eq!(bytes.len(), 400 * 800 + 15);
            assert!(bytes[15..].contains(&BLACK), "{name} has no ink");
        }
    }
}
