//! A single worker owns an open document, including thread-affine native
//! resources. Dropping the last handle on close stops it even between pages.
use super::{Pixels, ReadResult};
use tokio::sync::{mpsc, oneshot};

#[cfg(windows)]
#[path = "windows.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod native;
#[cfg(not(any(windows, target_os = "macos")))]
#[path = "poppler.rs"]
mod native;

const INVALID: &str = "无法打开 PDF，请检查文件是否加密或损坏";
const RENDER: &str = "无法显示此页，请尝试在本机打开";
const EDGE: u32 = 2048;

#[cfg(not(target_os = "macos"))]
fn page_pixels(png: &[u8]) -> ReadResult<Pixels> {
    use image::{ImageDecoder, ImageFormat, ImageReader, Limits};
    let mut reader = ImageReader::with_format(std::io::Cursor::new(png), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(EDGE * 2);
    limits.max_image_height = Some(EDGE * 2);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|_| RENDER)?;
    let (w, h) = decoder.dimensions();
    if w.max(h) <= EDGE && decoder.color_type() == image::ColorType::Rgba8 {
        let mut pixels = Pixels::new(w, h);
        decoder
            .read_image(pixels.make_mut_bytes())
            .map_err(|_| RENDER)?;
        return Ok(pixels);
    }
    let data = image::DynamicImage::from_decoder(decoder).map_err(|_| RENDER)?;
    let data = if w.max(h) > EDGE {
        data.thumbnail(EDGE, EDGE)
    } else {
        data
    };
    Ok(super::picture::pixels(data.into_rgba8()))
}

pub(super) struct Page {
    pub pixels: Pixels,
    pub index: u32,
    pub count: u32,
}
type Request = (u32, oneshot::Sender<ReadResult<Page>>);
#[derive(Clone)]
pub(super) struct Document(mpsc::Sender<Request>);

impl Document {
    pub fn open(bytes: Vec<u8>) -> ReadResult<Self> {
        if !bytes.windows(5).take(1024).any(|w| w == b"%PDF-") {
            return Err(INVALID);
        }
        let (tx, mut rx) = mpsc::channel::<Request>(1);
        tokio::task::spawn_blocking(move || {
            let file = native::File::open(bytes);
            while let Some((index, result)) = rx.blocking_recv() {
                if result.is_closed() {
                    continue;
                }
                let _ = result.send(match &file {
                    Err(msg) => Err(*msg),
                    Ok(file) => file.page(index),
                });
            }
        });
        Ok(Self(tx))
    }

    pub async fn page(&self, index: u32) -> ReadResult<Page> {
        let (tx, rx) = oneshot::channel();
        self.0.send((index, tx)).await.map_err(|_| RENDER)?;
        rx.await.map_err(|_| RENDER)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn rejects_invalid_pdf() {
        assert!(Document::open(vec![0; 128]).is_err());
        let bad = Document::open(b"%PDF-1.4\ntruncated".to_vec()).unwrap();
        assert!(bad.page(0).await.is_err());
    }
    #[cfg(any(windows, target_os = "macos"))]
    #[tokio::test]
    async fn renders_distinct_pages_and_bounds_without_reopening() {
        let doc =
            Document::open(include_bytes!("../../../assets/samples/guide.pdf").to_vec()).unwrap();
        let first = doc.page(0).await.unwrap();
        assert_eq!(first.count, 2);
        assert!(first.pixels.width().max(first.pixels.height()) <= EDGE);
        let second = doc.page(1).await.unwrap();
        assert!(first.pixels.as_bytes() != second.pixels.as_bytes());
        assert!(doc.page(2).await.is_err());
    }
}
