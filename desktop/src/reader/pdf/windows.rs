use super::*;
use windows::{
    Data::Pdf::{PdfDocument, PdfPageRenderOptions},
    Graphics::Imaging::BitmapEncoder,
    Storage::Streams::{
        Buffer, DataReader, DataWriter, InMemoryRandomAccessStream, InputStreamOptions,
    },
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

// Created and dropped on the same blocking worker, after the document.
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
pub(super) struct File {
    document: PdfDocument,
    count: u32,
    _input: InMemoryRandomAccessStream,
    _apartment: Apartment,
}
impl File {
    pub fn open(bytes: Vec<u8>) -> ReadResult<Self> {
        // Balance successful initialization, including S_FALSE, on this thread.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| INVALID)?;
        let apartment = Apartment;
        let stream = InMemoryRandomAccessStream::new().map_err(|_| INVALID)?;
        let document = load(&stream, &bytes).map_err(|_| INVALID)?;
        let count = document.PageCount().map_err(|_| INVALID)?;
        if count == 0 {
            return Err(INVALID);
        }
        Ok(Self {
            document,
            count,
            _input: stream,
            _apartment: apartment,
        })
    }

    pub fn page(&self, index: u32) -> ReadResult<Page> {
        if index >= self.count {
            return Err(RENDER);
        }
        let page = self.document.GetPage(index).map_err(|_| RENDER)?;
        let result = render(&page);
        let _ = page.Close();
        let bytes = result.map_err(|_| RENDER)?;
        let pixels = super::page_pixels(&bytes)?;
        Ok(Page {
            pixels,
            index,
            count: self.count,
        })
    }
}
fn load(stream: &InMemoryRandomAccessStream, bytes: &[u8]) -> windows::core::Result<PdfDocument> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    let n = stream.WriteAsync(&writer.DetachBuffer()?)?.join()?;
    if n as usize != bytes.len() {
        return Err(windows::core::Error::from_hresult(
            windows::Win32::Foundation::E_FAIL,
        ));
    }
    stream.Seek(0)?;
    PdfDocument::LoadFromStreamAsync(stream)?.join()
}
fn render(page: &windows::Data::Pdf::PdfPage) -> windows::core::Result<Vec<u8>> {
    let size = page.Size()?;
    let invalid = || windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL);
    if !(size.Width.is_finite() && size.Height.is_finite() && size.Width > 0. && size.Height > 0.) {
        return Err(invalid());
    }
    // Windows.Data.Pdf uses DIPs. Convert the raster budget using the
    // system DPI, restoring the worker's previous context before continuing.
    use windows_sys::Win32::UI::HiDpi::{
        GetDpiForSystem, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    let dpi = unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let dpi = GetDpiForSystem();
        if !old.is_null() {
            SetThreadDpiAwarenessContext(old);
        }
        dpi.max(96)
    };
    let target = (EDGE * 96 / dpi).max(1) as f32;
    let scale = target / size.Width.max(size.Height);
    let options = PdfPageRenderOptions::new()?;
    options.SetDestinationWidth(((scale * size.Width).round() as u32).clamp(1, EDGE))?;
    options.SetDestinationHeight(((scale * size.Height).round() as u32).clamp(1, EDGE))?;
    options.SetBitmapEncoderId(BitmapEncoder::PngEncoderId()?)?;
    let stream = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&stream, &options)?
        .join()?;
    let size = stream.Size()?;
    if !(1..=24 * 1024 * 1024).contains(&size) {
        return Err(invalid());
    }
    let n = size as u32;
    stream.Seek(0)?;
    let buffer = stream
        .ReadAsync(&Buffer::Create(n)?, n, InputStreamOptions::None)?
        .join()?;
    if buffer.Length()? != n {
        return Err(invalid());
    }
    let mut data = vec![0; n as usize];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut data)?;
    Ok(data)
}
