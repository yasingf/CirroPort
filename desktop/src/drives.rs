//! Native file system and explicitly selected offline examples.
use super::*;
use cirroport_core::{Directory, Listing, Page, SortColumn, SortOrder};
use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

pub struct Local(pub PathBuf);
impl Drive for Local {
    fn provider_name(&self) -> &'static str {
        "本地文件"
    }
    fn list(&self, location: Directory) -> Listing<'_> {
        let dir = location
            .folder
            .map(PathBuf::from)
            .unwrap_or_else(|| self.0.clone());
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                read_directory(&dir, location.sort.unwrap_or_default())
            })
            .await
            .map_err(|_| ListError::Unavailable)?
        })
    }
}

fn read_directory(dir: &Path, order: SortOrder) -> Result<Page, ListError> {
    let mut entries = Vec::new();
    for item in fs::read_dir(dir)
        .map_err(|_| ListError::InvalidLocation)?
        .flatten()
    {
        let Some(id) = item.path().to_str().map(String::from) else {
            continue;
        };
        let Ok(meta) = item.metadata() else { continue };
        let kind = if meta.is_dir() {
            ItemKind::Folder {
                locator: id.clone(),
            }
        } else {
            ItemKind::File { bytes: meta.len() }
        };
        let modified = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|t| t.as_secs() as i64);
        entries.push(Entry {
            id,
            name: item.file_name().to_string_lossy().into_owned(),
            kind,
            modified,
        });
    }
    sort_entries(&mut entries, order, false);
    Ok(Page {
        entries,
        next: None,
    })
}

// Keep directories before files in either direction. Compare raw values, not formatted labels.
fn sort_entries(entries: &mut [Entry], order: SortOrder, demo: bool) {
    let file = |e: &Entry| matches!(e.kind, ItemKind::File { .. });
    let key = |entry: &Entry| {
        let number = match order.column {
            SortColumn::Name => 0,
            SortColumn::Size => match entry.kind {
                ItemKind::File { bytes } => bytes as i128,
                ItemKind::Folder { .. } if demo => {
                    sample(&entry.name).map_or(0, |s| (s.1 * 1073741824.) as i128)
                }
                ItemKind::Folder { .. } => 0,
            },
            SortColumn::Modified => i128::from(entry.modified.unwrap_or(0)),
        };
        (number, entry.name.to_lowercase(), entry.name.clone())
    };
    if order.descending {
        entries.sort_by_cached_key(|e| (file(e), std::cmp::Reverse(key(e))));
    } else {
        entries.sort_by_cached_key(|e| (file(e), key(e)));
    }
}

pub fn size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut amount = bytes as f64;
    let mut unit = "KB";
    for next in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        amount /= 1024.;
        unit = next;
        if amount < 1024. {
            break;
        }
    }
    let formatted = format!("{amount:.2}");
    format!(
        "{} {unit}",
        formatted.trim_end_matches('0').trim_end_matches('.')
    )
}
pub fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

struct Sample(&'static str, f64, &'static str, &'static str, i32, bool);
const EXAMPLES: [&[Sample]; 4] = [
    &[
        Sample(
            "Encrypted_Vault_Backup",
            12.4,
            "昨天 21:30",
            "加密文件夹 · 48 项",
            0,
            true,
        ),
        Sample(
            "4K_Master_Demo_2026.mkv",
            6.82,
            "今天 10:12",
            "Matroska 视频",
            2,
            false,
        ),
        Sample(
            "CirroPort_Build_Artifacts.zip",
            1.45,
            "12-13 18:05",
            "ZIP 压缩归档",
            0,
            false,
        ),
        Sample(
            "CirroPort_Icon_Spec.fig",
            0.18,
            "12-12 16:40",
            "设计源文件",
            -1,
            false,
        ),
        Sample(
            "ShareSync_Subscriptions",
            43.9,
            "今天 08:00",
            "自动同步目录",
            1,
            true,
        ),
    ],
    &[
        Sample(
            "4K_HDR_Cinema_Collection",
            186.4,
            "今天 11:20",
            "影视文件夹",
            2,
            true,
        ),
        Sample(
            "Design_Reference_Books_2026.zip",
            3.12,
            "昨天 16:40",
            "压缩归档",
            -1,
            false,
        ),
        Sample(
            "Product_Keynote_Raw.mov",
            4.50,
            "12-14 09:30",
            "视频",
            1,
            false,
        ),
        Sample(
            "Personal_Notes_Archive",
            0.5,
            "12-11 20:15",
            "加密文件夹",
            0,
            true,
        ),
    ],
    &[
        Sample(
            "Rust_Toolchain_Mirrors",
            24.6,
            "今天 09:05",
            "直链目录",
            2,
            true,
        ),
        Sample(
            "Windows11_SDK_Offline.iso",
            7.8,
            "昨天 14:50",
            "系统映像",
            -1,
            false,
        ),
        Sample(
            "Archive_2026.tar.gz",
            2.1,
            "12-12 10:12",
            "压缩归档",
            0,
            false,
        ),
    ],
    &[
        Sample(
            "Blender_Celadon_Renders",
            2.35,
            "今天 15:12",
            "实时备份中",
            1,
            true,
        ),
        Sample(
            "Local_Workspace_Export.tar.zst",
            0.822,
            "今天 14:40",
            "仅本机",
            -1,
            false,
        ),
        Sample(
            "CirroPort_Setup_2.4.2_x64.msi",
            0.061,
            "昨天 19:20",
            "仅本机",
            -1,
            false,
        ),
        Sample(
            "UI_Motion_Demo_Capture.mp4",
            0.408,
            "12-14 11:05",
            "已同步 · 百度",
            1,
            false,
        ),
    ],
];

fn sample(name: &str) -> Option<&'static Sample> {
    EXAMPLES.iter().flat_map(|v| v.iter()).find(|s| s.0 == name)
}

fn sample_time(value: &str) -> Option<i64> {
    // The offline fixtures use 15 December 2026 as their reference date.
    let stamp = value.replace("今天", "12-15").replace("昨天", "12-14");
    chrono::NaiveDateTime::parse_from_str(&format!("2026-{stamp}"), "%Y-%m-%d %H:%M")
        .ok()
        .map(|date| date.and_utc().timestamp())
}

pub struct Example(pub usize);
impl Drive for Example {
    fn provider_name(&self) -> &'static str {
        ["百度网盘", "夸克网盘", "123云盘", "本地文件"][self.0]
    }
    fn list(&self, location: Directory) -> Listing<'_> {
        Box::pin(async move {
            let mut entries: Vec<Entry> = if let Some(folder) = location.folder {
                reader::SAMPLES
                    .iter()
                    .map(|(name, bytes)| Entry {
                        id: format!("{folder}/{name}"),
                        name: (*name).into(),
                        kind: ItemKind::File {
                            bytes: bytes.len() as u64,
                        },
                        modified: None,
                    })
                    .collect()
            } else {
                EXAMPLES[self.0]
                    .iter()
                    .enumerate()
                    .map(|(idx, s)| Entry {
                        id: format!("example/{}/{idx}", self.0),
                        name: s.0.into(),
                        modified: sample_time(s.2),
                        kind: if s.5 {
                            ItemKind::Folder {
                                locator: s.0.into(),
                            }
                        } else {
                            ItemKind::File {
                                bytes: (s.1 * 1073741824.) as u64,
                            }
                        },
                    })
                    .collect()
            };
            if let Some(sort) = location.sort {
                sort_entries(&mut entries, sort, true);
            }
            Ok(Page {
                entries,
                next: None,
            })
        })
    }
}

pub fn describe(entry: &Entry, demo: bool, local: bool) -> FileRow {
    let mut row = FileRow::from(entry);
    row.tag = -1;
    row.status = if local { "仅本机" } else { "" }.into();
    row.stamp = entry
        .modified
        .and_then(|v| chrono::DateTime::from_timestamp(v, 0))
        .map(|time| {
            time.with_timezone(&chrono::Local)
                .format("%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "—".into())
        .into();
    let suffix = entry.name.rsplit('.').next().unwrap_or("").to_lowercase();
    let (kind, description) = match &entry.kind {
        ItemKind::Folder { .. } => {
            row.size = "—".into();
            ("folder", "文件夹")
        }
        ItemKind::File { bytes } => {
            row.size = size(*bytes).into();
            match suffix.as_str() {
                "mp4" | "m4v" | "mkv" | "webm" | "avi" | "mov" | "wmv" | "flv" | "ts" => {
                    ("video", "视频")
                }
                "jpg" | "jpeg" | "jfif" | "png" | "gif" | "webp" | "bmp" => ("image", "图片"),
                "docx" => ("docx", "Word 文档"),
                "pdf" => ("pdf", "PDF 文档"),
                "xlsx" => ("xlsx", "Excel 工作簿"),
                "pptx" => ("pptx", "PowerPoint 演示文稿"),
                ext if reader::is_text(ext) => ("text", "文本"),
                "zip" | "7z" | "gz" | "rar" | "tar" | "zst" => ("zip", "压缩文件"),
                _ => ("doc", "文件"),
            }
        }
    };
    row.kind = kind.into();
    row.description = description.into();
    if demo {
        if let Some(sample) = sample(&entry.name) {
            let bytes = (sample.1 * 1073741824.) as u64;
            row.size = size(bytes).into();
            row.bytes = bytes.to_string().into();
            row.stamp = sample.2.into();
            row.description = sample.3.into();
            row.tag = sample.4;
            if local {
                row.status = sample.3.into();
            }
        }
    }
    row
}
