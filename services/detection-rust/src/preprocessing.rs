use image::imageops::{self, FilterType};
use image::{ImageReader, Rgb, RgbImage};
use std::io::Cursor;

//pub const IMAGE_SIZE: u32 = 320;
use crate::config::IMAGE_SIZE;
const PADDING_VALUE: u8 = 114;

pub struct PreprocessedImage {
    pub tensor: Vec<f32>,
    pub original_width: u32,
    pub original_height: u32,
    pub scale: f32,
    pub pad_left: u32,
    pub pad_top: u32,
}

pub fn preprocess(image_bytes: &[u8]) -> Result<PreprocessedImage, String> {
    // 1. Decode image

    let mut reader = ImageReader::new(Cursor::new(image_bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;

    let mut limits = image::Limits::default();

    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);

    reader.limits(limits);

    let image = reader.decode().map_err(|e| e.to_string())?.to_rgb8();

    // 2. Original dimensions

    let original_width = image.width();
    let original_height = image.height();

    if original_width == 0 || original_height == 0 {
        return Err("Invalid image dimensions".into());
    }

    // 3. Calculate resizing scale

    let scale =
        (IMAGE_SIZE as f64 / original_width as f64).min(IMAGE_SIZE as f64 / original_height as f64);

    let new_width = (original_width as f64 * scale).round_ties_even().max(1.0) as u32;

    let new_height = (original_height as f64 * scale).round_ties_even().max(1.0) as u32;

    // 4. Resize image

    let resized = imageops::resize(&image, new_width, new_height, FilterType::Triangle);

    // 5. Calculate padding

    let pad_left = (IMAGE_SIZE - new_width) / 2;

    let pad_top = (IMAGE_SIZE - new_height) / 2;

    // 6. Create letterbox canvas

    let mut letterboxed = RgbImage::from_pixel(
        IMAGE_SIZE,
        IMAGE_SIZE,
        Rgb([PADDING_VALUE, PADDING_VALUE, PADDING_VALUE]),
    );

    // 7. Place resized image on canvas

    imageops::replace(&mut letterboxed, &resized, pad_left as i64, pad_top as i64);

    // 8. Allocate CHW tensor

    let channel_size = (IMAGE_SIZE * IMAGE_SIZE) as usize;

    let mut tensor = vec![0.0_f32; channel_size * 3];

    // 9. Normalize and convert HWC to CHW

    for (index, pixel) in letterboxed.pixels().enumerate() {
        tensor[index] = pixel[0] as f32 / 255.0;

        tensor[channel_size + index] = pixel[1] as f32 / 255.0;

        tensor[2 * channel_size + index] = pixel[2] as f32 / 255.0;
    }

    // 10. Return all preprocessing results

    Ok(PreprocessedImage {
        tensor,
        original_width,
        original_height,
        scale: scale as f32,
        pad_left,
        pad_top,
    })
}
