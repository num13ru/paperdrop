//! Bundled OpenType text shaping and thresholded monochrome rasterization.

use std::io;
use std::sync::Arc;

use cosmic_text::{
    Attrs, Buffer, Color, Fallback, Family, FontSystem, Metrics, Shaping, SwashCache, Weight, Wrap,
    fontdb,
};
use kindle_ui::display::Rect;
use unicode_script::Script;

use super::canvas::Canvas;

const IBM_PLEX_MONO_MEDIUM: &[u8] = include_bytes!("../../assets/fonts/IBMPlexMono-Medium.ttf");
const INTER_VARIABLE: &[u8] = include_bytes!("../../assets/fonts/InterVariable.ttf");
const IBM_PLEX_MONO_FAMILY: &str = "IBM Plex Mono";
const INTER_FAMILY: &str = "Inter Variable";
const MAX_TEXT_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Font {
    Mono,
    Sans,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Align {
    Left,
    Center,
}

#[derive(Debug)]
struct EmbeddedFallback;

impl Fallback for EmbeddedFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &[INTER_FAMILY]
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        &[]
    }

    fn script_fallback(&self, _script: Script, _locale: &str) -> &[&'static str] {
        &[]
    }
}

pub struct TextRenderer {
    font_system: FontSystem,
    glyph_cache: SwashCache,
}

impl TextRenderer {
    pub fn new() -> io::Result<Self> {
        let mut database = fontdb::Database::new();
        let mono = database.load_font_source(fontdb::Source::Binary(Arc::new(
            IBM_PLEX_MONO_MEDIUM.to_vec(),
        )));
        let sans =
            database.load_font_source(fontdb::Source::Binary(Arc::new(INTER_VARIABLE.to_vec())));
        if !ids_have_family(&database, &mono, IBM_PLEX_MONO_FAMILY)
            || !ids_have_family(&database, &sans, INTER_FAMILY)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "bundled OpenType font family was not found",
            ));
        }
        database.set_monospace_family(IBM_PLEX_MONO_FAMILY);
        database.set_sans_serif_family(INTER_FAMILY);
        Ok(Self {
            font_system: FontSystem::new_with_locale_and_db_and_fallback(
                "en-US".into(),
                database,
                EmbeddedFallback,
            ),
            glyph_cache: SwashCache::new(),
        })
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "One explicit text layout request"
    )]
    pub fn draw(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        area: Rect,
        pixel_size: u16,
        line_height: u16,
        font: Font,
        align: Align,
        max_lines: usize,
        ink: u8,
    ) -> io::Result<()> {
        area.validate(u32::from(canvas.width()), u32::from(canvas.height()))
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        if pixel_size == 0 || line_height < pixel_size || max_lines == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid text metrics",
            ));
        }
        let text = normalize_text(text);
        let family = match font {
            Font::Mono => IBM_PLEX_MONO_FAMILY,
            Font::Sans => INTER_FAMILY,
        };
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(f32::from(pixel_size), f32::from(line_height)),
        );
        let attrs = Attrs::new()
            .family(Family::Name(family))
            .weight(Weight(500));
        let maximum_height =
            line_height.saturating_mul(u16::try_from(max_lines).unwrap_or(u16::MAX));
        {
            let mut buffer = buffer.borrow_with(&mut self.font_system);
            buffer.set_size(Some(area.width as f32), Some(f32::from(maximum_height)));
            buffer.set_wrap(Wrap::Glyph);
            buffer.set_text(&text, &attrs, Shaping::Advanced, None);
        }
        buffer.shape_until_scroll(&mut self.font_system, false);
        let Some((line_width, line_y)) = buffer
            .layout_runs()
            .next()
            .map(|run| (run.line_w, run.line_y))
        else {
            return Ok(());
        };
        let horizontal_offset = match align {
            Align::Left => 0.0,
            Align::Center => (area.width as f32 - line_width).max(0.0) / 2.0,
        };
        let origin_x = area.x as i32 + horizontal_offset.round() as i32;
        let target_baseline = area.y as i32 + i32::from(pixel_size);
        let vertical_shift = target_baseline - line_y.round() as i32;
        let canvas_stride = canvas.stride();
        let canvas_width = canvas.width();
        let canvas_height = canvas.height();
        buffer.draw(
            &mut self.font_system,
            &mut self.glyph_cache,
            Color::rgb(0, 0, 0),
            |x, y, glyph_width, glyph_height, color: Color| {
                if color.a() < 128 {
                    return;
                }
                for glyph_y in 0..glyph_height {
                    let Some(target_y) = y
                        .checked_add(vertical_shift)
                        .and_then(|value| value.checked_add_unsigned(glyph_y))
                    else {
                        continue;
                    };
                    if target_y < area.y as i32
                        || target_y >= (area.y + area.height) as i32
                        || target_y < 0
                        || target_y >= i32::from(canvas_height)
                    {
                        continue;
                    }
                    for glyph_x in 0..glyph_width {
                        let Some(target_x) = x
                            .checked_add(origin_x)
                            .and_then(|value| value.checked_add_unsigned(glyph_x))
                        else {
                            continue;
                        };
                        if target_x < area.x as i32
                            || target_x >= (area.x + area.width) as i32
                            || target_x < 0
                            || target_x >= i32::from(canvas_width)
                        {
                            continue;
                        }
                        canvas.pixels_mut()
                            [target_y as usize * canvas_stride + target_x as usize] = ink;
                    }
                }
            },
        );
        Ok(())
    }
}

fn normalize_text(text: &str) -> String {
    let mut normalized = String::with_capacity(text.len().min(MAX_TEXT_BYTES));
    for character in text.chars() {
        let character = if character.is_control() {
            ' '
        } else {
            character
        };
        if normalized.len() + character.len_utf8() > MAX_TEXT_BYTES {
            break;
        }
        normalized.push(character);
    }
    normalized
}

fn ids_have_family(database: &fontdb::Database, ids: &[fontdb::ID], expected: &str) -> bool {
    ids.iter().any(|id| {
        database.face(*id).is_some_and(|face| {
            face.families
                .iter()
                .any(|(family, _language)| family == expected)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::super::canvas::{BLACK, WHITE};
    use super::*;

    #[test]
    fn control_characters_are_plain_spaces_not_markup() {
        let area = Rect {
            x: 0,
            y: 0,
            width: 300,
            height: 80,
        };
        let mut control = Canvas::new(300, 80).unwrap();
        let mut spaces = Canvas::new(300, 80).unwrap();
        let mut renderer = TextRenderer::new().unwrap();
        renderer
            .draw(
                &mut control,
                "<b>A\nB</b>",
                area,
                24,
                30,
                Font::Sans,
                Align::Left,
                2,
                BLACK,
            )
            .unwrap();
        renderer
            .draw(
                &mut spaces,
                "<b>A B</b>",
                area,
                24,
                30,
                Font::Sans,
                Align::Left,
                2,
                BLACK,
            )
            .unwrap();
        assert_eq!(control.pixels(), spaces.pixels());
        assert!(control.pixels().contains(&BLACK));
    }

    #[test]
    fn long_untrusted_text_is_clipped_to_its_area() {
        let area = Rect {
            x: 20,
            y: 20,
            width: 100,
            height: 60,
        };
        let mut canvas = Canvas::new(200, 120).unwrap();
        TextRenderer::new()
            .unwrap()
            .draw(
                &mut canvas,
                &"é<very-long-name>".repeat(2000),
                area,
                20,
                24,
                Font::Sans,
                Align::Left,
                2,
                BLACK,
            )
            .unwrap();
        for y in 0..120usize {
            for x in 0..200usize {
                if !(20..120).contains(&x) || !(20..80).contains(&y) {
                    assert_eq!(canvas.pixels()[y * 200 + x], WHITE);
                }
            }
        }
    }

    #[test]
    fn bundled_fonts_render_cyrillic_without_system_fonts() {
        let area = Rect {
            x: 0,
            y: 0,
            width: 300,
            height: 80,
        };
        let mut canvas = Canvas::new(300, 80).unwrap();
        TextRenderer::new()
            .unwrap()
            .draw(
                &mut canvas,
                "Привет",
                area,
                28,
                36,
                Font::Sans,
                Align::Center,
                1,
                BLACK,
            )
            .unwrap();
        assert!(canvas.pixels().contains(&BLACK));
    }
}
