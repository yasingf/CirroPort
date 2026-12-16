//! Native entry point. Slint owns the main thread; network tasks run on Tokio.

mod actions;
mod cancel_download;
mod delete;
mod download;
#[cfg(windows)]
mod dpapi;
mod drives;
mod platform;
mod preferences;
mod preview;
mod reader;
mod session;
mod share;
mod transfer;
mod update;
mod upload;
mod vault;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use cirroport_core::{Browser, Drive, Entry, ItemKind, ListError, Request};
use slint::{ComponentHandle, Model, VecModel};
use tokio::runtime::{Builder, Handle};
use tokio::task::AbortHandle;

slint::include_modules!();

pub fn run(drive: Option<Arc<dyn Drive>>) -> Result<(), Box<dyn std::error::Error>> {
    let window = Shell::new()?;
    let runtime = Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("cirroport-io")
        .enable_all()
        .build()?;
    let controller = Controller::bind(&window, runtime.handle().clone());
    let args: Vec<_> = std::env::args().collect();
    let ui = window.global::<Ui>();
    let t = window.global::<CirroTheme>();
    t.set_mac(cfg!(target_os = "macos") || args.iter().any(|s| s == "--preview-macos"));
    if vault::PORTABLE && vault::portable_dir().is_none() {
        return Err("无法定位便携版的程序目录".into());
    }
    ui.set_version(
        if vault::PORTABLE {
            concat!(env!("CARGO_PKG_VERSION"), " · 便携版")
        } else {
            env!("CARGO_PKG_VERSION")
        }
        .into(),
    );
    if t.get_mac() {
        ui.set_shortcut(
            if cfg!(target_os = "macos") {
                "⌘ K"
            } else {
                "Cmd K"
            }
            .into(),
        );
    }
    ui.set_demo(drive.is_none() && args.iter().any(|s| s == "--demo"));
    if ui.get_demo() {
        preferences::reset(&window);
    } else {
        preferences::load(&window);
        if drive.is_none() && !controller.open_profile() {
            rfd::MessageDialog::new()
                .set_title("CirroPort")
                .set_description(if vault::PORTABLE {
                    "无法打开便携版的 Data 目录。请解压到可写文件夹，并关闭同一目录中的其他实例。"
                } else {
                    "无法打开本机资料。请关闭其他正在运行的 CirroPort 窗口，或检查目录权限。"
                })
                .show();
            return Ok(());
        }
    }
    let check_on_start = drive.is_none() && !ui.get_demo() && ui.get_auto_update();
    if drive.is_some() {
        controller.select(drive);
    } else {
        controller.navigate(0);
    }
    controller.reset_tasks();
    platform::configure(&window);
    if check_on_start {
        controller.check_update(false);
    }
    #[cfg(debug_assertions)]
    if let Ok(dir) = std::env::var("CIRROPORT_CAPTURE") {
        platform::capture(&window, dir);
    }
    let result = window.run();
    controller.reader.stop(&window);
    controller.cancel();
    controller.finish_download_cancel();
    for account in controller.accounts.borrow().iter() {
        controller.stop_transfers(account, false);
    }
    runtime.shutdown_background();
    Ok(result?)
}

struct Controller {
    window: slint::Weak<Shell>,
    browser: RefCell<Browser>,
    rows: Rc<VecModel<FileRow>>,
    jobs: Rc<VecModel<Job>>,
    reader: reader::Reader,
    preview: RefCell<Browser>,
    preview_parent: RefCell<Option<String>>,
    preview_job: RefCell<Option<AbortHandle>>,
    io: Handle,
    running: RefCell<Option<AbortHandle>>,
    selected: RefCell<HashSet<String>>,
    deletion: RefCell<Option<delete::Selection>>,
    download_cancel: RefCell<Option<cancel_download::Pending>>,
    upload: RefCell<Option<upload::Pending>>,
    updater: update::Updater,
    anchor: Cell<Option<usize>>,
    history: RefCell<Vec<(String, Option<String>)>>,
    profile: RefCell<Option<vault::Profile>>,
    accounts: RefCell<Vec<session::Account>>,
    active: Cell<usize>,
    auth_job: RefCell<Option<AbortHandle>>,
    auth_gen: Cell<u64>,
    lock: RefCell<session::Lock>,
    tasks: RefCell<Vec<transfer::Task>>,
    local: RefCell<PathBuf>,
    toast: slint::Timer,
    download_tick: slint::Timer,
    snapshot_id: Cell<u64>,
    initial_selection: Cell<bool>,
}

impl Controller {
    fn bind(window: &Shell, io: Handle) -> Rc<Self> {
        let controller = Rc::new(Self {
            window: window.as_weak(),
            browser: RefCell::new(Browser::default()),
            reader: Default::default(),
            preview: Default::default(),
            preview_parent: Default::default(),
            preview_job: Default::default(),
            rows: Rc::new(VecModel::default()),
            jobs: Rc::new(VecModel::default()),
            io,
            running: RefCell::default(),
            selected: Default::default(),
            deletion: Default::default(),
            download_cancel: Default::default(),
            upload: Default::default(),
            updater: Default::default(),
            anchor: Default::default(),
            history: Default::default(),
            profile: Default::default(),
            accounts: Default::default(),
            active: Default::default(),
            auth_job: Default::default(),
            auth_gen: Default::default(),
            lock: Default::default(),
            tasks: Default::default(),
            local: RefCell::new(drives::home()),
            toast: Default::default(),
            download_tick: Default::default(),
            snapshot_id: Default::default(),
            initial_selection: Default::default(),
        });
        window.set_files(controller.rows.clone().into());
        window
            .global::<Ui>()
            .set_jobs(controller.jobs.clone().into());

        let root = controller.clone();
        window.on_open_root(move || root.open(None));
        let child = controller.clone();
        window.on_open_folder(move |locator| child.open(Some(locator.to_string())));
        let next = controller.clone();
        window.on_load_more(move || {
            let request = next.browser.borrow_mut().more();
            if let Some(request) = request {
                next.start(request);
            }
        });
        controller.bind_actions(window);
        controller
    }

    fn select(self: &Rc<Self>, drive: Option<Arc<dyn Drive>>) {
        let request = self.browser.borrow_mut().select(drive);
        self.replace(request);
    }

    fn open(self: &Rc<Self>, folder: Option<String>) {
        let request = self.browser.borrow_mut().open(folder);
        self.replace(request);
    }

    fn replace(self: &Rc<Self>, request: Option<Request>) {
        self.cancel();
        self.selected.borrow_mut().clear();
        self.anchor.set(None);
        self.reset_scroll();
        self.rows.set_vec(Vec::new());
        match request {
            Some(request) => self.start(request),
            None => self.refresh(),
        }
    }

    fn reset_scroll(&self) {
        if let Some(w) = self.window.upgrade() {
            let ui = w.global::<Ui>();
            ui.set_scroll_reset(ui.get_scroll_reset().wrapping_add(1));
        }
    }

    fn cancel(&self) {
        if let Some(job) = self.running.take() {
            job.abort();
        }
    }

    fn start(self: &Rc<Self>, request: Request) {
        if self.browser.borrow().entries().is_empty() {
            self.refresh();
        } else if let Some(w) = self.window.upgrade() {
            // Keep the current model and scroll offset intact during page requests.
            w.set_busy(true);
            w.set_can_load_more(false);
            w.set_error_message(Default::default());
        }
        let fallback = request.unavailable();
        let task = self.io.spawn(request.execute());
        self.running.replace(Some(task.abort_handle()));
        let weak = Rc::downgrade(self);
        // Await the worker without blocking Slint or sending UI objects across threads.
        slint::spawn_local(async move {
            let response = task.await.unwrap_or(fallback);
            if let Some(controller) = weak.upgrade() {
                let accepted = controller.browser.borrow_mut().finish(response);
                if accepted {
                    controller.running.take();
                    controller.refresh();
                }
            }
        })
        .expect("Slint event loop must be initialized on the main thread");
    }

    fn refresh(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let browser = self.browser.borrow();
        window.set_connected(browser.provider_name().is_some());
        window.set_provider_name(
            browser
                .provider_name()
                .unwrap_or(cirroport_baidu::PROVIDER_NAME)
                .into(),
        );
        window.set_can_load_more(browser.has_more());
        window.set_error_message(
            match browser.error() {
                None => "",
                Some(ListError::InvalidLocation) => "无效的目录或分页位置",
                Some(ListError::Unavailable) => "读取目录失败，请重试",
            }
            .into(),
        );
        if !browser.loading() && self.initial_selection.replace(false) {
            self.selected
                .borrow_mut()
                .extend(browser.entries().iter().take(2).map(|e| e.id.clone()));
        }
        window.set_busy(browser.loading());
        drop(browser);
        self.filter();
    }
}

impl From<&Entry> for FileRow {
    fn from(entry: &Entry) -> Self {
        let mut row = Self {
            id: entry.id.as_str().into(),
            name: entry.name.as_str().into(),
            ..Default::default()
        };
        match &entry.kind {
            ItemKind::Folder { locator } => {
                row.is_folder = true;
                row.locator = locator.as_str().into();
            }
            ItemKind::File { bytes } => row.bytes = bytes.to_string().into(),
        }
        row
    }
}

#[cfg(test)]
mod tests;
