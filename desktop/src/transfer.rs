use super::*;

pub(super) struct Task {
    pub(super) queue: i32,
    pub(super) job: Job,
    pub(super) id: String,
    pub(super) speed: u64,
    pub(super) bytes: u64,
}
impl Task {
    fn example(
        queue: i32,
        name: &str,
        caption: &str,
        detail: &str,
        state: &str,
        amount: f32,
    ) -> Self {
        let action = match state {
            "paused" => "继续",
            "done" => "已完成",
            "failed" => "重试",
            "share" => "取消分享",
            _ => "暂停",
        };
        Self {
            queue,
            id: String::new(),
            speed: 0,
            bytes: 0,
            job: Job {
                row_id: 0,
                name: name.into(),
                caption: caption.into(),
                detail: detail.into(),
                state: state.into(),
                amount,
                action: action.into(),
            },
        }
    }
    fn pause(&mut self, paused: bool) {
        self.job.state = if paused {
            "paused"
        } else if self.queue == 1 {
            "upload"
        } else {
            "download"
        }
        .into();
        self.job.action = if paused { "继续" } else { "暂停" }.into();
    }
}

impl Controller {
    pub(super) fn reset_tasks(self: &Rc<Self>) {
        self.download_tick.stop();
        self.snapshot_id.set(self.snapshot_id.get().wrapping_add(1));
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        let demo = ui.get_demo();
        self.tasks.replace(if demo {
            vec![
                Task::example(
                    0,
                    "4K_Master_Demo_2026.mkv",
                    "5.05 / 6.82 GB · 16 线程",
                    "28.4 MB/s · 剩余 01:02",
                    "download",
                    0.74,
                ),
                Task::example(
                    0,
                    "Dataset_Images_2026Q4.tar.zst",
                    "3.10 / 10.0 GB · 断点已保存",
                    "Work_Backup",
                    "paused",
                    0.31,
                ),
                Task::example(
                    0,
                    "CirroPort_Build_Artifacts.zip",
                    "1.45 GB",
                    "今天 10:26",
                    "done",
                    1.,
                ),
                Task::example(
                    0,
                    "Archive_2025_Raw.rar",
                    "连接超时",
                    "请检查网络",
                    "failed",
                    0.12,
                ),
                Task::example(
                    1,
                    "CirroPort_Design_System_v2.zip",
                    "AES-256-GCM · 842 MB / 1.20 GB",
                    "18.4 MB/s · 剩余 00:21",
                    "upload",
                    0.68,
                ),
                Task::example(
                    1,
                    "Raw_4K_Footage_Clip04.mov",
                    "1.15 / 4.80 GB · 断点已保存",
                    "目标 /Media_Raw",
                    "paused",
                    0.24,
                ),
                Task::example(
                    1,
                    "Blender_Celadon_Scenes.blend",
                    "秒传完成",
                    "0.3 秒",
                    "done",
                    1.,
                ),
                Task::example(
                    2,
                    "ubuntu-24.04.2-desktop-amd64.iso",
                    "云端拉取 · 5.80 GB",
                    "保存到 /离线下载",
                    "download",
                    0.88,
                ),
                Task::example(
                    2,
                    "Rust_Offline_Toolchain.tar.gz",
                    "已保存",
                    "/开发归档",
                    "done",
                    1.,
                ),
                Task::example(
                    3,
                    "CirroPort_UI_Kit_Public.zip",
                    "分享有效期剩余 6 天",
                    "已分享",
                    "share",
                    1.,
                ),
                Task::example(
                    3,
                    "Old_Design_Draft.zip",
                    "源文件已删除",
                    "已失效",
                    "share",
                    0.,
                ),
            ]
        } else {
            vec![]
        });
        ui.set_backup_enabled(demo);
        ui.set_backup_source(if demo { "DesignAssets" } else { "" }.into());
        ui.set_last_run(
            if demo {
                "今天 08:00 · 新增 3 项"
            } else {
                "尚无执行记录"
            }
            .into(),
        );
        self.tasks_refresh();
        ui.set_preparing(false);
        ui.set_upload_preparing(false);
        if !demo {
            self.poll_downloads();
        }
    }

    fn queue(&self) -> i32 {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_page() == 5 {
            ui.get_queue() + 1
        } else {
            0
        }
    }

    pub(super) fn tasks_refresh(&self) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        let tasks = self.tasks.borrow();
        let query = ui.get_query().to_lowercase();
        let queue = self.queue();
        let mut jobs = Vec::new();
        let mut active = false;
        let mut speed = false;
        let mut bps = 0u64;
        let (mut uploading, mut uploaded, mut up_bps) = (0, 0, 0u64);
        let mut completed = 0;
        let mut total = 0u64;
        let mut concurrent = 0;
        let mut note = String::new();
        let mut counts = [0, 0];
        let mut paused = false;
        for (i, t) in tasks.iter().enumerate() {
            let running = matches!(
                t.job.state.as_str(),
                "upload" | "download" | "waiting" | "decrypt"
            );
            if t.queue == 0 {
                if t.job.state == "done" {
                    completed += 1;
                    total = total.saturating_add(t.bytes);
                }
                if t.job.state == "download" {
                    concurrent += 1;
                    bps = bps.saturating_add(t.speed);
                    if note.is_empty() {
                        note = format!("{} · {:.0}%", t.job.name, t.job.amount * 100.);
                    }
                }
            }
            if t.queue == 0 && running {
                speed = true;
            }
            if t.queue == 0 && (running || t.job.state == "paused") {
                counts[0] += 1;
            }
            if t.queue == 1 {
                if t.job.state == "done" {
                    uploaded += 1;
                } else {
                    counts[1] += 1;
                }
                if t.job.state == "upload" {
                    uploading += 1;
                    up_bps = up_bps.saturating_add(t.speed);
                }
            }
            if t.queue == queue && matches!(ui.get_page(), 4 | 5) {
                active |= running;
                paused |= t.job.state == "paused";
                if t.job.name.to_lowercase().contains(&query) {
                    let mut job = t.job.clone();
                    job.row_id = i as i32;
                    jobs.push(job);
                }
            }
        }
        let count = |n: i32| {
            if n > 0 {
                slint::SharedString::from(n.to_string())
            } else {
                Default::default()
            }
        };
        if queue == 3 && !ui.get_demo() {
            jobs = self.share_rows(&query);
        }
        // Preserve the model and scroll position across ticks. Unchanged
        // completed rows need neither property updates nor layout work.
        if self.jobs.row_count() != jobs.len() {
            self.jobs.set_vec(jobs);
        } else {
            for (index, job) in jobs.into_iter().enumerate() {
                if self.jobs.row_data(index).as_ref() != Some(&job) {
                    self.jobs.set_row_data(index, job);
                }
            }
        }
        ui.set_download_count(count(counts[0]));
        ui.set_upload_speed(format!("{}/s", drives::size(up_bps)).into());
        ui.set_uploading(uploading);
        ui.set_uploaded(uploaded);
        ui.set_upload_count(count(counts[1]));
        ui.set_speed(if speed && ui.get_demo() {
            "42.6 MB/s".into()
        } else {
            format!("{}/s", drives::size(bps)).into()
        });
        ui.set_running_downloads(concurrent);
        ui.set_completed_count(completed);
        ui.set_completed_size(drives::size(total).into());
        ui.set_transfer_note(if !note.is_empty() {
            note.into()
        } else if counts[0] > 0 {
            format!("{} 项等待或暂停", counts[0]).into()
        } else {
            "暂无后台传输".into()
        });
        ui.set_paused(!active && paused);
        platform::update_speed(&w);
    }
    pub(super) fn task_action(self: &Rc<Self>, i: i32) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_locked() || ui.get_modal() != 0 {
            return;
        }
        if !ui.get_demo() && self.queue() == 3 {
            self.view_share(i as usize);
            return;
        }
        if !ui.get_demo() {
            let tasks = self.tasks.borrow();
            if let Some(t) = tasks.get(i as usize) {
                if self.queue() != t.queue {
                    return;
                }
                if t.queue == 1 {
                    self.control_uploads(
                        Some(t.id.clone()),
                        matches!(t.job.state.as_str(), "paused" | "failed"),
                        false,
                    );
                    return;
                }
                self.control_downloads(
                    Some(t.id.clone()),
                    matches!(t.job.state.as_str(), "paused" | "failed"),
                    false,
                );
            }
            return;
        }
        let mut tasks = self.tasks.borrow_mut();
        let Some(t) = tasks.get_mut(i as usize) else {
            return;
        };
        match t.job.state.as_str() {
            "done" => return,
            "share" => {
                tasks.remove(i as usize);
            }
            "paused" | "failed" => t.pause(false),
            _ => t.pause(true),
        }
        drop(tasks);
        self.tasks_refresh();
    }

    pub(super) fn transfer_action(self: &Rc<Self>, key: &str) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        let demo = ui.get_demo();
        match key {
            "queue" => self.tasks_refresh(),
            "pause" | "clear-jobs" if !demo && self.queue() == 1 => {
                self.control_uploads(None, ui.get_paused(), key == "clear-jobs")
            }
            "pause" | "clear-jobs" if !demo && self.queue() == 0 => {
                self.control_downloads(None, ui.get_paused(), key == "clear-jobs")
            }
            "pause" => {
                for t in self
                    .tasks
                    .borrow_mut()
                    .iter_mut()
                    .filter(|t| t.queue == self.queue())
                {
                    if matches!(t.job.state.as_str(), "paused" | "upload" | "download") {
                        t.pause(!ui.get_paused());
                    }
                }
                self.tasks_refresh();
            }
            "clear-jobs" => {
                self.tasks
                    .borrow_mut()
                    .retain(|t| t.queue != self.queue() || t.job.state != "done");
                self.tasks_refresh();
            }
            "scan" | "run-backup" if demo => {
                ui.set_last_run("刚刚 · 扫描完成，无新增文件".into());
                self.notify("示例扫描完成");
            }
            "start-share" => {
                self.navigate(0);
                self.notify("在百度网盘选择文件或文件夹后，点击「分享」");
            }
            "new-download" => {
                self.navigate(0);
                self.notify("请在网盘中选择要下载的文件或文件夹");
            }
            "download" => {
                if !ui.get_file_page() || ui.get_page() == 3 || ui.get_count() == 0 {
                    self.notify("请先选择网盘文件或文件夹");
                    return;
                }
                ui.set_destination(ui.get_path());
                ui.set_download_conflict(ui.get_conflict());
                ui.set_modal(5);
            }
            "new" | "offline" | "new-share" => {
                let (modal, title) = match key {
                    "new" => (1, "新建文件夹"),
                    "offline" => (2, "新建离线任务"),
                    "new-share" => (3, "转存分享"),
                    _ => unreachable!(),
                };
                if !demo && (modal != 1 || !ui.get_connected()) {
                    self.notify("该操作尚未接入，未更改任何文件");
                    return;
                }
                ui.set_field("".into());
                ui.set_modal_title(title.into());
                ui.set_modal(modal);
            }
            "confirm" if ui.get_modal() == 5 && !demo => self.begin_download(),
            "confirm" if ui.get_modal() == 5 => {
                ui.set_modal(0);
                self.transfer_action("demo-download");
            }
            "confirm" => {
                let mode = ui.get_modal();
                let value = ui.get_field().trim().to_owned();
                if value.is_empty() {
                    self.notify("请填写内容");
                    return;
                }
                if mode == 1
                    && (value.contains(['/', '\\', '\0']) || matches!(value.as_str(), "." | ".."))
                {
                    self.notify("请输入有效的文件夹名");
                    return;
                }
                ui.set_modal(0);
                ui.set_field("".into());
                if mode == 1 && !demo {
                    self.create_folder(value);
                    return;
                }
                if !demo {
                    return;
                }
                match mode {
                    1 => {
                        self.rows.push(FileRow {
                            id: format!("example:{}", self.rows.row_count()).into(),
                            name: value.clone().into(),
                            locator: value.into(),
                            kind: "folder".into(),
                            is_folder: true,
                            description: "文件夹".into(),
                            size: "—".into(),
                            tag: -1,
                            ..Default::default()
                        });
                    }
                    2 | 3 => {
                        let q = mode;
                        self.tasks.borrow_mut().push(Task::example(
                            q,
                            &value,
                            "示例任务",
                            "等待处理",
                            if q == 3 { "share" } else { "paused" },
                            0.,
                        ));
                        ui.set_queue((q - 1).max(0));
                        self.navigate(if q == 0 { 4 } else { 5 });
                    }
                    _ => (),
                }
            }
            "demo-download" | "upload" | "encrypt" if demo => {
                let q = match key {
                    "demo-download" => 0,
                    _ => 1,
                };
                let mut added = false;
                for entry in self
                    .rows
                    .iter()
                    .filter(|e| e.selected || ui.get_count() == 0 && e.id == ui.get_current().id)
                {
                    self.tasks.borrow_mut().push(Task::example(
                        q,
                        &entry.name,
                        "示例任务",
                        &entry.size,
                        "paused",
                        0.,
                    ));
                    added = true;
                }
                if !added {
                    self.notify("请先选择文件");
                    return;
                }
                ui.set_queue((q - 1).max(0));
                self.navigate(if q == 0 { 4 } else { 5 });
            }
            _ => self.notify(if demo {
                "示例模式不会修改真实文件"
            } else {
                "此操作尚未接入真实任务引擎"
            }),
        }
    }

    fn create_folder(self: &Rc<Self>, name: String) {
        let w = self.window.unwrap();
        let page = w.global::<Ui>().get_page();
        let folder = self.history.borrow().last().and_then(|v| v.1.clone());
        let index = self.active.get();
        let work = if page == 3 {
            let path = folder
                .clone()
                .map(PathBuf::from)
                .unwrap_or_else(|| self.local.borrow().clone())
                .join(&name);
            self.io
                .spawn_blocking(move || std::fs::create_dir(path).is_ok())
        } else if page == 0 {
            let Some(drive) = self.accounts.borrow().get(index).map(|a| a.drive.clone()) else {
                return;
            };
            let parent = folder.clone().unwrap_or_else(|| "/".into());
            self.io
                .spawn(async move { drive.create_folder(&parent, &name).await.is_ok() })
        } else {
            return;
        };
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let ok = matches!(work.await, Ok(true));
            let Some(c) = weak.upgrade() else { return };
            let Some(w) = c.window.upgrade() else { return };
            if page == w.global::<Ui>().get_page()
                && c.active.get() == index
                && folder == c.history.borrow().last().and_then(|v| v.1.clone())
                && ok
            {
                c.command("refresh");
            }
            c.notify(if ok {
                "已新建文件夹"
            } else {
                "新建失败，文件夹可能已经存在"
            });
        })
        .unwrap();
    }
}
