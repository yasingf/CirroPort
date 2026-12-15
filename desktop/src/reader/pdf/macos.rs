use super::*;
use std::ffi::c_void;
extern "C" {
    fn cp_pdf_open(bytes: *const u8, len: usize, count: *mut u32) -> *mut c_void;
    fn cp_pdf_size(doc: *mut c_void, index: u32, edge: u32, w: *mut u32, h: *mut u32) -> bool;
    fn cp_pdf_draw(doc: *mut c_void, index: u32, w: u32, h: u32, out: *mut u8) -> bool;
    fn cp_pdf_close(doc: *mut c_void);
}
pub(super) struct File {
    doc: *mut c_void,
    count: u32,
}
impl Drop for File {
    fn drop(&mut self) {
        unsafe { cp_pdf_close(self.doc) }
    }
}
impl File {
    pub fn open(bytes: Vec<u8>) -> ReadResult<Self> {
        let mut count = 0;
        // The provider retains its own immutable copy of the data.
        let doc = unsafe { cp_pdf_open(bytes.as_ptr(), bytes.len(), &mut count) };
        if doc.is_null() {
            return Err(INVALID);
        }
        Ok(Self { doc, count })
    }
    pub fn page(&self, index: u32) -> ReadResult<Page> {
        let (mut w, mut h) = (0, 0);
        if index >= self.count
            || !unsafe { cp_pdf_size(self.doc, index, EDGE, &mut w, &mut h) }
            || !(1..=EDGE).contains(&w)
            || !(1..=EDGE).contains(&h)
        {
            return Err(RENDER);
        }
        let mut pixels = Pixels::new(w, h);
        // The bitmap context writes w*h RGBA pixels synchronously.
        if !unsafe { cp_pdf_draw(self.doc, index, w, h, pixels.make_mut_bytes().as_mut_ptr()) } {
            return Err(RENDER);
        }
        Ok(Page {
            pixels,
            index,
            count: self.count,
        })
    }
}
