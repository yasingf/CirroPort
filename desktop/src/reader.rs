use super::*;
use std::time::Duration;
use tokio::io::AsyncReadExt;

const TEXT_LIMIT: u64 = 64 * 1024;
const MAX_LINES: usize = 2048;

pub fn is_text(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "log"
            | "csv"
            | "tsv"
            | "json"
            | "yaml"
            | "yml"
            | "ini"
            | "toml"
            | "xml"
            | "html"
            | "css"
            | "rs"
            | "py"
            | "js"
            | "sh"
            | "c"
            | "cpp"
            | "h"
            | "sql"
            | "srt"
            | "vtt"
            | "lrc"
            | "conf"
            | "tex"
            | "java"
            | "go"
    )
}

fn decode(bytes: &[u8], truncated: bool) -> Result<(String, String), &'static str> {
    use encoding_rs::{Encoding, GBK, UTF_8};
    let (enc, skip) = Encoding::for_bom(bytes).unwrap_or((UTF_8, 0));
    let bytes = &bytes[skip..];
    let (value, encoding) = if enc == UTF_8 {
        match std::str::from_utf8(bytes) {
            Ok(s) => (s.to_owned(), "UTF-8"),
            Err(e) if truncated && e.error_len().is_none() => (
                std::str::from_utf8(&bytes[..e.valid_up_to()])
                    .unwrap()
                    .to_owned(),
                "UTF-8",
            ),
            Err(_) if skip == 0 => {
                let (s, bad) = GBK.decode_without_bom_handling(bytes);
                if bad && !(truncated && s.ends_with('\u{fffd}')) {
                    return Err("暂不支持此文本编码");
                }
                (s.trim_end_matches('\u{fffd}').to_owned(), "GBK")
            }
            _ => return Err("无法识别文本编码"),
        }
    } else {
        let (s, bad) = enc.decode_without_bom_handling(bytes);
        if bad && !truncated {
            return Err("无法识别文本编码");
        }
        (s.trim_end_matches('\u{fffd}').to_owned(), enc.name())
    };
    if value
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\r' | '\t' | '\n' | '\x0c'))
    {
        return Err("此文件包含二进制数据");
    }
    let note = if value.lines().count() > MAX_LINES {
        "前 2,048 行"
    } else if truncated {
        "前 64 KiB"
    } else if value.is_empty() {
        "空文件"
    } else {
        "纯文本"
    };
    Ok((value, format!("{encoding}  ·  {note}")))
}

mod office;
mod pdf;
mod picture;
use cirroport_baidu::BaiduDrive;

type ReadResult<T> = Result<T, &'static str>;
type Pixels = slint::SharedPixelBuffer<slint::Rgba8Pixel>;
const MIB: u64 = 1024 * 1024;
const SAMPLE_TEXT: &[u8] =
    "CirroPort\n\n这里是文本预览示例。\n\n可直接查看文档、日志和代码文件。".as_bytes();
const SAMPLE_PNG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/mark.png"));
const SAMPLE_PDF: &[u8] = include_bytes!("../assets/samples/guide.pdf");
const SAMPLE_DOC: &[u8] = include_bytes!("../assets/samples/guide.docx");
pub(super) const SAMPLES: [(&str, &[u8]); 4] = [
    ("README.txt", SAMPLE_TEXT),
    ("云帆入港.png", SAMPLE_PNG),
    ("预览指南.pdf", SAMPLE_PDF),
    ("快捷操作.docx", SAMPLE_DOC),
];

enum Source {
    Example(&'static [u8]),
    Local(String),
    Remote(Arc<BaiduDrive>, String),
}
fn limit(kind: &str, size: u64) -> ReadResult<u64> {
    match kind {
        "text" => Ok(size.min(TEXT_LIMIT)),
        "image" if size > 16 * MIB => Err("图片超过 16 MiB，暂不支持预览"),
        "pdf" if size > 32 * MIB => Err("PDF 超过 32 MiB，暂不支持预览"),
        "docx" | "xlsx" | "pptx" if size > 12 * MIB => Err("文档超过 12 MiB，暂不支持预览"),
        "image" | "pdf" | "docx" | "xlsx" | "pptx" if size == 0 => Err("文件为空"),
        "image" | "pdf" | "docx" | "xlsx" | "pptx" => Ok(size),
        _ => Err("暂不支持此文件类型"),
    }
}
impl Source {
    async fn read(self, kind: &str, size: u64) -> ReadResult<Vec<u8>> {
        let len = limit(kind, size)?;
        let mut bytes = Vec::new();
        match self {
            Self::Local(path) => {
                let file = tokio::fs::File::open(path)
                    .await
                    .map_err(|_| "无法打开文件")?;
                if !file
                    .metadata()
                    .await
                    .is_ok_and(|m| m.is_file() && m.len() == size)
                {
                    return Err("文件已变更，请刷新后重试");
                }
                bytes.resize(len as usize, 0);
                file.take(len)
                    .read_exact(&mut bytes)
                    .await
                    .map_err(|_| "读取文件失败")?;
            }
            Self::Remote(drive, path) if len > 0 => {
                let file = drive
                    .preview(&path, size)
                    .await
                    .ok_or("无法获取预览地址，请刷新列表后重试")?;
                bytes.reserve_exact(len as usize);
                file.copy_range(0, len - 1, &mut bytes)
                    .await
                    .map_err(|_| "读取失败，请刷新列表后重试")?;
            }
            Self::Remote(_, _) => {}
            Self::Example(data) => bytes.extend_from_slice(data),
        }
        if bytes.len() as u64 != len {
            return Err("文件读取不完整，请刷新后重试");
        }
        Ok(bytes)
    }
}
enum View {
    Lines(String, String),
    Photo(picture::Picture),
    Page(pdf::Document, pdf::Page),
}
// Limit simultaneous image/Office allocations even when a user switches
// files while an old blocking decode is winding down.
static DECODE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> ReadResult<T> + Send + 'static,
) -> ReadResult<T> {
    let permit = DECODE.acquire().await.map_err(|_| "读取中断")?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        f()
    })
    .await
    .map_err(|_| "无法解析此文件")?
}

async fn load(source: Source, kind: String, size: u64) -> ReadResult<View> {
    let bytes = source.read(&kind, size).await?;
    if kind == "pdf" {
        let doc = pdf::Document::open(bytes)?;
        let page = doc.page(0).await?;
        return Ok(View::Page(doc, page));
    }
    blocking(move || {
        if kind == "image" {
            return picture::decode(&bytes, false).map(View::Photo);
        }
        let (text, note) = if kind == "text" {
            decode(&bytes, size > TEXT_LIMIT)?
        } else {
            office::read(&bytes, &kind)?
        };
        Ok(View::Lines(text, note))
    })
    .await
}

#[derive(Default)]
pub(super) struct Reader {
    id: Cell<u64>,
    job: RefCell<Option<AbortHandle>>,
    document: RefCell<Option<pdf::Document>>,
    thumbnail: RefCell<Option<AbortHandle>>,
    selected: RefCell<String>,
}
impl Reader {
    fn cancel_thumbnail(&self) {
        if let Some(handle) = self.thumbnail.take() {
            handle.abort();
        }
    }
    pub(super) fn stop(&self, w: &Shell) {
        self.id.set(self.id.get().wrapping_add(1));
        if let Some(handle) = self.job.take() {
            handle.abort();
        }
        self.document.take();
        self.cancel_thumbnail();
        let ui = w.global::<Ui>();
        ui.set_read_lines(Default::default());
        ui.set_read_notice("".into());
        ui.set_read_image(Default::default());
        ui.set_read_busy(false);
        ui.set_read_error("".into());
        ui.set_read_index(0);
        ui.set_read_total(0);
        ui.set_read_zoom(100);
    }
}
impl Controller {
    fn source(&self, ui: &Ui<'_>, row: &FileRow) -> ReadResult<Source> {
        if ui.get_demo() {
            return SAMPLES
                .iter()
                .find(|(name, _)| row.name == *name)
                .map(|(_, s)| Source::Example(s))
                .ok_or("暂无示例内容");
        }
        if ui.get_page() == 3 {
            return Ok(Source::Local(row.id.to_string()));
        }
        if ui.get_page() != 0 {
            return Err("暂不支持此网盘");
        }
        Ok(Source::Remote(
            self.active_drive().ok_or("请重新登录")?,
            self.cloud_path(&row.name),
        ))
    }

    // Never fetch an original merely because a cloud row became selected.
    pub(super) fn sync_thumbnail(self: &Rc<Self>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        let row = ui.get_current();
        let key = if ui.get_count() == 1 && row.kind == "image" {
            format!("{}:{}:{}:{}", ui.get_page(), row.id, row.stamp, row.bytes)
        } else {
            String::new()
        };
        if *self.reader.selected.borrow() == key {
            return;
        }
        self.reader.cancel_thumbnail();
        self.reader.selected.replace(key.clone());
        ui.set_thumb(Default::default());
        let size = row.bytes.parse().unwrap_or(0);
        if key.is_empty()
            || ui.get_modal() != 0
            || (!ui.get_demo() && ui.get_page() != 3)
            || !ui.get_inspector()
            || size > 4 * MIB
        {
            return;
        }
        let Ok(source) = self.source(&ui, &row) else {
            return;
        };
        let work = self.io.spawn(async move {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let bytes = source.read("image", size).await?;
            blocking(move || picture::decode(&bytes, true).map(|p| p.thumb)).await
        });
        self.reader.thumbnail.replace(Some(work.abort_handle()));
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let Ok(Ok(thumb)) = work.await else { return };
            let Some(c) = weak.upgrade() else { return };
            let Some(w) = c.window.upgrade() else { return };
            let ui = w.global::<Ui>();
            if *c.reader.selected.borrow() == key && !ui.get_locked() && ui.get_modal() == 0 {
                ui.set_thumb(slint::Image::from_rgba8(thumb));
            }
        })
        .unwrap();
    }

    pub(super) fn preview_file(self: &Rc<Self>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if !ui.get_can_preview() || ui.get_locked() || ui.get_modal() != 0 {
            return;
        }
        self.reader.stop(&w);
        let row = ui.get_current();
        let size = row.bytes.parse().unwrap_or_default();
        let source = self.source(&ui, &row);
        let kind = row.kind.to_string();
        ui.set_modal(7);
        if kind == "image" {
            let mut count = 0;
            for item in self.rows.iter().filter(|r| r.kind == "image") {
                count += 1;
                if item.id == row.id {
                    ui.set_read_index(count);
                }
            }
            ui.set_read_total(count);
        }
        self.read_task(async move { load(source?, kind, size).await });
    }

    pub(super) fn turn_page(self: &Rc<Self>, delta: i32) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_locked() || ui.get_modal() != 7 {
            return;
        }
        let next = ui.get_read_index() + delta;
        if next < 1 || next > ui.get_read_total() {
            return;
        }
        if ui.get_current().kind == "image" {
            let idx = self
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| r.kind == "image")
                .nth((next - 1) as usize)
                .map(|(i, _)| i);
            if let Some(idx) = idx {
                self.mark(idx, false, false);
                ui.set_modal(0);
                self.preview_file();
            }
        } else if !ui.get_read_busy() {
            let Some(doc) = self.reader.document.borrow().clone() else {
                return;
            };
            self.read_task(async move {
                let page = doc.page((next - 1) as u32).await?;
                Ok(View::Page(doc, page))
            });
        }
    }

    fn read_task(
        self: &Rc<Self>,
        job: impl std::future::Future<Output = ReadResult<View>> + Send + 'static,
    ) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        ui.set_read_busy(true);
        ui.set_read_error("".into());
        let id = self.reader.id.get();
        let work = self.io.spawn(async move {
            tokio::time::timeout(Duration::from_secs(90), job)
                .await
                .unwrap_or(Err("读取超时，请稍后重试"))
        });
        self.reader.job.replace(Some(work.abort_handle()));
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = work.await.unwrap_or(Err("读取中断"));
            let Some(c) = weak.upgrade() else { return };
            if id != c.reader.id.get() {
                return;
            }
            c.reader.job.take();
            let Some(w) = c.window.upgrade() else { return };
            let ui = w.global::<Ui>();
            if ui.get_locked() || ui.get_modal() != 7 {
                return;
            }
            ui.set_read_busy(false);
            match result {
                Err(message) => ui.set_read_error(message.into()),
                Ok(View::Photo(photo)) => {
                    ui.set_thumb(slint::Image::from_rgba8(photo.thumb));
                    ui.set_read_image(slint::Image::from_rgba8(photo.pixels));
                    ui.set_read_notice(photo.label.into());
                }
                Ok(View::Page(doc, page)) => {
                    c.reader.document.replace(Some(doc));
                    ui.set_read_index(page.index as i32 + 1);
                    ui.set_read_total(page.count as i32);
                    ui.set_read_image(slint::Image::from_rgba8(page.pixels));
                    ui.set_read_notice("PDF".into());
                }
                Ok(View::Lines(body, note)) => {
                    let mut lines = Vec::new();
                    for line in body.lines().take(MAX_LINES) {
                        let mut from = 0;
                        for (idx, (byte, _)) in line.char_indices().enumerate() {
                            if idx > 0 && idx % 512 == 0 {
                                lines.push(slint::SharedString::from(&line[from..byte]));
                                from = byte;
                            }
                        }
                        lines.push(slint::SharedString::from(&line[from..]));
                    }
                    ui.set_read_lines(Rc::new(VecModel::from(lines)).into());
                    ui.set_read_notice(note.into());
                }
            }
        })
        .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits_precede_local_and_network_access() {
        assert_eq!(limit("text", u64::MAX), Ok(TEXT_LIMIT));
        for (kind, mib) in [
            ("image", 16),
            ("pdf", 32),
            ("docx", 12),
            ("pptx", 12),
            ("xlsx", 12),
        ] {
            assert_eq!(limit(kind, mib * MIB), Ok(mib * MIB));
            assert!(limit(kind, mib * MIB + 1).is_err());
            assert!(limit(kind, 0).is_err());
        }
        assert!(limit("video", 200).is_err());
    }
    #[test]
    fn plain_text_tolerates_partial_last_character_and_rejects_binary() {
        for (raw, cut, expected) in [
            (&b"\xef\xbb\xbfok"[..], false, "ok"),
            (&b"ok\xe6\x96"[..], true, "ok"),
            (&b"\xff\xfe\x2d\x4e"[..], false, "中"),
            (&b"\xd6\xd0\xce\xc4"[..], false, "中文"),
            (&b""[..], false, ""),
        ] {
            let Ok((s, _)) = decode(raw, cut) else {
                panic!()
            };
            assert_eq!(s, expected);
        }
        assert!(decode(b"x\0y", false).is_err());
    }
}
