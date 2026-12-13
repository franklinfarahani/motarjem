use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, fontdb};
use gpui::RenderImage;
use image::{Frame, Rgba, RgbaImage};
use std::sync::Arc;

use motarjem::media::FONT;

// GPUI 0.2 on Windows positions glyphs in increasing x order. Shape the
// right-to-left transcript separately, including numbers and mixed scripts.
pub struct Typesetter {
    pub(in crate::studio) fonts: FontSystem,
    pub(in crate::studio) cache: SwashCache,
}

impl Default for Typesetter {
    fn default() -> Self {
        Self::new()
    }
}

impl Typesetter {
    // Shape before measuring so localized controls size to their actual visual label.
    pub fn label(
        &mut self,
        text: &str,
        px: f32,
        color: u32,
        max_width: f32,
    ) -> (Arc<RenderImage>, f32, f32) {
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(px * 2., px * 3.25));
        let mut buffer = buffer.borrow_with(&mut self.fonts);
        buffer.set_size(Some(max_width * 2.), None);
        buffer.set_text(
            &format!("\u{200f}{text}"),
            &Attrs::new().family(Family::Name("Noto Sans Arabic")),
            Shaping::Advanced,
        );
        buffer.shape_until_scroll(true);
        let width = buffer
            .layout_runs()
            .map(|r| r.line_w)
            .fold(0f32, f32::max)
            .ceil() as u32
            + 6;
        let height = (buffer.layout_runs().count().max(1) as f32 * px * 3.25).ceil() as u32;
        let mut pixels = RgbaImage::new(width, height);
        let offset = (max_width * 2.) as i32 - width as i32 + 3;
        let ink = Color::rgb((color >> 16) as u8, (color >> 8) as u8, color as u8);
        buffer.draw(&mut self.cache, ink, |x, y, _, _, c| {
            if let Some(pixel) = pixels.get_pixel_mut_checked((x - offset) as u32, y as u32) {
                *pixel = Rgba([c.b(), c.g(), c.r(), c.a().max(pixel.0[3])]);
            }
        });
        (
            Arc::new(RenderImage::new([Frame::new(pixels)])),
            width as f32 / 2.,
            height as f32 / 2.,
        )
    }

    pub fn new() -> Self {
        let mut db = fontdb::Database::new();
        db.load_font_data(FONT.to_vec());
        Self {
            fonts: FontSystem::new_with_locale_and_db("fa-IR".into(), db),
            cache: SwashCache::new(),
        }
    }

    pub fn line(&mut self, text: &str, scale: f32, width: u32) -> (Arc<RenderImage>, f32) {
        self.draw(text, false, scale, width * 2)
    }

    pub fn poster(&mut self) -> Arc<RenderImage> {
        self.draw("سلام، به تهران خوش آمدید", true, 1., 720).0
    }

    fn draw(
        &mut self,
        text: &str,
        centered: bool,
        scale: f32,
        width: u32,
    ) -> (Arc<RenderImage>, f32) {
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(38. * scale, 67. * scale));
        let mut buffer = buffer.borrow_with(&mut self.fonts);
        let wrap = width as f32 - 4.;
        buffer.set_size(Some(wrap), None);
        buffer.set_text(
            &format!("\u{200f}{}", text.trim()),
            &Attrs::new().family(Family::Name("Noto Sans Arabic")),
            Shaping::Advanced,
        );
        buffer.shape_until_scroll(true);
        let height = (buffer.layout_runs().count().max(1) as f32 * 67. * scale).ceil() as u32;
        let offset = if centered {
            buffer
                .layout_runs()
                .next()
                .map_or(0, |run| ((wrap - run.line_w) * 0.5) as i32)
        } else {
            0
        };
        let mut image = RgbaImage::new(width, height);
        // The poster previews video output, independent of the Windows theme.
        let ink = if centered {
            0xf4f6ff
        } else {
            super::colors().ink
        };
        buffer.draw(
            &mut self.cache,
            Color::rgb((ink >> 16) as u8, (ink >> 8) as u8, ink as u8),
            |x, y, _, _, c| {
                if let Some(pixel) = image.get_pixel_mut_checked((x + 2 - offset) as u32, y as u32)
                {
                    *pixel = Rgba([c.b(), c.g(), c.r(), c.a().max(pixel.0[3])]);
                }
            },
        );
        (
            Arc::new(RenderImage::new([Frame::new(image)])),
            height as f32 / 2.,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localized_controls_render() {
        let mut t = Typesetter::new();
        for text in [
            "پخش",
            "ذخیرهٔ SRT",
            "برای دریافت زیرنویس‌ها اینجا را انتخاب کنید.",
            "فارسی",
            "دانلود و ساخت زیرنویس  •  3.55 GB",
        ] {
            let (img, w, h) = t.label(text, 14., 0xf2f5fd, 240.);
            assert!(w > 12.0 && h > 18.0);
            assert!(
                img.as_bytes(0)
                    .unwrap()
                    .chunks_exact(4)
                    .filter(|p| p[3] > 0)
                    .count()
                    > 60,
                "{text}"
            );
        }
    }
    #[test]
    fn transcript_renders_and_wraps() {
        let mut t = Typesetter::new();
        let (image, height) = t.line("سلام دنیا، چطوری؟", 1., 360);
        assert_eq!(height, 33.5);
        let data = image.as_bytes(0).unwrap();
        assert!(data.chunks_exact(4).filter(|p| p[3] > 0).count() > 400);
        let long = "یک جمله فارسی ".repeat(8);
        let narrow = t.line(&long, 1., 432).1;
        let wide = t.line(&long, 1., 720).1;
        assert!(narrow > wide && wide > height);
        assert!(t.line(&long, 1.5, 432).1 > narrow);
        let poster = t.poster();
        let pixels = poster
            .as_bytes(0)
            .unwrap()
            .chunks_exact(4)
            .enumerate()
            .filter(|(_, p)| p[3] > 0)
            .map(|(i, _)| i % 720)
            .collect::<Vec<_>>();
        assert!(
            (700..740).contains(&(pixels.iter().min().unwrap() + pixels.iter().max().unwrap()))
        );
    }
}
