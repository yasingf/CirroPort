use super::*;
use cirroport_baidu::{BaiduDrive, DownloadOptions};
use cirroport_engine::downloader::{DownloadConflictStrategy, DownloadTask, TaskStatus};
use transfer::Task;

// The full engine task includes scheduling, errors and progress history.
struct Progress {
    id: String,
    created_at: i64,
    local_path: PathBuf,
    status: TaskStatus,
    total_size: u64,
    downloaded_size: u64,
    speed: u64,
}

impl Progress {
    fn read(t: &DownloadTask) -> Self {
        Self {
            id: t.id.clone(),
            created_at: t.created_at,
            local_path: t.local_path.clone(),
            status: t.status.clone(),
            total_size: t.total_size,
            downloaded_size: t.downloaded_size,
            speed: t.speed,
        }
    }
}

impl Task {
    fn from_download(t: Progress) -> Self {
        let (state, action, detail) = match t.status {
            TaskStatus::Pending => ("waiting", "暂停", "等待下载".into()),
            TaskStatus::Downloading => ("download", "暂停", format!("{}/s", drives::size(t.speed))),
            TaskStatus::Paused => ("paused", "继续", "已暂停".into()),
            TaskStatus::Failed => ("failed", "重试", "下载失败，请检查网络和保存目录".into()),
            TaskStatus::Completed => (
                "done",
                "已完成",
                t.local_path.to_string_lossy().into_owned(),
            ),
            TaskStatus::Decrypting => ("decrypt", "解密中", "正在还原文件".into()),
        };
        let amount = if state == "done" {
            1.
        } else {
            (t.downloaded_size as f32 / t.total_size.max(1) as f32).min(1.)
        };
        let name = t
            .local_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let caption = if state == "done" {
            drives::size(t.total_size)
        } else {
            format!(
                "{} / {}",
                drives::size(t.downloaded_size),
                drives::size(t.total_size)
            )
        };
        Self {
            queue: 0,
            id: t.id,
            speed: t.speed,
            bytes: t.total_size,
            job: Job {
                row_id: 0,
                name: name.as_ref().into(),
                caption: caption.into(),
                detail: detail.into(),
                state: state.into(),
                amount,
                action: action.into(),
            },
        }
    }
}

impl Controller {
    pub(super) fn active_drive(&self) -> Option<Arc<BaiduDrive>> {
        self.accounts
            .borrow()
            .get(self.active.get())
            .map(|a| a.drive.clone())
    }

    pub(super) fn selected_entries(&self) -> Vec<Entry> {
        let ids: HashSet<_> = self
            .rows
            .iter()
            .filter(|r| r.selected)
            .map(|r| r.id.to_string())
            .collect();
        self.browser
            .borrow()
            .entries()
            .iter()
            .filter(|e| ids.contains(&e.id))
            .cloned()
            .collect()
    }

    fn download_options(w: &Shell, destination: PathBuf) -> DownloadOptions {
        let ui = w.global::<Ui>();
        let step = |i| ui.get_steps().row_data(i).unwrap_or(1);
        DownloadOptions {
            destination,
            concurrent: step(0) as usize,
            threads: step(1) as usize,
            retries: step(3) as u32,
            conflict: match ui.get_download_conflict() {
                1 => DownloadConflictStrategy::Skip,
                2 => DownloadConflictStrategy::Overwrite,
                _ => DownloadConflictStrategy::AutoRename,
            },
        }
    }

    pub(super) fn restore_transfers(self: &Rc<Self>, index: usize, verify: bool) {
        let mut accounts = self.accounts.borrow_mut();
        let Some(account) = accounts.get_mut(index) else {
            return;
        };
        let drive = account.drive.clone();
        let w = self.window.unwrap();
        let up_opts = Self::upload_options(&w.global::<Ui>());
        let uploads = up_opts
            .config_dir
            .join(account.uid.to_string())
            .join("queue")
            .is_dir();
        if !verify && !drive.has_journal() && !uploads {
            return;
        }
        let options = Self::download_options(&w, PathBuf::new());
        let worker = drive.clone();
        let work = self.io.spawn(async move {
            let verified = if verify {
                tokio::time::timeout(
                    std::time::Duration::from_secs(12),
                    worker.session_matches_owner(),
                )
                .await
                .ok()
                .flatten()
            } else {
                Some(true)
            };
            let auto = verified == Some(true);
            let (downloads, uploads) = tokio::join!(
                async {
                    if worker.has_journal() {
                        worker.restore_downloads(options, auto).await
                    } else {
                        Some(Default::default())
                    }
                },
                worker.restore_uploads(up_opts, auto)
            );
            (verified, downloads, uploads)
        });
        account.submission = Some(work.abort_handle());
        account.upload_submission = Some(work.abort_handle());
        drop(accounts);
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = work.await;
            let Some(c) = weak.upgrade() else { return };
            let Some(window) = c.window.upgrade() else {
                return;
            };
            let mut accounts = c.accounts.borrow_mut();
            let Some(i) = accounts.iter().position(|a| Arc::ptr_eq(&a.drive, &drive)) else {
                return;
            };
            accounts[i].submission = None;
            accounts[i].upload_submission = None;
            drop(accounts);
            if i != c.active.get() || window.global::<Ui>().get_demo() {
                return;
            }
            c.poll_downloads();
            match result {
                Ok((Some(false), _, _)) => c.notify("登录已失效，请重新登录百度网盘"),
                Ok((None, _, _)) => c.notify("暂时无法验证账号，联网后可手动继续传输"),
                Ok((_, _, Err(e))) => c.notify(e),
                Ok((_, _, Ok(r))) if r.failed + r.skipped > 0 => {
                    c.notify("部分上传未恢复，请检查源文件或重新选择")
                }
                Ok((_, Some(r), _)) if r.failed + r.skipped > 0 => {
                    c.notify("部分下载未恢复，请检查目标目录及同名文件")
                }
                Ok((_, Some(d), Ok(u))) if d.started + u.started > 0 => c.notify(&format!(
                    "已继续 {} 个上传、{} 个下载任务",
                    u.started, d.started
                )),
                Ok((_, Some(_), Ok(_))) => (),
                _ => c.notify("无法读取传输记录，请检查本机目录权限"),
            }
        })
        .unwrap();
    }

    pub(super) fn begin_download(self: &Rc<Self>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_page() != 0 || !ui.get_connected() || ui.get_demo() || ui.get_modal() != 5 {
            return;
        }
        let destination = PathBuf::from(ui.get_destination().as_str());
        if !destination.is_absolute() || !destination.is_dir() {
            self.notify("请点击「更改」选择可用的下载目录");
            return;
        }
        let entries = self.selected_entries();
        if entries.is_empty() {
            self.notify("请重新选择文件或文件夹");
            return;
        }
        let parent = self
            .history
            .borrow()
            .last()
            .and_then(|v| v.1.clone())
            .unwrap_or_else(|| "/".into());
        let mut accounts = self.accounts.borrow_mut();
        let Some(a) = accounts.get_mut(self.active.get()) else {
            return;
        };
        if a.submission.is_some() {
            self.notify("正在准备上一批下载，请稍后再试");
            return;
        }
        let drive = a.drive.clone();
        let worker = drive.clone();
        let opts = Self::download_options(&w, destination);
        let work = self
            .io
            .spawn(async move { worker.enqueue(parent, entries, opts).await });
        a.submission = Some(work.abort_handle());
        drop(accounts);
        ui.set_modal(0);
        self.navigate(4);
        self.poll_downloads();
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = work.await.ok().flatten();
            let Some(c) = weak.upgrade() else { return };
            let Some(w) = c.window.upgrade() else { return };
            let mut accounts = c.accounts.borrow_mut();
            let Some(idx) = accounts.iter().position(|a| Arc::ptr_eq(&a.drive, &drive)) else {
                return;
            };
            accounts[idx].submission = None;
            drop(accounts);
            if w.global::<Ui>().get_demo() || idx != c.active.get() {
                return;
            }
            c.poll_downloads();
            match result {
                Some(r) if r.failed + r.skipped > 0 => c.notify(&format!(
                    "已添加 {} 项，跳过 {} 项，失败 {} 项",
                    r.started, r.skipped, r.failed
                )),
                Some(r) if r.started == 0 => c.notify("文件夹已创建，没有需要下载的文件"),
                Some(_) => (),
                None => c.notify("无法创建下载任务，请检查目录和账号"),
            }
        })
        .unwrap();
    }

    pub(super) fn stop_transfers(&self, account: &session::Account, logout: bool) {
        if let Some(job) = &account.upload_submission {
            job.abort();
        }
        if let Some(job) = &account.submission {
            job.abort();
        }
        // Finish the final WAL flush before dropping the runtime or reopening
        // this same account. Do not wait on an unresponsive network forever.
        self.io.block_on(async {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(6), async {
                tokio::join!(
                    account.drive.close_downloads(logout),
                    account.drive.close_uploads(logout)
                );
            })
            .await;
        });
    }

    pub(super) fn control_downloads(
        self: &Rc<Self>,
        id: Option<String>,
        resume: bool,
        clear: bool,
    ) {
        let Some(engine) = self.active_drive().and_then(|d| d.downloads()) else {
            return;
        };
        let work = self.io.spawn(async move {
            if clear {
                engine.clear_completed().await;
                return true;
            }
            let ids = if let Some(id) = id {
                vec![id]
            } else if resume {
                engine.get_resumable_task_ids().await
            } else {
                engine.get_pausable_task_ids().await
            };
            let results = if resume {
                engine.batch_resume(&ids).await
            } else {
                engine.batch_pause(&ids).await
            };
            results.into_iter().all(|(_, ok, _)| ok)
        });
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let ok = matches!(work.await, Ok(true));
            if let Some(c) = weak.upgrade() {
                if !ok {
                    c.notify("部分任务状态已变化，请重试");
                }
                c.poll_downloads();
            }
        })
        .unwrap();
    }

    // No periodic work while the queue is idle. Ignore stale reads after a
    // command, logout or account change, even when switching back immediately.
    pub(super) fn poll_downloads(self: &Rc<Self>) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let ui = w.global::<Ui>();
        if ui.get_demo() {
            return;
        }
        self.download_tick.stop();
        let version = self.snapshot_id.get().wrapping_add(1);
        self.snapshot_id.set(version);
        let accounts = self.accounts.borrow();
        let Some(a) = accounts.get(self.active.get()) else {
            return;
        };
        ui.set_preparing(a.submission.is_some());
        ui.set_upload_preparing(a.upload_submission.is_some());
        let preparing = a.submission.is_some() || a.upload_submission.is_some();
        let downloads = a.drive.downloads();
        let uploads = a.drive.uploads();
        if downloads.is_none() && uploads.is_none() {
            if preparing {
                self.schedule_poll();
            }
            return;
        }
        let work = self.io.spawn(async move {
            let mut tasks = if let Some(manager) = downloads {
                manager.session_rows(Progress::read).await
            } else {
                vec![]
            };
            tasks.sort_by(|a, b| {
                b.created_at
                    .cmp(&a.created_at)
                    .then_with(|| a.id.cmp(&b.id))
            });
            let mut up = Vec::new();
            if let Some(manager) = uploads {
                manager
                    .visit_tasks(|t| up.push(upload::Progress::read(t)))
                    .await;
            }
            upload::Progress::sort(&mut up);
            (tasks, up)
        });
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let Ok((tasks, up)) = work.await else { return };
            let Some(c) = weak.upgrade() else { return };
            if version != c.snapshot_id.get() || c.window.upgrade().is_none() {
                return;
            }
            let mut active = tasks.iter().any(|t| {
                matches!(
                    t.status,
                    TaskStatus::Pending | TaskStatus::Downloading | TaskStatus::Decrypting
                )
            });
            let mut rows = tasks
                .into_iter()
                .map(Task::from_download)
                .collect::<Vec<_>>();
            rows.extend(up.into_iter().map(upload::Progress::into_task));
            active |= rows
                .iter()
                .any(|t| t.queue == 1 && matches!(t.job.state.as_str(), "waiting" | "upload"));
            let completed = rows
                .iter()
                .filter(|t| t.queue == 1 && t.job.state == "done")
                .count();
            if completed
                > c.tasks
                    .borrow()
                    .iter()
                    .filter(|t| t.queue == 1 && t.job.state == "done")
                    .count()
            {
                c.fetch_quota(true);
            }
            c.tasks.replace(rows);
            c.tasks_refresh();
            if preparing || active {
                c.schedule_poll();
            }
        })
        .unwrap();
    }
    fn schedule_poll(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.download_tick.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(500),
            move || {
                if let Some(c) = weak.upgrade() {
                    c.poll_downloads();
                }
            },
        );
    }
}
