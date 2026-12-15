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

#[derive(Default)]
pub(super) struct Reader {
    id: Cell<u64>,
    job: RefCell<Option<AbortHandle>>,
}
impl Reader {
    pub(super) fn stop(&self, w: &Shell) {
        self.id.set(self.id.get().wrapping_add(1));
        if let Some(handle) = self.job.take() {
            handle.abort();
        }
        let ui = w.global::<Ui>();
        ui.set_read_lines(Default::default());
        ui.set_read_notice("".into());
    }
}

impl Controller {
    pub(super) fn preview_file(self: &Rc<Self>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if !ui.get_can_preview() || ui.get_locked() || ui.get_modal() != 0 {
            return;
        }
        let row = ui.get_current();
        let local = ui.get_page() == 3;
        let demo = ui.get_demo();
        self.reader.stop(&w);
        ui.set_modal(7);
        ui.set_read_notice("正在读取文本…".into());
        let size = row.bytes.parse::<u64>().unwrap_or(0);
        let path = if local {
            row.id.to_string()
        } else {
            self.cloud_path(&row.name)
        };
        let drive = self.active_drive();
        let id = self.reader.id.get();
        let work = self.io.spawn(async move {
            let load = async move {
                if demo {
                    return decode(
                        "CirroPort\n\n这里是文本预览示例。\n\n可直接查看文档、日志和代码文件。"
                            .as_bytes(),
                        false,
                    );
                }
                let len = size.min(TEXT_LIMIT);
                let mut bytes = Vec::new();
                if local {
                    let file = tokio::fs::File::open(&path)
                        .await
                        .map_err(|_| "无法打开文件")?;
                    if !file.metadata().await.is_ok_and(|m| m.is_file()) {
                        return Err("无法打开文件");
                    }
                    file.take(TEXT_LIMIT)
                        .read_to_end(&mut bytes)
                        .await
                        .map_err(|_| "读取文件失败")?;
                } else if size > 0 {
                    let file = drive
                        .ok_or("请重新登录")?
                        .preview(&path, size)
                        .await
                        .ok_or("无法获取预览地址，请刷新列表后重试")?;
                    file.copy_range(0, len - 1, &mut bytes)
                        .await
                        .map_err(|_| "无法读取文本，请刷新列表后重试")?;
                }
                decode(&bytes, size > TEXT_LIMIT)
            };
            tokio::time::timeout(Duration::from_secs(24), load)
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
            match result {
                Err(message) => ui.set_read_notice(message.into()),
                Ok((body, note)) => {
                    let mut lines = Vec::new();
                    for line in body.lines().take(MAX_LINES) {
                        // Bound shaping work for single-line logs and compressed JSON.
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
