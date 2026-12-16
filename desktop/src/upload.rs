use super::*;
use cirroport_baidu::{BaiduDrive, UploadOptions, UploadPlan};
use cirroport_engine::uploader::{UploadConflictStrategy, UploadTask, UploadTaskStatus};
use transfer::Task;

pub(super) struct Pending {
    drive: Arc<BaiduDrive>,
    plan: Option<UploadPlan>,
    scan: Option<AbortHandle>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(scan) = self.scan.take() {
            scan.abort();
        }
    }
}

pub(super) struct Progress {
    created: i64,
    id: String,
    remote: String,
    status: UploadTaskStatus,
    speed: u64,
    sent: u64,
    bytes: u64,
}
impl Progress {
    pub(super) fn read(t: &UploadTask) -> Self {
        Self {
            created: t.created_at,
            id: t.id.clone(),
            remote: t.remote_path.clone(),
            status: t.status.clone(),
            speed: t.speed,
            sent: t.uploaded_size,
            bytes: t.total_size,
        }
    }
    pub(super) fn sort(rows: &mut [Self]) {
        rows.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.id.cmp(&b.id)));
    }
    pub(super) fn into_task(self) -> Task {
        use UploadTaskStatus::*;
        let (state, action, detail) = match self.status {
            Pending => ("waiting", "暂停", "等待上传".to_string()),
            CheckingRapid => ("upload", "暂停", "正在校验秒传".into()),
            Uploading | Encrypting => ("upload", "暂停", format!("{}/s", drives::size(self.speed))),
            Paused => ("paused", "继续", "已暂停".into()),
            Failed => (
                "failed",
                "重试",
                "上传失败，请检查文件、网络和网盘空间".into(),
            ),
            Completed => ("done", "已完成", self.remote.clone()),
            RapidUploadSuccess => ("done", "已完成", format!("秒传成功 · {}", self.remote)),
        };
        let done = state == "done";
        let caption = if done {
            drives::size(self.bytes)
        } else {
            format!("{} / {}", drives::size(self.sent), drives::size(self.bytes))
        };
        Task {
            queue: 1,
            id: self.id,
            speed: self.speed,
            bytes: self.bytes,
            job: Job {
                name: self.remote.rsplit('/').next().unwrap_or("").into(),
                detail: detail.into(),
                state: state.into(),
                action: action.into(),
                caption: caption.into(),
                amount: if done {
                    1.
                } else {
                    (self.sent as f32 / self.bytes.max(1) as f32).min(1.)
                },
                row_id: 0,
            },
        }
    }
}

impl Controller {
    pub(super) fn ask_upload(self: &Rc<Self>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_modal() != 0 || ui.get_login() {
            return;
        }
        if !matches!(ui.get_page(), 0 | 3 | 5) {
            self.notify("当前仅支持上传到百度网盘");
            return;
        }
        let Some(drive) = self.active_drive() else {
            self.notify("请先登录百度网盘");
            return;
        };
        if ui.get_upload_preparing()
            || self
                .accounts
                .borrow()
                .get(self.active.get())
                .is_some_and(|a| a.upload_submission.is_some())
        {
            self.notify("正在准备上一批上传");
            return;
        }
        ui.set_upload_target(if ui.get_page() == 0 {
            self.history
                .borrow()
                .last()
                .and_then(|p| p.1.clone())
                .unwrap_or_else(|| "/".into())
                .into()
        } else {
            "/".into()
        });
        ui.set_upload_conflict(0);
        ui.set_upload_summary("".into());
        self.upload.replace(Some(Pending {
            drive,
            plan: None,
            scan: None,
        }));
        ui.set_modal(8);
        if ui.get_page() == 3 && ui.get_count() > 0 {
            let entries = self.selected_entries();
            if entries.len() != ui.get_count() as usize {
                self.command("escape");
                self.notify("请重新选择文件");
                return;
            }
            self.scan_upload(entries.into_iter().map(|e| PathBuf::from(e.id)).collect());
        }
    }

    pub(super) fn pick_upload(self: &Rc<Self>, folder: bool) {
        use slint::winit_030::WinitWindowAccessor;
        let w = self.window.unwrap();
        if w.global::<Ui>().get_file_busy() {
            return;
        }
        let dialog = rfd::FileDialog::new().set_title(if folder {
            "选择上传文件夹"
        } else {
            "选择上传文件"
        });
        let dialog = w
            .window()
            .with_winit_window(|win| dialog.clone().set_parent(win))
            .unwrap_or(dialog);
        let paths = if folder {
            dialog.pick_folder().map(|p| vec![p])
        } else {
            dialog.pick_files()
        };
        if let Some(paths) = paths {
            self.scan_upload(paths);
        }
    }

    fn scan_upload(self: &Rc<Self>, paths: Vec<PathBuf>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        let mut draft = self.upload.borrow_mut();
        let Some(draft) = draft.as_mut() else { return };
        ui.set_file_busy(true);
        ui.set_upload_summary("".into());
        draft.plan = None;
        let first = paths
            .first()
            .and_then(|p| p.file_name())
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let work = self.io.spawn_blocking(move || UploadPlan::scan(paths));
        let id = work.id();
        draft.scan = Some(work.abort_handle());
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = work.await.unwrap_or(Err("扫描失败"));
            let Some(c) = weak.upgrade() else { return };
            let Some(w) = c.window.upgrade() else { return };
            let ui = w.global::<Ui>();
            let mut pending = c.upload.borrow_mut();
            let Some(draft) = pending
                .as_mut()
                .filter(|p| p.scan.as_ref().is_some_and(|s| s.id() == id))
            else {
                return;
            };
            draft.scan = None;
            ui.set_file_busy(false);
            match result {
                Ok(plan) => {
                    let skipped = if plan.skipped > 0 {
                        format!(" · 跳过 {} 项", plan.skipped)
                    } else {
                        String::new()
                    };
                    let files = if plan.directories() > 0 {
                        format!("{} 个文件夹、{} 个文件", plan.directories(), plan.len())
                    } else {
                        format!("{} 个文件", plan.len())
                    };
                    ui.set_upload_summary(
                        format!("{files} · {}{skipped} · {first}", drives::size(plan.bytes)).into(),
                    );
                    draft.plan = Some(plan);
                }
                Err(e) => c.notify(e),
            }
        })
        .unwrap();
    }

    pub(super) fn upload_options(ui: &Ui) -> UploadOptions {
        let step = |i| ui.get_steps().row_data(i).unwrap_or(1);
        UploadOptions {
            config_dir: vault::root().join("uploads/baidu"),
            threads: (step(1) as usize).clamp(1, 10),
            concurrent: step(0) as usize,
            retries: step(3) as u32,
            rapid: ui.get_switches().row_data(3).unwrap_or(true),
            conflict: match ui.get_upload_conflict() {
                1 => UploadConflictStrategy::SmartDedup,
                2 => UploadConflictStrategy::Overwrite,
                _ => UploadConflictStrategy::AutoRename,
            },
        }
    }

    pub(super) fn confirm_upload(self: &Rc<Self>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_demo() || ui.get_file_busy() || ui.get_upload_preparing() {
            return;
        }
        let parent = ui.get_upload_target().to_string();
        if !UploadPlan::valid_target(&parent) {
            self.notify("请输入已有的网盘目录，例如 /资料");
            return;
        }
        let Some(mut pending) = self.upload.take() else {
            return;
        };
        let Some(plan) = pending.plan.take() else {
            return;
        };
        let drive = pending.drive.clone();
        let index = self.active.get();
        if !self.active_drive().is_some_and(|a| Arc::ptr_eq(&a, &drive)) {
            self.command("escape");
            return;
        }
        let opts = Self::upload_options(&ui);
        let worker = drive.clone();
        let work = self
            .io
            .spawn(async move { worker.enqueue_uploads(parent, plan, opts).await });
        self.accounts.borrow_mut()[index].upload_submission = Some(work.abort_handle());
        ui.set_modal(0);
        ui.set_queue(0);
        self.navigate(5);
        self.poll_downloads();
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = work.await.unwrap_or(Err("创建上传任务失败"));
            let Some(c) = weak.upgrade() else { return };
            if let Some(account) = c
                .accounts
                .borrow_mut()
                .iter_mut()
                .find(|a| Arc::ptr_eq(&a.drive, &drive))
            {
                account.upload_submission = None;
            }
            let Some(w) = c.window.upgrade() else { return };
            if w.global::<Ui>().get_demo()
                || !c.active_drive().is_some_and(|a| Arc::ptr_eq(&a, &drive))
            {
                return;
            }
            c.notify(&match result {
                Ok((0, 0)) => "已处理目录，无待上传文件".to_owned(),
                Ok((n, 0)) => format!("已添加 {n} 个上传任务"),
                Ok((n, k)) => format!("已添加 {n} 项，另有 {k} 项失败"),
                Err(e) => e.to_owned(),
            });
            c.poll_downloads();
        })
        .unwrap();
    }

    pub(super) fn control_uploads(self: &Rc<Self>, id: Option<String>, resume: bool, clear: bool) {
        let Some(drive) = self.active_drive() else {
            return;
        };
        let Some(manager) = drive.uploads() else {
            return;
        };
        let current = drive.clone();
        let work = self.io.spawn(async move {
            if resume
                && !clear
                && !matches!(
                    tokio::time::timeout(
                        std::time::Duration::from_secs(12),
                        drive.session_matches_owner()
                    )
                    .await,
                    Ok(Some(true))
                )
            {
                return Err("无法确认账号，请联网后重新登录百度网盘");
            }
            if clear {
                manager.clear_completed().await;
                return Ok(());
            }
            let ids = if let Some(id) = id {
                vec![id]
            } else if resume {
                manager.get_resumable_task_ids().await
            } else {
                manager.get_pausable_task_ids().await
            };
            let result = if resume {
                manager.batch_resume(&ids).await
            } else {
                manager.batch_pause(&ids).await
            };
            if result.into_iter().all(|(_, ok, _)| ok) {
                Ok(())
            } else {
                Err("部分任务未恢复，请检查源文件或任务状态")
            }
        });
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = work.await.unwrap_or(Err("无法更新上传状态"));
            if let Some(c) = weak.upgrade() {
                if !c.active_drive().is_some_and(|d| Arc::ptr_eq(&d, &current)) {
                    return;
                }
                if let Err(e) = result {
                    c.notify(e);
                }
                c.poll_downloads();
            }
        })
        .unwrap();
    }
}
