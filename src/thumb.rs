use std::sync::Arc;

use gpui::RenderImage;
use image::imageops::FilterType;
use image::{Frame, RgbaImage};

pub const LARGE: f32 = 168.;
pub const SMALL: f32 = 48.;

pub struct Thumbs {
    pub large: Arc<RenderImage>,
    pub small: Arc<RenderImage>,
    pub used: std::cell::Cell<u64>,
}

impl Thumbs {
    pub fn pick(&self, size: f32) -> Arc<RenderImage> {
        if size > SMALL {
            self.large.clone()
        } else {
            self.small.clone()
        }
    }
}

pub fn decode(bytes: &[u8]) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}

pub fn make(bytes: &[u8], scale: f32) -> Option<Thumbs> {
    let source = decode(bytes)?;
    let side = |logical: f32| ((logical * scale).round() as u32).clamp(1, 1024);
    let render = |logical: f32| {
        let size = side(logical);
        let resized = source.resize_to_fill(size, size, FilterType::Lanczos3);
        Arc::new(RenderImage::new(vec![Frame::new(bgra(
            resized.into_rgba8(),
        ))]))
    };
    Some(Thumbs {
        large: render(LARGE),
        small: render(SMALL),
        used: std::cell::Cell::new(0),
    })
}

fn bgra(mut image: RgbaImage) -> RgbaImage {
    for pixel in image.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    image
}

pub fn ambient(bytes: &[u8]) -> Option<(Arc<RenderImage>, Arc<RenderImage>)> {
    let source = decode(bytes)?;
    let small = source
        .resize_exact(40, 40, FilterType::Triangle)
        .into_rgba8();
    let soft = image::imageops::blur(&small, 5.);
    let wide = image::imageops::resize(&soft, 160, 160, FilterType::Triangle);
    let turned = image::imageops::flip_horizontal(&image::imageops::rotate180(&wide));
    let render = |pixels: RgbaImage| Arc::new(RenderImage::new(vec![Frame::new(bgra(pixels))]));
    Some((render(wide), render(turned)))
}

pub fn single(bytes: &[u8], scale: f32, logical: f32) -> Option<Arc<RenderImage>> {
    let source = decode(bytes)?;
    let size = ((logical * scale).round() as u32).clamp(1, 2048);
    let resized = source.resize_to_fill(size, size, FilterType::Lanczos3);
    Some(Arc::new(RenderImage::new(vec![Frame::new(bgra(
        resized.into_rgba8(),
    ))])))
}

pub fn banner(bytes: &[u8], scale: f32, width: f32, height: f32) -> Option<Arc<RenderImage>> {
    let source = decode(bytes)?;
    let w = ((width * scale).round() as u32).clamp(1, 2560);
    let h = ((height * scale).round() as u32).clamp(1, 1024);
    let resized = source.resize_to_fill(w, h, FilterType::Triangle);
    Some(Arc::new(RenderImage::new(vec![Frame::new(bgra(
        resized.into_rgba8(),
    ))])))
}

pub fn avatar_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let source = decode(bytes)?;
    let square = source
        .resize_to_fill(500, 500, FilterType::Lanczos3)
        .into_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    square.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

pub fn preview(source: &image::DynamicImage, max: u32) -> Arc<RenderImage> {
    let fitted = source.resize(max, max, FilterType::Triangle);
    Arc::new(RenderImage::new(vec![Frame::new(bgra(
        fitted.into_rgba8(),
    ))]))
}

pub fn banner_crop(
    source: &image::DynamicImage,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) -> Option<Vec<u8>> {
    if w == 0 || h == 0 {
        return None;
    }
    let wide = source
        .crop_imm(x, y, w, h)
        .resize_exact(2480, 520, FilterType::Lanczos3)
        .into_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&wide)
        .ok()?;
    Some(out)
}
