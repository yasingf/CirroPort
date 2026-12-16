//! Bind a cancel prompt to the original session and task, never to a list position.
use super::*;
use cirroport_baidu::BaiduDrive;
use cirroport_engine::downloader::engine::build_download_temp_path;
use same_file::Handle as FileHandle;
use std::{fs, path::Path, time::SystemTime};

pub(super) enum Pending {
    Demo(usize),
    Checking(Rc<()>),
    Ready(Arc<BaiduDrive>, String, Box<Files>),
    Stopping(tokio::task::JoinHandle<()>),
}

struct Snapshot {
    handle: FileHandle,
    length: u64,
    modified: SystemTime,
}

impl Snapshot {
    fn open(path: &Path) -> Option<Self> {
        let entry = fs::symlink_metadata(path).ok()?;
        if !entry.is_file() {
            return None;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if entry.file_attributes() & 0x400 != 0 {
                return None;
            }
        }
        let handle = FileHandle::from_path(path).ok()?;
        let metadata = handle.as_file().metadata().ok()?;
        Some(Self {
            handle,
            length: metadata.len(),
            modified: metadata.modified().ok()?,
        })
    }

    fn unchanged(&self, path: &Path, writing: bool) -> bool {
        Self::open(path).is_some_and(|now| {
            now.handle == self.handle
                && (writing || (now.length == self.length && now.modified == self.modified))
        })
    }
}

pub(super) struct Files {
    target: PathBuf,
    original: Option<Snapshot>,
    part_path: PathBuf,
    part: Option<Snapshot>,
}

impl Files {
    fn inspect(target: PathBuf, id: &str) -> Self {
        let part_path = build_download_temp_path(&target, id);
        Self {
            original: Snapshot::open(&target),
            part: Snapshot::open(&part_path),
            target,
            part_path,
        }
    }

    // Run only after the engine has drained writers and removed the journal.
    fn finish(
        self,
        keep_part: bool,
        keep_original: bool,
        recycle: impl FnOnce(&Path) -> bool,
    ) -> &'static str {
        let mut message = "已取消下载";
        if let Some(part) = self.part.filter(|_| !keep_part) {
            if !part.unchanged(&self.part_path, true) {
                return "已取消下载，临时文件已变化，未清理本机文件";
            }
            drop(part);
            if fs::remove_file(&self.part_path).is_err() {
                return "已取消下载，临时文件清理失败，已保留原文件";
            }
            message = "已取消下载并清理临时文件";
        }
        if let Some(original) = self.original.filter(|_| !keep_original) {
            if !original.unchanged(&self.target, false) {
                return "已取消下载，原有文件已变化，未移入回收站";
            }
            drop(original);
            if !recycle(&self.target) {
                return "已取消下载，原有文件未移入回收站";
            }
            message = "已取消下载，原有文件已移入回收站";
        }
        message
    }
}

impl Controller {
    pub(super) fn ask_download_cancel(self: &Rc<Self>, index: i32) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_locked() || ui.get_login() || ui.get_modal() != 0 || ui.get_page() != 4 {
            return;
        }
        let tasks = self.tasks.borrow();
        let Some(task) = tasks.get(index as usize) else {
            return;
        };
        if task.queue != 0
            || !matches!(
                task.job.state.as_str(),
                "waiting" | "download" | "paused" | "failed"
            )
        {
            return;
        }
        ui.set_cancel_name(task.job.name.clone());
        ui.set_keep_download(true);
        ui.set_keep_original(true);
        ui.set_has_part(false);
        ui.set_original_size("".into());
        ui.set_cancel_path("".into());
        ui.set_cancel_checking(!ui.get_demo());
        ui.set_overlay(0);
        if ui.get_demo() {
            self.download_cancel
                .replace(Some(Pending::Demo(index as usize)));
            ui.set_cancel_path("示例任务，不会修改本机文件".into());
            ui.set_has_part(true);
            ui.set_original_size("示例".into());
            ui.set_modal(10);
            return;
        }
        let Some(drive) = self.active_drive() else {
            return;
        };
        let Some(manager) = drive.downloads() else {
            return;
        };
        let id = task.id.clone();
        let check = Rc::new(());
        self.download_cancel
            .replace(Some(Pending::Checking(check.clone())));
        ui.set_modal(10);
        let work = self.io.spawn(async move {
            let t = manager.get_task(&id).await?;
            tokio::task::spawn_blocking(move || {
                let files = Files::inspect(t.local_path, &id);
                (id, files)
            })
            .await
            .ok()
        });
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = work.await.ok().flatten();
            let Some(c) = weak.upgrade() else { return };
            let Some(w) = c.window.upgrade() else { return };
            let ui = w.global::<Ui>();
            if !matches!(&*c.download_cancel.borrow(), Some(Pending::Checking(token)) if Rc::ptr_eq(&check, token)) {
                return;
            }
            ui.set_cancel_checking(false);
            let Some((id, files)) = result else {
                c.command("escape");
                c.notify("任务已变化，请刷新后重试");
                return;
            };
            ui.set_cancel_path(files.target.to_string_lossy().as_ref().into());
            ui.set_has_part(files.part.is_some());
            if let Some(original) = &files.original {
                ui.set_original_size(drives::size(original.length).into());
            }
            c.download_cancel.replace(Some(Pending::Ready(drive, id, Box::new(files))));
        }).unwrap();
    }

    pub(super) fn confirm_download_cancel(self: &Rc<Self>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_page() != 4 || ui.get_file_busy() || ui.get_cancel_checking() {
            return;
        }
        let (drive, id, files) = match self.download_cancel.take() {
            Some(Pending::Demo(index)) if ui.get_demo() => {
                let mut tasks = self.tasks.borrow_mut();
                if tasks
                    .get(index)
                    .is_some_and(|t| t.queue == 0 && t.job.name == ui.get_cancel_name())
                {
                    tasks.remove(index);
                }
                drop(tasks);
                ui.set_modal(0);
                self.tasks_refresh();
                self.notify("已取消示例下载");
                return;
            }
            Some(Pending::Ready(drive, id, files))
                if !ui.get_demo()
                    && self.active_drive().is_some_and(|d| Arc::ptr_eq(&d, &drive)) =>
            {
                (drive, id, files)
            }
            _ => {
                ui.set_modal(0);
                self.notify("任务或账号已变化，未取消下载");
                return;
            }
        };
        let Some(manager) = drive.downloads() else {
            ui.set_modal(0);
            self.notify("下载队列已关闭");
            return;
        };
        let keep_part = ui.get_keep_download();
        let keep_original = ui.get_keep_original();
        ui.set_file_busy(true);
        let (send, receive) = tokio::sync::oneshot::channel();
        let work = self.io.spawn(async move {
            let message = match manager.cancel_session_download(&id, &files.target).await {
                Ok(true) => tokio::task::spawn_blocking(move || {
                    files.finish(keep_part, keep_original, delete::trash)
                })
                .await
                .unwrap_or("已取消下载，请检查本机文件"),
                Ok(false) => "任务已结束或状态已变化，未处理本机文件",
                Err(_) => "续传记录清理失败，已保留本机文件",
            };
            let _ = send.send(message);
        });
        self.download_cancel.replace(Some(Pending::Stopping(work)));
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let message = receive.await.unwrap_or("取消结果未知，请检查下载队列");
            let Some(c) = weak.upgrade() else { return };
            let Some(w) = c.window.upgrade() else { return };
            c.download_cancel.take();
            let ui = w.global::<Ui>();
            ui.set_file_busy(false);
            ui.set_modal(0);
            c.poll_downloads();
            c.notify(message);
        })
        .unwrap();
    }

    pub(super) fn finish_download_cancel(&self) {
        if let Some(Pending::Stopping(job)) = self.download_cancel.take() {
            let _ = self.io.block_on(job);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_choices_are_independent_and_legacy_parts_are_untouched() {
        for (keep_part, keep_original) in
            [(true, true), (true, false), (false, true), (false, false)]
        {
            let dir = tempfile::tempdir().unwrap();
            let target = dir.path().join("local.txt");
            let part = build_download_temp_path(&target, "task42");
            let legacy = dir.path().join("local.txt.downloading");
            let recycled = dir.path().join("trash");
            fs::write(&part, "part").unwrap();
            fs::write(&legacy, "legacy").unwrap();
            fs::write(&target, "original").unwrap();
            let files = Files::inspect(target.clone(), "task42");
            fs::write(&part, "more data").unwrap();
            files.finish(keep_part, keep_original, |path| {
                assert_eq!(path, target);
                fs::rename(path, &recycled).is_ok()
            });
            assert_eq!(part.exists(), keep_part);
            assert_eq!(target.exists(), keep_original);
            assert_eq!(recycled.exists(), !keep_original);
            assert_eq!(
                fs::read(if keep_original { target } else { recycled }).unwrap(),
                b"original"
            );
            assert_eq!(fs::read(legacy).unwrap(), b"legacy");
        }
    }

    #[test]
    fn new_or_modified_files_do_not_inherit_a_previous_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("docs.zip");
        let part = build_download_temp_path(&target, "id");
        let snapshot = || Files::inspect(target.clone(), "id");
        let never = |_: &Path| panic!("unexpected recycle request");
        let missing = snapshot();
        fs::write(&target, "before").unwrap();
        fs::write(&part, "partial").unwrap();
        missing.finish(false, false, never);
        assert!(part.exists() && target.exists());
        let replaced = snapshot();
        fs::rename(&target, dir.path().join("old")).unwrap();
        fs::write(&target, "newest").unwrap();
        assert!(replaced.finish(true, false, never).contains("已变化"));
        let changed = snapshot();
        fs::write(&target, "edited contents").unwrap();
        assert!(changed.finish(true, false, never).contains("已变化"));
        let replaced_part = snapshot();
        fs::rename(&part, dir.path().join("old.part")).unwrap();
        fs::write(&part, "outside").unwrap();
        assert!(replaced_part.finish(false, true, never).contains("已变化"));
        assert_eq!(fs::read(&part).unwrap(), b"outside");
        assert_eq!(fs::read(&target).unwrap(), b"edited contents");
        assert!(snapshot()
            .finish(true, false, |_| false)
            .contains("未移入回收站"));
    }
}
