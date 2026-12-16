//! Only fetch from the CirroPort release channel. Never trust a URL or a command
//! from release metadata. The detached Ed25519 signature covers the asset name.
mod signature;

use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{redirect, Client, Response};
use ring::signature::{UnparsedPublicKey, ED25519};
use semver::Version;
use serde::Deserialize;
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use tokio::io::AsyncWriteExt;

const ENDPOINT: &str = "https://api.github.com/repos/yasingf/CirroPort/releases/latest";
const PAGE: &str = "https://github.com/yasingf/CirroPort/releases";
const LIMIT: u64 = 128 * 1024 * 1024;
const CONNECTION: &str = "无法连接 GitHub，请检查网络后重试";
const INCOMPLETE: &str = "更新包或签名尚未发布，请稍后重试";
const INVALID: &str = "更新签名校验失败，已阻止安装";
const STORAGE: &str = "无法保存更新，请检查磁盘空间和目录权限";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PUBLIC: &str = include_str!("../assets/update.pub");

#[derive(Default)]
pub(super) struct Updater {
    found: RefCell<Option<Release>>,
    pending: RefCell<Option<AbortHandle>>,
    ready: RefCell<Option<Package>>,
    progress: slint::Timer,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    state: String,
}

#[derive(Clone, Debug)]
struct Download {
    name: String,
    size: u64,
    tag: String,
}

fn suffix() -> Option<&'static str> {
    match (
        std::env::consts::OS,
        std::env::consts::ARCH,
        vault::PORTABLE,
    ) {
        ("windows", "x86_64", true) => Some("windows-x64-portable.zip"),
        ("windows", "x86_64", false) => Some("windows-x64-setup.msi"),
        ("macos", "aarch64", _) => Some("macos-arm64.zip"),
        ("macos", "x86_64", _) => Some("macos-x86_64.zip"),
        _ => None,
    }
}

impl Release {
    fn newer(&self, current: &str) -> Result<bool, &'static str> {
        if self.draft || self.prerelease {
            return Ok(false);
        }
        let version = self
            .tag_name
            .strip_prefix('v')
            .and_then(|s| Version::parse(s).ok())
            .ok_or("无法识别发布版本")?;
        let current = Version::parse(current).map_err(|_| "无法识别当前版本")?;
        Ok(version.pre.is_empty()
            && version.build.is_empty()
            && version.cmp_precedence(&current).is_gt())
    }
    fn package(&self, suffix: &str) -> Option<Download> {
        let name = format!("CirroPort-{}-{suffix}", self.tag_name.strip_prefix('v')?);
        let find = |n: &str| {
            self.assets
                .iter()
                .find(|a| a.name == n && a.state == "uploaded")
        };
        let size = find(&name)?.size;
        if !(1..=LIMIT).contains(&size) || find(&format!("{name}.sig"))?.size != 64 {
            return None;
        }
        Some(Download {
            name,
            size,
            tag: self.tag_name.clone(),
        })
    }
}

fn client() -> Result<Client, &'static str> {
    Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(8))
        .user_agent(concat!("CirroPort/", env!("CARGO_PKG_VERSION")))
        .redirect(redirect::Policy::custom(|attempt| {
            let u = attempt.url();
            if attempt.previous().len() < 5
                && u.scheme() == "https"
                && u.port_or_known_default() == Some(443)
                && matches!(
                    u.host_str(),
                    Some(
                        "github.com"
                            | "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                            | "github-releases.githubusercontent.com"
                    )
                )
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|_| CONNECTION)
}

async fn limited(mut response: Response, limit: usize) -> Result<Vec<u8>, &'static str> {
    if response.status() != 200 {
        return Err(CONNECTION);
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| CONNECTION)? {
        if data.len() + chunk.len() > limit {
            return Err("更新信息超过大小限制");
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

async fn latest() -> Result<Option<Release>, &'static str> {
    let response = client()?
        .get(ENDPOINT)
        .timeout(Duration::from_secs(14))
        .send()
        .await
        .map_err(|_| CONNECTION)?;
    let release: Release = serde_json::from_slice(&limited(response, 512 * 1024).await?)
        .map_err(|_| "无法读取 GitHub 发布信息")?;
    Ok(release.newer(CURRENT)?.then_some(release))
}

struct Package {
    directory: tempfile::TempDir,
    name: String,
    sig: Vec<u8>,
}
fn verify(name: &str, path: &Path, key: &[u8], sig: &[u8]) -> Result<(), &'static str> {
    let f = fs::File::open(path).map_err(|_| STORAGE)?;
    if f.metadata().map_err(|_| STORAGE)?.len() > LIMIT {
        return Err(INVALID);
    }
    let msg = signature::message(name, f).map_err(|_| STORAGE)?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&msg, sig)
        .map_err(|_| INVALID)
}
impl Package {
    fn verified_path(&self) -> Result<PathBuf, &'static str> {
        let key = STANDARD.decode(PUBLIC.trim()).map_err(|_| INVALID)?;
        let path = self.directory.path().join(&self.name);
        verify(&self.name, &path, &key, &self.sig)?;
        Ok(path)
    }
}

async fn fetch(info: Download, progress: Arc<AtomicU64>) -> Result<Package, &'static str> {
    let client = client()?;
    let url = format!("{PAGE}/download/{}/{}", info.tag, info.name);
    let sig = limited(
        client
            .get(format!("{url}.sig"))
            .timeout(Duration::from_secs(16))
            .send()
            .await
            .map_err(|_| CONNECTION)?,
        64,
    )
    .await?;
    if sig.len() != 64 {
        return Err(INVALID);
    }
    let response = client
        .get(url)
        .timeout(Duration::from_secs(600))
        .send()
        .await
        .map_err(|_| CONNECTION)?;
    if response.status() != 200 {
        return Err(CONNECTION);
    }
    let updates = vault::root().join("updates");
    save_response(response, updates, info, sig, progress).await
}
async fn save_response(
    mut response: Response,
    updates: PathBuf,
    info: Download,
    sig: Vec<u8>,
    progress: Arc<AtomicU64>,
) -> Result<Package, &'static str> {
    tokio::fs::create_dir_all(&updates)
        .await
        .map_err(|_| STORAGE)?;
    let directory = tempfile::Builder::new()
        .prefix("download-")
        .tempdir_in(updates)
        .map_err(|_| STORAGE)?;
    let part = directory.path().join("package.part");
    let mut file = tokio::fs::File::create_new(&part)
        .await
        .map_err(|_| STORAGE)?;
    let mut n = 0;
    while let Some(chunk) = response.chunk().await.map_err(|_| CONNECTION)? {
        n += chunk.len() as u64;
        if n > info.size {
            return Err(INVALID);
        }
        file.write_all(&chunk).await.map_err(|_| STORAGE)?;
        progress.store(n, Ordering::Relaxed);
    }
    if n != info.size {
        return Err("更新包下载不完整，请重新下载");
    }
    file.sync_all().await.map_err(|_| STORAGE)?;
    drop(file);
    tokio::task::spawn_blocking(move || {
        let key = STANDARD.decode(PUBLIC.trim()).map_err(|_| INVALID)?;
        verify(&info.name, &part, &key, &sig)?;
        fs::rename(&part, directory.path().join(&info.name)).map_err(|_| STORAGE)?;
        Ok(Package {
            directory,
            name: info.name,
            sig,
        })
    })
    .await
    .map_err(|_| INVALID)?
}

impl Controller {
    pub(super) fn check_update(self: &Rc<Self>, manual: bool) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_checking() || ui.get_updating() {
            return;
        }
        if ui.get_demo() {
            if manual {
                self.notify("示例模式下不联网，请退出示例后检查更新");
            }
            return;
        }
        if manual && self.updater.found.borrow().is_some() {
            self.show_update();
            return;
        }
        ui.set_checking(true);
        let task = self.io.spawn(latest());
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = task.await.unwrap_or(Err(CONNECTION));
            let Some(c) = weak.upgrade() else {
                return;
            };
            let Some(w) = c.window.upgrade() else { return };
            let ui = w.global::<Ui>();
            ui.set_checking(false);
            if ui.get_demo() {
                return;
            }
            match result {
                Ok(Some(release)) => {
                    ui.set_update_version(release.tag_name.as_str().into());
                    c.updater.found.replace(Some(release));
                    if ui.get_modal() == 0
                        && ui.get_overlay() == 0
                        && !ui.get_locked()
                        && !ui.get_login()
                    {
                        c.show_update();
                    } else if !ui.get_locked() {
                        c.notify("发现新版本，可在「网络与关于」中查看");
                    }
                }
                Ok(None) if manual => c.notify("已是最新版本"),
                Err(e) if manual => c.notify(e),
                _ => (),
            }
        })
        .unwrap();
    }

    fn show_update(&self) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        let found = self.updater.found.borrow();
        let Some(rel) = found.as_ref() else { return };
        if self.updater.ready.borrow().is_some() {
            Self::install_prompt(&ui);
            ui.set_modal(9);
            return;
        }
        let (label, note) = match suffix() {
            None => (
                "查看发布页",
                "本平台暂未提供安装包，可在 GitHub 查看源码和构建说明。".into(),
            ),
            Some(s) => match rel.package(s) {
                None => ("重新检查", INCOMPLETE.to_owned()),
                Some(info) => (
                    "下载更新",
                    format!(
                        "{} · {}。下载后将验证发布签名，确认后再安装。",
                        if s.ends_with(".msi") {
                            "Windows 安装版"
                        } else if vault::PORTABLE {
                            "Windows 便携版"
                        } else {
                            "macOS 应用包"
                        },
                        drives::size(info.size)
                    ),
                ),
            },
        };
        ui.set_update_note(note.into());
        ui.set_update_label(label.into());
        ui.set_modal(9);
    }

    pub(super) fn cancel_update(&self, ui: &Ui) {
        if let Some(job) = self.updater.pending.take() {
            job.abort();
        }
        self.updater.progress.stop();
        self.updater.ready.take();
        ui.set_updating(false);
    }

    fn install_prompt(ui: &Ui) {
        let (label, note) = if cfg!(windows) && !vault::PORTABLE {
            (
                "退出并安装",
                "签名已验证。将退出应用并启动安装向导，已暂停的任务会保留。",
            )
        } else if vault::PORTABLE {
            (
                "保存并显示",
                "签名已验证。退出后解压并替换程序，保留原 Data 目录。",
            )
        } else {
            (
                "保存并显示",
                "签名已验证。解压后退出应用，在「应用程序」中替换 CirroPort。",
            )
        };
        ui.set_update_note(note.into());
        ui.set_update_label(label.into());
    }

    fn transfers_in_progress(&self) -> bool {
        self.accounts.borrow().iter().any(|a| {
            a.submission.is_some()
                || a.upload_submission.is_some()
                || a.drive.uploads().is_some_and(|m| m.active_task_count() > 0)
                || a.drive
                    .downloads()
                    .is_some_and(|m| m.active_task_count() > 0)
        }) || self.tasks.borrow().iter().any(|t| {
            matches!(
                t.job.state.as_str(),
                "download" | "waiting" | "decrypt" | "upload"
            )
        })
    }

    pub(super) fn get_update(self: &Rc<Self>) {
        let w = self.window.unwrap();
        let ui = w.global::<Ui>();
        if ui.get_updating() || ui.get_demo() {
            return;
        }
        if let Some(pkg) = self.updater.ready.take() {
            if pkg.name.ends_with(".msi") && self.transfers_in_progress() {
                self.updater.ready.replace(Some(pkg));
                ui.set_modal(0);
                self.notify("传输仍在进行。完成后可从「网络与关于」继续安装");
                return;
            }
            match self.install_update(pkg) {
                Ok(()) => ui.set_modal(0),
                Err(e) => {
                    ui.set_update_note(e.into());
                    ui.set_update_label("重新下载".into());
                }
            }
            return;
        }
        let Some(suffix) = suffix() else {
            if !platform::reveal(Path::new(PAGE)) {
                self.notify("请在 GitHub 查看发布页");
            }
            return;
        };
        let info = self
            .updater
            .found
            .borrow()
            .as_ref()
            .and_then(|r| r.package(suffix));
        let Some(info) = info else {
            self.updater.found.take();
            ui.set_update_version("".into());
            ui.set_modal(0);
            self.check_update(true);
            return;
        };
        let size = info.size;
        let progress = Arc::new(AtomicU64::new(0));
        let work = self.io.spawn(fetch(info, progress.clone()));
        let id = work.id();
        self.updater.pending.replace(Some(work.abort_handle()));
        ui.set_updating(true);
        ui.set_update_progress(0.);
        ui.set_update_label("下载中…".into());
        ui.set_update_note("正在连接 GitHub…".into());
        let weak = w.as_weak();
        self.updater.progress.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(200),
            move || {
                if let Some(w) = weak.upgrade() {
                    let ui = w.global::<Ui>();
                    let n = progress.load(Ordering::Relaxed);
                    ui.set_update_progress(n as f32 / size as f32);
                    ui.set_update_note(
                        format!("正在下载  {} / {}", drives::size(n), drives::size(size)).into(),
                    );
                }
            },
        );
        let weak = Rc::downgrade(self);
        slint::spawn_local(async move {
            let result = work.await.unwrap_or(Err(CONNECTION));
            let Some(c) = weak.upgrade() else { return };
            let Some(w) = c.window.upgrade() else { return };
            if c.updater.pending.borrow().as_ref().map(|a| a.id()) != Some(id) {
                return;
            }
            c.updater.pending.take();
            c.updater.progress.stop();
            let ui = w.global::<Ui>();
            ui.set_updating(false);
            if ui.get_modal() != 9 {
                return;
            }
            match result {
                Ok(pkg) => {
                    c.updater.ready.replace(Some(pkg));
                    Self::install_prompt(&ui);
                }
                Err(e) => {
                    ui.set_update_note(e.into());
                    ui.set_update_label("重新下载".into());
                }
            }
        })
        .unwrap();
    }

    fn install_update(&self, pkg: Package) -> Result<(), &'static str> {
        let path = pkg.verified_path()?;
        if pkg.name.ends_with(".msi") {
            let installer = PathBuf::from(std::env::var_os("SystemRoot").ok_or(STORAGE)?)
                .join("System32/msiexec.exe");
            std::process::Command::new(installer)
                .arg("/i")
                .arg(&path)
                .spawn()
                .map_err(|_| "无法启动安装向导")?;
            let _ = pkg.directory.keep();
            let _ = slint::quit_event_loop();
        } else {
            if !platform::reveal(pkg.directory.path()) {
                return Err("无法打开保存目录");
            }
            let _ = pkg.directory.keep();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(tag: &str) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: Vec::new(),
        }
    }
    #[test]
    fn only_stable_newer_versions_with_both_assets() {
        let mut r = sample("v0.2.11");
        assert!(r.newer("0.2.9").unwrap());
        assert!(!r.newer("0.2.11").unwrap());
        assert!(!r.newer("0.2.12").unwrap());
        for tag in [
            "v0.4.0-beta.1",
            "v0.4.0+local",
            "v8.2.0/../test",
            "main",
            "v0.07.1",
        ] {
            assert!(!sample(tag).newer("0.2.10").unwrap_or(false));
        }
        r.prerelease = true;
        assert!(!r.newer("0.2.9").unwrap());
        r.prerelease = false;
        let suffix = "windows-x64-setup.msi";
        let name = format!("CirroPort-0.2.11-{suffix}");
        r.assets.push(Asset {
            name: name.clone(),
            size: 100,
            state: "uploaded".into(),
        });
        assert!(r.package(suffix).is_none());
        r.assets.push(Asset {
            name: format!("{name}.sig"),
            size: 64,
            state: "uploaded".into(),
        });
        assert_eq!(r.package(suffix).unwrap().name, name);
        assert!(r.package("windows-x64-portable.zip").is_none());
        r.assets[0].size = LIMIT + 1;
        assert!(r.package(suffix).is_none());
    }

    #[test]
    fn signature_binds_bytes_platform_and_version() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let key = Ed25519KeyPair::from_seed_unchecked(&[11; 32]).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let name = "CirroPort-0.2.12-macos-arm64.zip";
        let path = temp.path().join(name);
        fs::write(&path, b"sample").unwrap();
        let signed = key.sign(&signature::message(name, &b"sample"[..]).unwrap());
        let check = |n| verify(n, &path, key.public_key().as_ref(), signed.as_ref());
        check(name).unwrap();
        assert_eq!(check("CirroPort-0.2.13-macos-arm64.zip"), Err(INVALID));
        assert_eq!(
            check("CirroPort-0.2.12-windows-x64-setup.msi"),
            Err(INVALID)
        );
        let public = STANDARD.decode(PUBLIC.trim()).unwrap();
        assert_eq!(public.len(), 32);
        assert_eq!(verify(name, &path, &public, signed.as_ref()), Err(INVALID));
        fs::write(path.as_path(), b"tamper").unwrap();
        assert_eq!(check(name), Err(INVALID));
    }

    #[tokio::test]
    async fn incomplete_or_forged_asset_is_not_retained() {
        use tokio::io::AsyncReadExt;
        let temp = tempfile::tempdir().unwrap();
        for size in [2, 3, 4] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            tokio::spawn(async move {
                let (mut peer, _) = listener.accept().await.unwrap();
                let _ = peer.read(&mut [0; 1024]).await;
                peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc")
                    .await
                    .unwrap();
            });
            let response = Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .get(format!("http://{addr}"))
                .send()
                .await
                .unwrap();
            let info = Download {
                name: "package.zip".into(),
                size,
                tag: "v0.2.14".into(),
            };
            assert!(save_response(
                response,
                temp.path().to_owned(),
                info,
                vec![0; 64],
                Arc::default()
            )
            .await
            .is_err());
            assert_eq!(temp.path().read_dir().unwrap().count(), 0);
        }
    }

    #[tokio::test]
    #[ignore = "requires an internet connection"]
    async fn check_real_public_channel() {
        let found = latest().await.unwrap();
        println!("Newer release available: {}", found.is_some());
    }
}
