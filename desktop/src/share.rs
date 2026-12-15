use super::*;
use rand::{rngs::OsRng, Rng};

fn passcode() -> String {
    const SET: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
    (0..4)
        .map(|_| SET[OsRng.gen_range(0..SET.len())] as char)
        .collect()
}

pub(super) struct CreatedShare {
    title: String,
    link: String,
    code: String,
    period: i32,
    created: chrono::DateTime<chrono::Local>,
}

impl CreatedShare {
    fn show(&self, ui: &Ui) {
        ui.set_share_title(self.title.as_str().into());
        ui.set_share_link(self.link.as_str().into());
        ui.set_share_code(self.code.as_str().into());
        ui.set_share_period(self.period);
        ui.set_modal(6);
    }
}

impl Controller {
    pub(super) fn share_rows(&self, query: &str) -> Vec<Job> {
        let accounts = self.accounts.borrow();
        let Some(account) = accounts.get(self.active.get()) else {
            return Vec::new();
        };
        account
            .shares
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, s)| s.title.to_lowercase().contains(query))
            .map(|(idx, s)| Job {
                row_id: idx as i32,
                name: s.title.as_str().into(),
                caption: s.created.format("%m-%d %H:%M").to_string().into(),
                detail: ["有效期 1 天", "有效期 7 天", "有效期 30 天", "永久有效"]
                    [s.period as usize]
                    .into(),
                action: "查看链接".into(),
                state: "share".into(),
                amount: 1.,
            })
            .collect()
    }

    pub(super) fn view_share(&self, index: usize) {
        let accounts = self.accounts.borrow();
        if let Some(share) = accounts
            .get(self.active.get())
            .and_then(|a| a.shares.get(index))
        {
            share.show(&self.window.unwrap().global::<Ui>());
        }
    }

    pub(super) fn share(self: &Rc<Self>, action: &str) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_demo() && ui.get_page() != 0 && ui.get_page() < 3 {
            self.notify("目前仅支持百度网盘分享");
            return;
        }
        if ui.get_share_busy() || ui.get_page() != 0 || ui.get_count() < 1 || !ui.get_connected() {
            return;
        }
        if action == "share" {
            let name = ui.get_current().name;
            ui.set_share_title(if ui.get_count() == 1 {
                name
            } else {
                format!("{} 等 {} 项", name, ui.get_count()).into()
            });
            ui.set_share_period(1);
            ui.set_share_code(passcode().into());
            ui.set_share_link("".into());
            ui.set_share_note("".into());
            ui.set_modal(6);
            return;
        }
        if ui.get_modal() != 6 || !ui.get_share_link().is_empty() {
            return;
        }
        ui.set_share_note("".into());
        if action == "random-code" {
            ui.set_share_code(passcode().into());
            return;
        }
        let Some(&days) = [1, 7, 30, 0].get(ui.get_share_period() as usize) else {
            return;
        };
        let period = ui.get_share_period();
        let title = ui.get_share_title().to_string();
        let code = ui.get_share_code().to_string();
        if code.len() != 4 || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
            ui.set_share_note("请输入 4 位英文字母或数字".into());
            return;
        }
        if ui.get_demo() {
            ui.set_share_note("示例模式不会创建真实链接".into());
            return;
        }
        let Some(drive) = self.active_drive() else {
            return;
        };
        let entries = self.selected_entries();
        if entries.len() != ui.get_count() as usize {
            ui.set_share_note("所选文件已变化，请重新选择".into());
            return;
        }
        let paths = entries
            .iter()
            .map(|e| self.cloud_path(&e.name))
            .collect::<Vec<_>>();
        let worker = drive.clone();
        ui.set_share_busy(true);
        let task = self
            .io
            .spawn(async move { worker.create_share(&paths, days, &code).await });
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = task
                .await
                .unwrap_or_else(|_| Err("结果未知，请在百度网盘查看我的分享".into()));
            let Some(c) = weak.upgrade() else { return };
            let Some(w) = c.window.upgrade() else { return };
            let ui = w.global::<Ui>();
            ui.set_share_busy(false);
            if ui.get_modal() != 6
                || ui.get_locked()
                || ui.get_demo()
                || !c.active_drive().is_some_and(|a| Arc::ptr_eq(&drive, &a))
            {
                return;
            }
            match result {
                Ok((link, pwd)) => {
                    let record = CreatedShare {
                        title,
                        link,
                        code: pwd,
                        period,
                        created: chrono::Local::now(),
                    };
                    record.show(&ui);
                    if let Some(account) = c.accounts.borrow_mut().get_mut(c.active.get()) {
                        account.shares.push(record);
                    }
                }
                Err(reason) => ui.set_share_note(reason.into()),
            }
        })
        .unwrap();
    }

    pub(super) fn cloud_path(&self, name: &str) -> String {
        let history = self.history.borrow();
        let root = history.last().and_then(|h| h.1.as_deref()).unwrap_or("/");
        format!("{}/{}", root.trim_end_matches('/'), name)
    }
}
