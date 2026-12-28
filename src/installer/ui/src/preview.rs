//! Bounded preview decoding shared by the image builder and Control Center.
use image::{DynamicImage, ImageReader, ImageResult, Limits};
use std::io::{BufRead, Seek};

pub fn decode(reader: impl BufRead + Seek, width: u32, height: u32) -> ImageResult<DynamicImage> {
    let mut source = ImageReader::new(reader).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    source.limits(limits);
    let image = source.decode()?;
    // thumbnail() also scales *up*. Keep small textures at their original resolution.
    if image.width() <= width && image.height() <= height {
        Ok(image)
    } else {
        Ok(image.thumbnail(width, height))
    }
}
