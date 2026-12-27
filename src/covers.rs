//! Only decode requested rows. Keep compressed images in the library and at
//! most one screenful of decoded covers across tab and search changes.
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, Limits};
use slint::{Image, SharedPixelBuffer};
use std::{cell::RefCell, collections::VecDeque, io::Cursor};

fn raster_bytes(data: &str) -> Option<Vec<u8>> {
    let (mime, encoded) = data.strip_prefix("data:")?.split_once(";base64,")?;
    match mime.split(';').next()?.trim() {
        "image/jpeg" | "image/png" | "image/webp" | "image/gif"
            if encoded.len() <= 8 * 1024 * 1024 =>
        {
            STANDARD.decode(encoded).ok()
        }
        _ => None,
    }
}

fn decode(bytes: &[u8]) -> Option<Image> {
    let format = image::guess_format(bytes).ok()?;
    match format {
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP | ImageFormat::Gif => {}
        _ => return None,
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let mut image = reader.decode().ok()?;
    if image.width() > 420 || image.height() > 600 {
        image = image.thumbnail(420, 600);
    }
    let pixels = image.into_rgba8();
    Some(Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
        pixels.as_raw(),
        pixels.width(),
        pixels.height(),
    )))
}

const CACHE_SIZE: usize = 48;

pub fn image(data: &str) -> Option<Image> {
    decode(&raster_bytes(data)?)
}

#[derive(Default)]
pub struct Covers(RefCell<VecDeque<(i32, Image)>>);

impl Covers {
    pub fn get(&self, id: i32, data: Option<&str>) -> Image {
        let Some(data) = data else {
            return Image::default();
        };
        let mut cache = self.0.borrow_mut();
        let cover = cache
            .iter()
            .position(|(key, _)| *key == id)
            .and_then(|i| cache.remove(i))
            .map(|(_, image)| image)
            .or_else(|| image(data))
            .unwrap_or_default();
        cache.push_front((id, cover.clone()));
        cache.truncate(CACHE_SIZE);
        cover
    }

    pub fn remove(&self, id: i32) {
        self.0.borrow_mut().retain(|(key, _)| *key != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32) -> String {
        let mut bytes = Cursor::new(Vec::new());
        image::RgbaImage::new(width, 2)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        format!(
            "data:image/png;base64,{}",
            STANDARD.encode(bytes.into_inner())
        )
    }

    #[test]
    fn decoded_covers_are_bounded_and_can_be_invalidated() {
        let covers = Covers::default();
        let data = png(1);
        assert!(covers.0.borrow().is_empty());
        for id in 0..=CACHE_SIZE {
            assert_eq!(covers.get(id as i32, Some(&data)).size().width, 1);
        }
        assert_eq!(covers.0.borrow().len(), CACHE_SIZE);
        assert!(!covers.0.borrow().iter().any(|(id, _)| *id == 0));
        covers.remove(1);
        assert_eq!(covers.get(1, Some(&png(2))).size().width, 2);
    }

    #[test]
    fn unknown_invalid_and_active_content_are_rejected() {
        for data in [
            "",
            "data:image/png;base64,?",
            "data:image/png;base64,YQ==",
            "data:image/svg+xml;base64,YQ==",
            "data:text/html;base64,YQ==",
            "https://example.invalid",
            &png(2049),
        ] {
            assert!(image(data).is_none());
        }
    }
}
