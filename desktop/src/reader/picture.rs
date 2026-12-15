use super::{Pixels, ReadResult};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use std::io::Cursor;

pub(super) struct Picture {
    pub pixels: Pixels,
    pub thumb: Pixels,
    pub label: String,
}

pub(super) fn pixels(rgba: image::RgbaImage) -> Pixels {
    Pixels::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height())
}

fn scaled(image: DynamicImage, edge: u32) -> DynamicImage {
    if image.width().max(image.height()) > edge {
        image.thumbnail(edge, edge)
    } else {
        image
    }
}

pub(super) fn decode(bytes: &[u8], thumbnail: bool) -> ReadResult<Picture> {
    const INVALID: &str = "无法识别图片，文件可能已损坏";
    const LARGE: &str = "图片尺寸过大，请在本机查看原图";
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| INVALID)?;
    let format = reader.format().ok_or(INVALID)?;
    let name = match format {
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Png => "PNG",
        ImageFormat::Bmp => "BMP",
        ImageFormat::WebP => "WebP",
        ImageFormat::Gif => "GIF · 首帧",
        _ => return Err("暂不支持此图片格式"),
    };
    let budget = if thumbnail { 16 } else { 64 } * 1024 * 1024;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(budget);
    reader.limits(limits);
    let error = |e| match e {
        image::ImageError::Limits(_) => LARGE,
        _ => INVALID,
    };
    let mut decoder = reader.into_decoder().map_err(error)?;
    let (w, h) = decoder.dimensions();
    if w == 0
        || h == 0
        || u64::from(w) * u64::from(h) > budget / 4
        || decoder.total_bytes() > budget
    {
        return Err(LARGE);
    }
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let image = DynamicImage::from_decoder(decoder).map_err(error)?;
    let mut image = scaled(image, if thumbnail { 384 } else { 2048 });
    image.apply_orientation(orientation);
    use image::metadata::Orientation::*;
    let (width, height) = if matches!(
        orientation,
        Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH
    ) {
        (h, w)
    } else {
        (w, h)
    };
    let (raster, thumb) = if image.width().max(image.height()) <= 384 {
        let small = pixels(image.into_rgba8());
        (small.clone(), small)
    } else {
        let thumb = pixels(image.thumbnail(384, 384).into_rgba8());
        (pixels(image.into_rgba8()), thumb)
    };
    let scaled = if w.max(h) > 2048 {
        "  ·  已缩小"
    } else {
        ""
    };
    Ok(Picture {
        pixels: raster,
        thumb,
        label: format!("{name}  ·  {width} × {height}{scaled}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats_are_detected_from_bytes_and_resized_before_display() {
        for format in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::WebP,
            ImageFormat::Gif,
            ImageFormat::Bmp,
        ] {
            let mut out = Cursor::new(Vec::new());
            DynamicImage::new_rgb8(2400, 36)
                .write_to(&mut out, format)
                .unwrap();
            let picture = decode(out.get_ref(), false).unwrap();
            assert_eq!(picture.pixels.width(), 2048);
            assert_eq!(picture.thumb.width(), 384);
            assert!(picture.label.contains("2400 × 36"));
        }
        assert!(decode(b"not a picture", false).is_err());
    }
}
