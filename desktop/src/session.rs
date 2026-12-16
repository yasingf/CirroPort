use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use cirroport_baidu::{
    BaiduDrive, CookieLoginAuth, QRCodeAuth, QRCodeStatus, QuotaError, UserAuth,
};
use cirroport_engine::access::{PasswordManager, TOTPManager};
use std::time::{Duration, Instant};

pub(super) struct Account {
    pub uid: u64,
    remember: bool,
    pub name: String,
    space: Option<(u64, u64)>,
    quota_job: Option<AbortHandle>,
    quota_error: Option<QuotaError>,
    pub drive: Arc<BaiduDrive>,
    pub shares: Vec<share::CreatedShare>,
    pub submission: Option<AbortHandle>,
    pub upload_submission: Option<AbortHandle>,
}

impl Account {
    #[cfg(test)]
    pub(super) fn offline_fixture() -> Self {
        Self::new(UserAuth::new(1001, "sample".into(), "offline".into())).unwrap()
    }

    fn new(user: UserAuth) -> Option<Self> {
        let uid = user.uid;
        if uid == 0 {
            return None;
        }
        let name = user
            .nickname
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| user.username.clone());
        let space = user
            .used_space
            .zip(user.total_space)
            .filter(|&(_, total)| total > 0);
        let drive = Arc::new(
            BaiduDrive::from_session(user)
                .ok()?
                .with_download_store(vault::root().join("downloads/baidu")),
        );
        Some(Self {
            uid,
            remember: true,
            name,
            space,
            quota_job: None,
            submission: None,
            upload_submission: None,
            quota_error: None,
            drive,
            shares: Vec::new(),
        })
    }
}
impl Drop for Account {
    fn drop(&mut self) {
        if let Some(job) = self.upload_submission.take() {
            job.abort();
        }
        if let Some(job) = self.submission.take() {
            job.abort();
        }
        if let Some(job) = self.quota_job.take() {
            job.abort();
        }
    }
}

impl Controller {
    pub(super) fn open_profile(self: &Rc<Self>) -> bool {
        if self.profile.borrow().is_some() {
            return true;
        }
        let Ok(profile) = vault::Profile::open(vault::root()) else {
            return false;
        };
        let saved = profile.load();
        self.profile.replace(Some(profile));
        let Ok(saved) = saved else {
            self.notify("无法读取系统保存的登录信息，请重新登录");
            return true;
        };
        let accounts = saved
            .users
            .into_iter()
            .filter_map(Account::new)
            .collect::<Vec<_>>();
        let active = accounts
            .iter()
            .position(|a| Some(a.uid) == saved.active_uid)
            .unwrap_or(0);
        let count = accounts.len();
        self.accounts.replace(accounts);
        self.active.set(active);
        self.account_list();
        for index in 0..count {
            self.restore_transfers(index, true);
        }
        true
    }

    pub(super) fn remember_accounts(&self) {
        let profile = self.profile.borrow();
        let Some(profile) = profile.as_ref() else {
            return;
        };
        let accounts = self.accounts.borrow();
        let saved = cirroport_engine::auth::AccountsData {
            active_uid: accounts
                .get(self.active.get())
                .filter(|a| a.remember)
                .map(|a| a.uid),
            users: accounts
                .iter()
                .filter(|a| a.remember)
                .map(|a| a.drive.session().clone())
                .collect(),
        };
        if profile.save(&saved).is_err() {
            self.notify("无法更新系统保存的登录信息，请检查系统凭据存储");
        }
    }

    pub(super) fn show_quota(&self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let ui = w.global::<Ui>();
        if ui.get_demo() {
            return;
        }
        let accounts = self.accounts.borrow();
        let account = accounts.get(self.active.get());
        let space = account.and_then(|a| a.space);
        let error = account.and_then(|a| a.quota_error);
        let loading = account.is_some_and(|a| a.quota_job.is_some());
        ui.set_quota_loading(loading);
        ui.set_quota_failed(error.is_some());
        ui.set_capacity(space.map_or(0., |(used, total)| (used as f32 / total as f32).min(1.)));
        ui.set_quota(match space {
            Some((used, total)) => {
                format!("{} / {}", drives::size(used), drives::size(total)).into()
            }
            None if account.is_none() => "未登录".into(),
            None => error.map_or_else(|| "获取中…".into(), |e| e.to_string().into()),
        });
    }

    pub(super) fn fetch_quota(self: &Rc<Self>, force: bool) {
        if self.window.unwrap().global::<Ui>().get_demo() {
            return;
        }
        let mut accounts = self.accounts.borrow_mut();
        let Some(a) = accounts.get_mut(self.active.get()) else {
            return;
        };
        if a.quota_job.is_some() || (!force && (a.space.is_some() || a.quota_error.is_some())) {
            return;
        }
        let drive = a.drive.clone();
        let source = drive.clone();
        let task = self.io.spawn(async move {
            tokio::time::timeout(Duration::from_secs(22), source.quota())
                .await
                .unwrap_or(Err(QuotaError::Timeout))
        });
        a.quota_job = Some(task.abort_handle());
        a.quota_error = None;
        drop(accounts);
        self.show_quota();
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = task.await.unwrap_or(Err(QuotaError::Network));
            let Some(c) = weak.upgrade() else { return };
            let mut accounts = c.accounts.borrow_mut();
            let Some(a) = accounts.iter_mut().find(|a| Arc::ptr_eq(&a.drive, &drive)) else {
                return;
            };
            a.quota_job = None;
            a.quota_error = result.err();
            if let Ok(space) = result {
                a.space = Some(space);
            }
            let active = accounts
                .get(c.active.get())
                .is_some_and(|a| Arc::ptr_eq(&a.drive, &drive));
            drop(accounts);
            c.show_quota();
            if force && active {
                if let Err(error) = result {
                    c.notify(&format!("容量查询失败 · {error}"));
                }
            }
        })
        .unwrap();
    }
}
#[derive(Default)]
pub(super) struct Lock {
    hash: Option<String>,
    secret: Option<String>,
    enrollment: Option<String>,
    failures: u32,
    retry_after: Option<Instant>,
}
enum Progress {
    Code(String),
    Scanned,
    Expired,
    SignedIn(Account),
    Failed,
}
fn decode(value: &str) -> Option<slint::Image> {
    let bytes = STANDARD.decode(value.rsplit(',').next()?).ok()?;
    let pixels = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        pixels.as_raw(),
        pixels.width(),
        pixels.height(),
    );
    Some(slint::Image::from_rgba8(buf))
}
async fn authenticate(
    cookie: Option<String>,
    tx: &tokio::sync::mpsc::Sender<Progress>,
) -> Option<Progress> {
    if let Some(mut raw) = cookie {
        if !raw.contains("BDUSS=") {
            raw = format!("BDUSS={raw}");
        }
        let user = CookieLoginAuth::new()
            .ok()?
            .login_with_cookies(&raw)
            .await
            .ok()?;
        return Some(Progress::SignedIn(Account::new(user)?));
    }
    let auth = QRCodeAuth::new().ok()?;
    let qr = auth.generate_qrcode().await.ok()?;
    tx.send(Progress::Code(qr.image_base64)).await.ok()?;
    for _ in 0..90 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        match auth.poll_status(&qr.sign).await.ok()? {
            QRCodeStatus::Waiting => (),
            QRCodeStatus::Scanned => tx.send(Progress::Scanned).await.ok()?,
            QRCodeStatus::Success { user, .. } => {
                return Some(Progress::SignedIn(Account::new(user)?))
            }
            QRCodeStatus::Expired => return Some(Progress::Expired),
            QRCodeStatus::Failed { .. } => return None,
        }
    }
    Some(Progress::Expired)
}

impl Controller {
    fn stop_auth(&self) {
        if let Some(task) = self.auth_job.take() {
            task.abort();
        }
        self.auth_gen.set(self.auth_gen.get().wrapping_add(1));
        let window = self.window.unwrap();
        let ui = window.global::<Ui>();
        ui.set_qr(Default::default());
        ui.set_qr_state(0);
        ui.set_auth_note("".into());
        ui.set_verifying(false);
        ui.set_password("".into());
        ui.set_cookie("".into());
        ui.set_code("".into());
        ui.set_configure_lock(false);
        self.lock.borrow_mut().enrollment = None;
    }

    pub(super) fn end_login(&self) {
        self.stop_auth();
        self.window.unwrap().global::<Ui>().set_login(false);
    }

    pub(super) fn account_list(&self) {
        let accounts = self
            .accounts
            .borrow()
            .iter()
            .map(|a| a.name.as_str().into())
            .collect::<Vec<slint::SharedString>>();
        self.window
            .unwrap()
            .global::<Ui>()
            .set_accounts(Rc::new(VecModel::from(accounts)).into());
    }

    pub(super) fn auth_action(self: &Rc<Self>, key: &str) {
        let window = self.window.unwrap();
        let ui = window.global::<Ui>();
        match key {
            "logout" => {
                if ui.get_demo() {
                    self.command("demo");
                    return;
                }
                let mut accounts = self.accounts.borrow_mut();
                if !accounts.is_empty() {
                    self.stop_transfers(&accounts.remove(self.active.get()), true);
                }
                drop(accounts);
                self.active.set(0);
                self.remember_accounts();
                self.account_list();
                self.reset_tasks();
                self.navigate(0);
                return;
            }
            "unlock" | "confirm-lock" => {
                self.verify_lock();
                return;
            }
            "lock" if !ui.get_has_lock() => {
                self.auth_action("setup-lock");
                return;
            }
            "setup-lock" | "lock" | "auth-lock" => {
                self.stop_auth();
                ui.set_login(true);
                ui.set_auth(2);
                if key == "lock" {
                    ui.set_locked(true);
                }
                if !ui.get_has_lock() {
                    ui.set_configure_lock(true);
                    let secret = TOTPManager::generate_secret();
                    if let Some(image) =
                        TOTPManager::generate_qr_code(&secret, "CirroPort", "Desktop")
                            .ok()
                            .and_then(|s| decode(&s))
                    {
                        ui.set_qr(image);
                        self.lock.borrow_mut().enrollment = Some(secret);
                    }
                }
                return;
            }
            "cookie" if ui.get_auth() != 1 => {
                self.stop_auth();
                ui.set_auth(1);
                return;
            }
            _ => (),
        }
        let cookie = if key == "cookie" {
            let raw = ui.get_cookie().trim().to_string();
            if raw.is_empty() {
                ui.set_auth_note("请输入完整 Cookie 或 BDUSS".into());
                return;
            }
            Some(raw)
        } else {
            None
        };
        self.stop_auth();
        ui.set_login(true);
        ui.set_auth(if cookie.is_some() { 1 } else { 0 });
        if ui.get_demo() {
            ui.set_auth_note("示例模式不发送凭证，请先退出示例再登录".into());
            ui.set_qr_state(4);
            return;
        }
        ui.set_verifying(true);
        let generation = self.auth_gen.get();
        let (tx, mut rx) = tokio::sync::mpsc::channel(4);
        let task = self.io.spawn(async move {
            let result = tokio::time::timeout(Duration::from_secs(185), authenticate(cookie, &tx))
                .await
                .unwrap_or(Some(Progress::Expired))
                .unwrap_or(Progress::Failed);
            let _ = tx.send(result).await;
        });
        self.auth_job.replace(Some(task.abort_handle()));
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            while let Some(update) = rx.recv().await {
                let Some(c) = weak.upgrade() else { return };
                if c.auth_gen.get() != generation {
                    return;
                }
                let Some(w) = c.window.upgrade() else { return };
                let ui = w.global::<Ui>();
                match update {
                    Progress::Code(image) => {
                        if let Some(img) = decode(&image) {
                            ui.set_qr(img);
                            ui.set_qr_state(1);
                        } else {
                            ui.set_qr_state(3);
                        }
                    }
                    Progress::Scanned => ui.set_qr_state(2),
                    Progress::Expired => {
                        ui.set_verifying(false);
                        ui.set_qr_state(3);
                    }
                    Progress::Failed => {
                        ui.set_verifying(false);
                        ui.set_qr_state(3);
                        ui.set_auth_note("登录未完成，请检查网络或凭证后重试".into());
                    }
                    Progress::SignedIn(mut account) => {
                        account.remember = ui.get_remember();
                        let mut accounts = c.accounts.borrow_mut();
                        if let Some(index) = accounts.iter().position(|old| old.uid == account.uid)
                        {
                            c.stop_transfers(&accounts.remove(index), false);
                        }
                        c.active.set(accounts.len());
                        accounts.push(account);
                        drop(accounts);
                        c.remember_accounts();
                        c.restore_transfers(c.active.get(), false);
                        c.account_list();
                        c.end_login();
                        c.reset_tasks();
                        c.navigate(0);
                        c.fetch_quota(true);
                        return;
                    }
                }
            }
        })
        .unwrap();
    }

    fn verify_lock(self: &Rc<Self>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_verifying() {
            return;
        }
        let mut lock = self.lock.borrow_mut();
        if lock.retry_after.is_some_and(|i| i > Instant::now()) {
            ui.set_auth_note("尝试次数过多，请稍后再试".into());
            return;
        }
        let creating = lock.hash.is_none();
        let password = ui.get_password().to_string();
        ui.set_password("".into());
        let code = ui.get_code().to_string();
        ui.set_code("".into());
        if creating && PasswordManager::validate_strength(&password).is_err() {
            ui.set_auth_note("请使用至少 8 位的访问密码".into());
            return;
        }
        let secret = if creating && !code.is_empty() {
            lock.enrollment.clone()
        } else {
            lock.secret.clone()
        };
        if creating && !code.is_empty() && secret.is_none() {
            ui.set_auth_note("请重新生成动态口令二维码".into());
            return;
        }
        if secret
            .as_ref()
            .is_some_and(|secret| !TOTPManager::verify_code(secret, &code).unwrap_or(false))
        {
            lock.record_failure();
            ui.set_auth_note("验证失败，请重试".into());
            return;
        }
        let current = lock.hash.clone();
        drop(lock);
        ui.set_verifying(true);
        let generation = self.auth_gen.get();
        let work = self.io.spawn_blocking(move || match current {
            Some(h) if PasswordManager::verify_password(&password, &h).unwrap_or(false) => Some(h),
            Some(_) => None,
            None => PasswordManager::hash_password(&password).ok(),
        });
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = work.await;
            let Some(c) = weak.upgrade() else { return };
            if c.auth_gen.get() != generation {
                return;
            }
            let w = c.window.unwrap();
            let ui = w.global::<Ui>();
            ui.set_verifying(false);
            if let Ok(Some(hash)) = result {
                *c.lock.borrow_mut() = Lock {
                    hash: Some(hash),
                    secret: secret.clone(),
                    ..Default::default()
                };
                ui.set_has_lock(true);
                ui.set_locked(false);
                ui.set_require_totp(secret.is_some());
                c.end_login();
                c.notify(if creating {
                    "本次会话已启用访问密码"
                } else {
                    "已解锁"
                });
            } else {
                c.lock.borrow_mut().record_failure();
                ui.set_auth_note("验证失败，请重试".into());
            }
        })
        .unwrap();
    }
}
impl Lock {
    fn record_failure(&mut self) {
        self.failures += 1;
        if self.failures >= 5 {
            self.retry_after = Some(Instant::now() + Duration::from_secs(30));
            self.failures = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembered_account_rebuilds_without_an_entered_runtime() {
        let user = UserAuth::new(123, "test".into(), "example".into());
        let restored = Account::new(user).unwrap();
        assert_eq!(restored.uid, 123);
        assert_eq!(restored.drive.session().uid, 123);
        assert!(restored.remember);
        assert!(restored.drive.downloads().is_none());
    }
}
