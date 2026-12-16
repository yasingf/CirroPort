use super::*;
use slint::SharedString;
use std::time::Duration;

impl Controller {
    pub(super) fn bind_actions(self: &Rc<Self>, window: &Shell) {
        let ui = window.global::<Ui>();
        let c = self.clone();
        ui.on_navigate(move |idx| c.navigate(idx));
        let c = self.clone();
        ui.on_command(move |key| c.command(&key));
        let c = self.clone();
        ui.on_activate(move |idx| c.activate(idx as usize));
        let c = self.clone();
        ui.on_sort(move |idx| c.sort(idx));
        let c = self.clone();
        ui.on_view_changed(move || c.sync_preview());
        let c = self.clone();
        ui.on_preview_open(move |idx| c.enter_preview(idx as usize));
        let c = self.clone();
        ui.on_select(move |idx, ctrl, shift, _| c.mark(idx as usize, ctrl, shift));
        let c = self.clone();
        ui.on_search(move |_| {
            c.selected.borrow_mut().clear();
            c.anchor.set(None);
            c.reset_scroll();
            c.filter();
        });
        let c = self.clone();
        ui.on_job_action(move |idx| c.task_action(idx));
        let c = self.clone();
        ui.on_cancel_download(move |idx| c.ask_download_cancel(idx));
        let c = self.clone();
        ui.on_choose_account(move |idx| {
            if c.window.unwrap().global::<Ui>().get_modal() == 0
                && idx >= 0
                && (idx as usize) < c.accounts.borrow().len()
            {
                c.active.set(idx as usize);
                c.remember_accounts();
                c.reset_tasks();
                c.navigate(0);
            }
        });
        let weak = window.as_weak();
        ui.on_step(move |index, delta| {
            let Some(window) = weak.upgrade() else { return };
            let steps = window.global::<Ui>().get_steps();
            if let Some(n) = steps.row_data(index as usize) {
                steps.set_row_data(
                    index as usize,
                    preferences::clamp(index as usize, n + delta),
                );
            }
        });
        let weak = window.as_weak();
        ui.on_toggle(move |index| {
            let Some(window) = weak.upgrade() else { return };
            let flags = window.global::<Ui>().get_switches();
            if let Some(v) = flags.row_data(index as usize) {
                flags.set_row_data(index as usize, !v);
            }
        });
    }

    pub(super) fn notify(&self, message: &str) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        window.global::<Ui>().set_toast(message.into());
        let weak = self.window.clone();
        self.toast.start(
            slint::TimerMode::SingleShot,
            Duration::from_secs(3),
            move || {
                if let Some(w) = weak.upgrade() {
                    w.global::<Ui>().set_toast("".into());
                }
            },
        );
    }

    pub(super) fn navigate(self: &Rc<Self>, id: i32) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_locked()
            || ui.get_share_busy()
            || ui.get_file_busy()
            || matches!(ui.get_modal(), 4 | 8 | 9 | 10)
            || !(0..=10).contains(&id)
        {
            return;
        }
        let page = if id >= 8 {
            if ui.get_page() < 3 {
                ui.get_page()
            } else {
                0
            }
        } else {
            id
        };
        self.reader.stop(&w);
        ui.set_share_code("".into());
        ui.set_share_link("".into());
        ui.set_share_title("".into());
        ui.set_page(page);
        ui.set_overlay(0);
        ui.set_modal(0);
        ui.set_tag(if id >= 8 { id - 8 } else { -1 });
        ui.set_query("".into());
        self.history.borrow_mut().clear();
        self.initial_selection.set(false);
        self.tasks_refresh();
        if !ui.get_demo() {
            self.show_quota();
            if page == 0 || page == 7 {
                self.fetch_quota(false);
            }
        }
        if page >= 4 {
            self.select(None);
            return;
        }
        let demo = ui.get_demo();
        let mut account = String::from("登录");
        let mut quota = String::from("未登录");
        let mut capacity = 0.;
        let mut label = String::new();
        let mut drive: Option<Arc<dyn Drive>> = None;
        if demo {
            account = "Yasin_Main".into();
            let idx = page as usize;
            quota = ["1.84 / 5 TB", "2.1 / 6 TB", "420 GB / 2 TB", "1.84 / 5 TB"][idx].into();
            capacity = [0.368, 0.35, 0.205, 0.368][idx];
            label = [
                "Yasin_Main (SVIP) / 2026_Projects",
                "个人空间 / 影视与资料",
                "高速直链空间 / 开源归档",
                "本机 / 工作区",
            ][idx]
                .into();
            drive = Some(Arc::new(drives::Example(idx)));
            self.initial_selection.set(id == 0);
        } else {
            if let Some(a) = self.accounts.borrow().get(self.active.get()) {
                account = a.name.clone();
                if page == 0 {
                    drive = Some(a.drive.clone());
                    label = format!("{} / 全部文件", a.name);
                }
            }
            if page == 3 {
                let dir = self.local.borrow().clone();
                label = dir.to_string_lossy().into_owned();
                drive = Some(Arc::new(drives::Local(dir)));
            }
        }
        ui.set_username(account.as_str().into());
        ui.set_initial(
            account
                .chars()
                .next()
                .unwrap_or('C')
                .to_uppercase()
                .to_string()
                .into(),
        );
        if demo {
            ui.set_quota_loading(false);
            ui.set_quota_failed(false);
            ui.set_capacity(capacity);
            ui.set_quota(quota.into());
        }
        if label.is_empty() {
            label = ui.get_heading().to_string()
        }
        self.history.borrow_mut().push((label, None));
        self.location();
        self.select(drive);
    }

    fn sort(self: &Rc<Self>, index: i32) {
        use cirroport_core::{SortColumn, SortOrder};
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_locked() || !ui.get_file_page() || !ui.get_connected() {
            return;
        }
        let column = match index {
            0 => SortColumn::Name,
            1 => SortColumn::Size,
            2 => SortColumn::Modified,
            _ => return,
        };
        let current = if ui.get_sort_column() < 0 && !ui.get_demo() {
            0
        } else {
            ui.get_sort_column()
        };
        let descending = if current == index {
            !ui.get_descending()
        } else {
            index != 0
        };
        ui.set_sort_column(index);
        ui.set_descending(descending);
        let request = self
            .browser
            .borrow_mut()
            .reorder(SortOrder { column, descending });
        // IDs remain valid in the same directory. Range anchors and cursors do not.
        self.cancel();
        self.initial_selection.set(false);
        self.anchor.set(None);
        self.reset_scroll();
        self.rows.set_vec(Vec::new());
        if let Some(request) = request {
            self.start(request);
        }
    }

    pub(super) fn location(&self) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        let history = self.history.borrow();
        let parts: Vec<SharedString> = history
            .iter()
            .map(|(name, _)| name.as_str().into())
            .collect();
        ui.set_ancestors(Rc::new(VecModel::from(parts)).into());
        ui.set_has_parent(history.len() > 1);
        ui.set_folder(
            history
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>()
                .join(" / ")
                .into(),
        );
        ui.set_query("".into());
    }

    pub(super) fn filter(self: &Rc<Self>) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let ui = w.global::<Ui>();
        if ui.get_page() >= 4 {
            self.summary();
            self.tasks_refresh();
            return;
        }
        let query = ui.get_query().to_lowercase();
        let tag = ui.get_tag();
        let selected = self.selected.borrow();
        let rows = self
            .browser
            .borrow()
            .entries()
            .iter()
            .filter(|e| query.is_empty() || e.name.to_lowercase().contains(&query))
            .map(|e| drives::describe(e, ui.get_demo(), ui.get_page() == 3))
            .filter(|row| tag < 0 || row.tag == tag)
            .map(|mut r| {
                r.selected = selected.contains(r.id.as_str());
                r
            })
            .collect::<Vec<_>>();
        if !ui.get_connected() && ui.get_page() < 3 {
            ui.set_failure(
                if ui.get_page() == 0 {
                    "登录后查看网盘文件"
                } else {
                    "此网盘尚未接入，可在示例模式体验"
                }
                .into(),
            );
        }
        self.rows.set_vec(rows);
        self.summary();
    }
    fn summary(self: &Rc<Self>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        let mut total = 0u64;
        let mut count = 0;
        let mut first = None;
        for row in self.rows.iter().filter(|row| row.selected) {
            count += 1;
            total = total.saturating_add(row.bytes.parse::<u64>().unwrap_or_default());
            if first.is_none() {
                first = Some(row)
            }
        }
        ui.set_current(first.unwrap_or_default());
        ui.set_count(count);
        self.sync_thumbnail();
        self.sync_preview();
        let suffix = if total > 0 {
            format!(" · {}", drives::size(total))
        } else {
            String::new()
        };
        ui.set_summary(format!("已选 {count} 项{suffix}").into());
    }
    fn update_checks(self: &Rc<Self>) {
        let selected = self.selected.borrow();
        for i in 0..self.rows.row_count() {
            if let Some(mut row) = self.rows.row_data(i) {
                let value = selected.contains(row.id.as_str());
                if value != row.selected {
                    row.selected = value;
                    self.rows.set_row_data(i, row);
                }
            }
        }
        self.summary();
    }
    pub(super) fn mark(self: &Rc<Self>, index: usize, ctrl: bool, shift: bool) {
        let Some(row) = self.rows.row_data(index) else {
            return;
        };
        let mut selected = self.selected.borrow_mut();
        if !ctrl {
            selected.clear();
        }
        if shift {
            let a = self.anchor.get().unwrap_or(index);
            for i in a.min(index)..=a.max(index) {
                if let Some(r) = self.rows.row_data(i) {
                    selected.insert(r.id.to_string());
                }
            }
        } else {
            if !ctrl || !selected.remove(row.id.as_str()) {
                selected.insert(row.id.to_string());
            }
            self.anchor.set(Some(index));
        }
        drop(selected);
        self.update_checks();
    }
    fn activate(self: &Rc<Self>, index: usize) {
        let Some(row) = self.rows.row_data(index) else {
            return;
        };
        if row.is_folder {
            self.history
                .borrow_mut()
                .push((row.name.to_string(), Some(row.locator.to_string())));
            self.location();
            self.open(Some(row.locator.to_string()));
        } else {
            self.mark(index, false, false);
            let window = self.window.unwrap();
            let ui = window.global::<Ui>();
            ui.set_inspector(true);
            if ui.get_can_preview() {
                self.preview_file();
            }
        }
    }
    fn ancestor(self: &Rc<Self>, idx: usize) {
        self.history.borrow_mut().truncate(idx + 1);
        let loc = self.history.borrow().last().and_then(|v| v.1.clone());
        self.location();
        self.open(loc);
    }

    pub(super) fn command(self: &Rc<Self>, key: &str) {
        let window = self.window.unwrap();
        let ui = window.global::<Ui>();
        if ui.get_locked() && key != "unlock" {
            return;
        }
        if ui.get_share_busy() || (ui.get_file_busy() && matches!(ui.get_modal(), 4 | 10)) {
            return;
        }
        match ui.get_modal() {
            4 if !matches!(key, "escape" | "confirm-delete") => return,
            8 if !matches!(
                key,
                "escape" | "confirm-upload" | "pick-upload" | "pick-upload-folder"
            ) =>
            {
                return
            }
            9 if !matches!(key, "escape" | "get-update") => return,
            10 if !matches!(key, "escape" | "confirm-download-cancel") => return,
            _ => {}
        }
        if key == "escape" {
            if ui.get_overlay() != 0 {
                ui.set_overlay(0);
            } else if ui.get_modal() != 0 {
                self.deletion.take();
                self.download_cancel.take();
                self.upload.take();
                ui.set_file_busy(false);
                if ui.get_modal() == 9 {
                    self.cancel_update(&ui);
                }
                self.reader.stop(&window);
                ui.set_modal(0);
                ui.set_share_title("".into());
                ui.set_share_link("".into());
                ui.set_share_code("".into());
                ui.set_field("".into());
            } else if ui.get_login() {
                self.end_login();
            } else {
                self.command("clear");
            }
            return;
        }
        ui.set_overlay(0);
        match key {
            "clear" | "select-all" | "all" | "invert" => {
                let all = ui.get_count() as usize == self.rows.row_count();
                let mut sel = self.selected.borrow_mut();
                sel.clear();
                self.anchor.set(None);
                for row in self.rows.iter() {
                    if key == "select-all"
                        || (key == "all" && !all)
                        || (key == "invert" && !row.selected)
                    {
                        sel.insert(row.id.to_string());
                    }
                }
                drop(sel);
                self.update_checks();
            }
            "open-selected" => {
                let idx = self.rows.iter().position(|r| r.selected).unwrap_or(0);
                self.activate(idx);
            }
            "read-file" => self.preview_file(),
            "read-next" => self.turn_page(1),
            "read-prev" => self.turn_page(-1),
            "preview-more" => self.load_preview(),
            "more" if ui.get_file_page() => window.invoke_load_more(),
            "retry-list" if ui.get_more() => window.invoke_load_more(),
            "retry-list" => self.command("refresh"),
            "refresh-quota" => self.fetch_quota(true),
            "up" => {
                let idx = self.history.borrow().len().saturating_sub(2);
                self.ancestor(idx);
            }
            a if a.starts_with("ancestor:") => {
                if let Ok(idx) = a[9..].parse() {
                    self.ancestor(idx);
                }
            }
            "refresh" => {
                if ui.get_page() == 0 {
                    self.fetch_quota(true);
                }
                let loc = self.history.borrow().last().and_then(|v| v.1.clone());
                self.open(loc);
            }
            "demo" => {
                self.end_login();
                ui.set_demo(!ui.get_demo());
                if ui.get_demo() {
                    ui.set_accounts(Default::default());
                    preferences::reset(&window);
                } else {
                    preferences::load(&window);
                    if !self.open_profile() {
                        ui.set_demo(true);
                        preferences::reset(&window);
                        self.notify("无法打开本机资料，请关闭其他 CirroPort 窗口后重试");
                        return;
                    }
                    self.account_list();
                }
                platform::backdrop(&window);
                self.reset_tasks();
                self.navigate(0);
            }
            "reset" => {
                preferences::reset(&window);
                platform::backdrop(&window);
                self.notify("已恢复推荐配置，保存后生效");
            }
            "save" if ui.get_demo() => self.notify("示例设置仅在本次体验中生效"),
            "save" => {
                self.notify(if preferences::save(&window).is_ok() {
                    "设置已保存"
                } else {
                    "保存失败，请检查目录权限"
                });
            }
            "material" => platform::backdrop(&window),
            "backup" if ui.get_demo() => {
                let name = ui.get_current().name;
                ui.set_backup_source(if name.is_empty() {
                    "DesignAssets".into()
                } else {
                    name
                });
                self.navigate(6);
            }
            "download-dir" | "local-dir" if ui.get_demo() => {
                self.notify("退出示例后可选择本机目录")
            }
            "download-dir" | "local-dir" | "backup" => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_directory(drives::home())
                    .pick_folder()
                {
                    match key {
                        "download-dir" => ui.set_path(path.to_string_lossy().into_owned().into()),
                        "local-dir" => {
                            self.local.replace(path);
                            self.navigate(3);
                        }
                        _ => {
                            ui.set_backup_source(path.to_string_lossy().into_owned().into());
                            self.navigate(6);
                        }
                    }
                }
            }
            "reveal" if !ui.get_demo() => {
                let path = self
                    .history
                    .borrow()
                    .last()
                    .and_then(|v| v.1.clone())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| self.local.borrow().clone());
                if !platform::reveal(&path) {
                    self.notify("无法打开此目录");
                }
            }
            "pick-destination" if ui.get_modal() == 5 => {
                let path = PathBuf::from(ui.get_destination().as_str());
                let base = path
                    .ancestors()
                    .find(|p| p.is_dir())
                    .map(PathBuf::from)
                    .unwrap_or_else(drives::home);
                use slint::winit_030::WinitWindowAccessor;
                let dialog = rfd::FileDialog::new()
                    .set_title("选择下载目录")
                    .set_directory(base);
                let dialog = window
                    .window()
                    .with_winit_window(|w| dialog.clone().set_parent(w))
                    .unwrap_or(dialog);
                if let Some(folder) = dialog.pick_folder() {
                    if let Some(path) = folder.to_str() {
                        ui.set_destination(path.into());
                    } else {
                        self.notify("无法识别该目录，请重新选择");
                    }
                }
            }
            "share" | "random-code" | "create-link" => self.share(key),
            "delete" => self.ask_delete(),
            "confirm-delete" => self.confirm_delete(),
            "confirm-download-cancel" if ui.get_modal() == 10 => self.confirm_download_cancel(),
            "upload" if !ui.get_demo() => self.ask_upload(),
            "pick-upload" | "pick-upload-folder" if ui.get_modal() == 8 => {
                self.pick_upload(key == "pick-upload-folder")
            }
            "confirm-upload" if ui.get_modal() == 8 => self.confirm_upload(),
            "flyout" => ui.set_overlay(3),
            "login" | "cookie" | "qr" | "refresh-qr" | "auth-lock" | "unlock" | "lock"
            | "setup-lock" | "confirm-lock" | "logout" => self.auth_action(key),
            "about" => ui.set_overlay(5),
            "pause" | "clear-jobs" | "queue" | "scan" | "run-backup" | "new" | "new-download"
            | "upload" | "encrypt" | "download" | "copy" | "offline" | "confirm" | "new-share"
            | "start-share" => self.transfer_action(key),
            "toggle-backup" => ui.set_backup_enabled(!ui.get_backup_enabled()),
            "update" => self.check_update(true),
            "get-update" if ui.get_modal() == 9 => self.get_update(),
            _ => self.notify("此操作尚未接入"),
        }
    }
}
