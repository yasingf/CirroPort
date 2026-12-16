use super::*;
use std::{fs, path::Path, time::UNIX_EPOCH};

#[derive(PartialEq)]
pub(super) struct Selection {
    page: i32,
    uid: Option<u64>,
    directory: String,
    entries: Vec<Entry>,
}

impl Controller {
    fn selection_to_delete(&self) -> Option<Selection> {
        let w = self.window.upgrade()?;
        let ui = w.global::<Ui>();
        if ui.get_demo() || !ui.get_connected() || ui.get_count() < 1 {
            return None;
        }
        let entries = self.selected_entries();
        if entries.len() != ui.get_count() as usize {
            return None;
        }
        let folder = self.history.borrow().last()?.1.clone();
        let (uid, directory) = match ui.get_page() {
            0 => (
                Some(self.active_drive()?.session().uid),
                folder.unwrap_or_else(|| "/".into()),
            ),
            3 => (
                None,
                folder.unwrap_or(self.local.borrow().to_str()?.to_owned()),
            ),
            _ => return None,
        };
        Some(Selection {
            page: ui.get_page(),
            uid,
            directory,
            entries,
        })
    }

    pub(super) fn ask_delete(&self) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_modal() != 0 || ui.get_count() == 0 || !ui.get_file_page() || ui.get_login() {
            return;
        }
        let selection = self.selection_to_delete();
        if selection.is_none() && !ui.get_demo() {
            self.notify("无法确认所选项目，请刷新后重试");
            return;
        }
        self.deletion.replace(selection);
        let names = self
            .rows
            .iter()
            .filter(|r| r.selected)
            .take(3)
            .map(|r| r.name.to_string())
            .collect::<Vec<_>>();
        ui.set_delete_names(names.join("、").into());
        ui.set_delete_folder(self.rows.iter().any(|r| r.selected && r.is_folder));
        ui.set_modal(4);
    }

    pub(super) fn confirm_delete(self: &Rc<Self>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_modal() != 4 || ui.get_file_busy() {
            return;
        }
        if ui.get_demo() {
            self.rows
                .set_vec(self.rows.iter().filter(|r| !r.selected).collect::<Vec<_>>());
            ui.set_modal(0);
            self.command("clear");
            return;
        }
        let Some(selection) = self.deletion.take() else {
            return;
        };
        if self.selection_to_delete().as_ref() != Some(&selection) {
            ui.set_modal(0);
            self.notify("目录或所选项目已变化，已取消删除");
            return;
        }
        let count = selection.entries.len();
        let work = if selection.page == 0 {
            let Some(drive) = self.active_drive() else {
                return;
            };
            self.io.spawn(async move {
                match tokio::time::timeout(
                    std::time::Duration::from_secs(50),
                    drive.delete_selection(&selection.directory, &selection.entries),
                )
                .await
                {
                    Ok(Ok(())) => format!("已向百度网盘提交 {count} 项删除请求"),
                    Ok(Err(error)) => error.to_owned(),
                    Err(_) => "结果未确认，请在百度网盘核对".into(),
                }
            })
        } else {
            self.io.spawn_blocking(move || recycle(&selection, trash))
        };
        ui.set_file_busy(true);
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let message = work
                .await
                .unwrap_or_else(|_| "结果未确认，请刷新核对".into());
            let Some(c) = weak.upgrade() else { return };
            let Some(w) = c.window.upgrade() else { return };
            let ui = w.global::<Ui>();
            ui.set_file_busy(false);
            ui.set_modal(0);
            c.command("refresh");
            c.notify(&message);
        })
        .unwrap();
    }
}

fn matches_local(parent: &Path, e: &Entry) -> bool {
    let path = Path::new(&e.id);
    if !path.is_absolute()
        || path.parent() != Some(parent)
        || path.file_name() != Some(e.name.as_ref())
    {
        return false;
    }
    let Ok(m) = fs::symlink_metadata(path) else {
        return false;
    };
    let modified = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|t| t.as_secs() as i64);
    let kind = match &e.kind {
        ItemKind::Folder { locator } => m.is_dir() && locator == &e.id,
        ItemKind::File { bytes } => !m.is_dir() && m.len() == *bytes,
    };
    kind && modified == e.modified
}

fn recycle(s: &Selection, mut send: impl FnMut(&Path) -> bool) -> String {
    let parent = Path::new(&s.directory);
    if s.entries.iter().any(|e| !matches_local(parent, e)) {
        return "文件已变化，请刷新后重新选择".into();
    }
    let mut done = 0;
    for e in &s.entries {
        if !matches_local(parent, e) || !send(Path::new(&e.id)) {
            return format!("已移入回收站 {done} 项，其余未处理，请检查权限或文件占用");
        }
        done += 1;
    }
    format!("已将 {done} 项移入回收站")
}

#[cfg(windows)]
pub(super) fn trash(path: &Path) -> bool {
    use windows::{
        core::HSTRING,
        Win32::{System::Com::*, UI::Shell::*},
    };
    // COM is initialized and released on the same blocking worker. Ask the shell
    // to warn separately if the volume cannot recycle this item.
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return false;
        }
        let result = (|| -> windows::core::Result<bool> {
            let file: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            op.SetOperationFlags(
                FOFX_RECYCLEONDELETE
                    | FOF_ALLOWUNDO
                    | FOF_WANTNUKEWARNING
                    | FOF_NOCONFIRMATION
                    | FOF_NOERRORUI
                    | FOFX_EARLYFAILURE
                    | FOF_SILENT,
            )?;
            op.DeleteItem(&file, None)?;
            op.PerformOperations()?;
            Ok(!op.GetAnyOperationsAborted()?.as_bool())
        })();
        CoUninitialize();
        result.unwrap_or(false) && !path.try_exists().unwrap_or(true)
    }
}

#[cfg(target_os = "macos")]
pub(super) fn trash(path: &Path) -> bool {
    unsafe extern "C" {
        fn cp_trash(path: *const std::ffi::c_char) -> bool;
    }
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()) else {
        return false;
    };
    unsafe { cp_trash(path.as_ptr()) }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(super) fn trash(path: &Path) -> bool {
    std::process::Command::new("gio")
        .args(["trash", "--"])
        .arg(path)
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "moves one disposable fixture to the system trash"]
    fn system_trash_moves_only_selected_fixture() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("CirroPort-recycle-test.txt");
        let other = dir.path().join("untouched.txt");
        fs::write(&file, b"CirroPort QA").unwrap();
        fs::write(&other, b"keep").unwrap();
        assert!(trash(&file));
        assert!(!file.exists());
        assert_eq!(fs::read(&other).unwrap(), b"keep");
    }
    #[test]
    fn stale_or_outside_paths_cancel_whole_recycle_request() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("example");
        fs::write(&p, b"x").unwrap();
        let mut s = Selection {
            page: 3,
            uid: None,
            directory: dir.path().to_str().unwrap().to_owned(),
            entries: vec![Entry {
                id: p.to_str().unwrap().into(),
                name: "example".into(),
                kind: ItemKind::File { bytes: 1 },
                modified: Some(
                    fs::metadata(&p)
                        .unwrap()
                        .modified()
                        .unwrap()
                        .duration_since(UNIX_EPOCH)
                        .unwrap()
                        .as_secs() as i64,
                ),
            }],
        };
        assert!(recycle(&s, |_| false).contains("其余未处理"));
        assert!(recycle(&s, |_| true).contains("移入回收站"));
        s.directory = dir.path().join("nested").to_string_lossy().into_owned();
        assert!(recycle(&s, |_| panic!()).contains("变化"));
        s.directory = dir.path().to_string_lossy().into_owned();
        fs::write(p, b"changed").unwrap();
        assert!(recycle(&s, |_| panic!()).contains("变化"));
    }
}
