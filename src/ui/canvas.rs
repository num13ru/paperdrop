//! Dense monochrome Gray8 drawing primitives.

use std::io;

use kindle_ui::display::Rect;

pub const BLACK: u8 = 0x00;
pub const WHITE: u8 = 0xff;

pub struct Canvas {
    width: u16,
    height: u16,
    pixels: Vec<u8>,
}

impl Canvas {
    pub fn new(width: u16, height: u16) -> io::Result<Self> {
        if width == 0 || height == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "canvas dimensions must be nonzero",
            ));
        }
        let length = usize::from(width)
            .checked_mul(usize::from(height))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "canvas size overflow"))?;
        Ok(Self {
            width,
            height,
            pixels: vec![WHITE; length],
        })
    }

    pub fn width(&self) -> u16 {
        self.width
    }

    pub fn height(&self) -> u16 {
        self.height
    }

    pub fn stride(&self) -> usize {
        usize::from(self.width)
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub(crate) fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    pub fn clear(&mut self) {
        self.pixels.fill(WHITE);
    }

    pub fn fill_rect(&mut self, rect: Rect, color: u8) -> io::Result<()> {
        rect.validate(u32::from(self.width), u32::from(self.height))
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        for y in rect.y..rect.y + rect.height {
            let start = y as usize * self.stride() + rect.x as usize;
            self.pixels[start..start + rect.width as usize].fill(color);
        }
        Ok(())
    }

    pub fn stroke_rect(&mut self, rect: Rect, thickness: u32, color: u8) -> io::Result<()> {
        if thickness == 0 || thickness * 2 > rect.width.min(rect.height) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid rectangle stroke thickness",
            ));
        }
        self.fill_rect(
            Rect {
                width: rect.width,
                height: thickness,
                ..rect
            },
            color,
        )?;
        self.fill_rect(
            Rect {
                y: rect.y + rect.height - thickness,
                width: rect.width,
                height: thickness,
                ..rect
            },
            color,
        )?;
        self.fill_rect(
            Rect {
                width: thickness,
                ..rect
            },
            color,
        )?;
        self.fill_rect(
            Rect {
                x: rect.x + rect.width - thickness,
                width: thickness,
                ..rect
            },
            color,
        )
    }

    pub fn line(&mut self, from: (i32, i32), to: (i32, i32), color: u8) {
        let (mut x, mut y) = from;
        let stride = self.stride();
        let dx = (to.0 - x).abs();
        let sx = if x < to.0 { 1 } else { -1 };
        let dy = -(to.1 - y).abs();
        let sy = if y < to.1 { 1 } else { -1 };
        let mut error = dx + dy;
        loop {
            if x >= 0 && y >= 0 && x < i32::from(self.width) && y < i32::from(self.height) {
                self.pixels[y as usize * stride + x as usize] = color;
            }
            if (x, y) == to {
                break;
            }
            let doubled = error * 2;
            if doubled >= dy {
                error += dy;
                x += sx;
            }
            if doubled <= dx {
                error += dx;
                y += sy;
            }
        }
    }

    pub fn ring(
        &mut self,
        center_x: u32,
        center_y: u32,
        radius: u32,
        thickness: u32,
    ) -> io::Result<()> {
        if radius == 0 || thickness == 0 || thickness > radius {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid ring dimensions",
            ));
        }
        let outer = i64::from(radius) * i64::from(radius);
        let stride = self.stride();
        let inner_radius = radius - thickness;
        let inner = i64::from(inner_radius) * i64::from(inner_radius);
        for y in center_y.saturating_sub(radius)..=center_y.saturating_add(radius) {
            if y >= u32::from(self.height) {
                continue;
            }
            for x in center_x.saturating_sub(radius)..=center_x.saturating_add(radius) {
                if x >= u32::from(self.width) {
                    continue;
                }
                let dx = i64::from(x) - i64::from(center_x);
                let dy = i64::from(y) - i64::from(center_y);
                let distance = dx * dx + dy * dy;
                if distance <= outer && distance >= inner {
                    self.pixels[y as usize * stride + x as usize] = BLACK;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_are_bounded_and_use_black_on_white() {
        let mut canvas = Canvas::new(20, 10).unwrap();
        assert!(canvas.pixels().iter().all(|pixel| *pixel == WHITE));
        canvas
            .fill_rect(
                Rect {
                    x: 2,
                    y: 3,
                    width: 4,
                    height: 2,
                },
                BLACK,
            )
            .unwrap();
        assert_eq!(canvas.pixels()[3 * 20 + 2], BLACK);
        assert_eq!(canvas.pixels()[4 * 20 + 5], BLACK);
        assert!(
            canvas
                .fill_rect(
                    Rect {
                        x: 19,
                        y: 0,
                        width: 2,
                        height: 1
                    },
                    BLACK
                )
                .is_err()
        );
    }

    #[test]
    fn rings_stay_inside_the_canvas() {
        let mut canvas = Canvas::new(30, 30).unwrap();
        canvas.ring(15, 15, 12, 2).unwrap();
        assert!(canvas.pixels().contains(&BLACK));
        assert!(canvas.ring(15, 15, 0, 1).is_err());
    }
}
