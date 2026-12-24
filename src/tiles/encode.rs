use image::{ImageFormat, RgbaImage};

use crate::config::BoxError;

/// Encode an RGBA tile as PNG or JPEG (JPEG flattened onto white), returning content type + bytes.
pub(crate) fn encode_tile(
    img: RgbaImage,
    format: ImageFormat,
) -> Result<(&'static str, Vec<u8>), BoxError> {
    let mut buf = std::io::Cursor::new(Vec::new());
    match format {
        ImageFormat::Jpeg => {
            let mut rgb = image::RgbImage::new(img.width(), img.height());
            for (x, y, p) in img.enumerate_pixels() {
                let a = p[3] as u32;
                let on_white = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
                rgb.put_pixel(
                    x,
                    y,
                    image::Rgb([on_white(p[0]), on_white(p[1]), on_white(p[2])]),
                );
            }
            rgb.write_to(&mut buf, ImageFormat::Jpeg)?;
            Ok(("image/jpeg", buf.into_inner()))
        }
        _ => {
            image::DynamicImage::ImageRgba8(img).write_to(&mut buf, ImageFormat::Png)?;
            Ok(("image/png", buf.into_inner()))
        }
    }
}
