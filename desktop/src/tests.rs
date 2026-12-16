use super::*;
use cirroport_core::{Directory, Listing, Page};

struct ExampleDrive;

impl Drive for ExampleDrive {
    fn provider_name(&self) -> &'static str {
        "Test drive"
    }

    fn list(&self, dir: Directory) -> Listing<'_> {
        Box::pin(async move {
            let kind = match dir.folder.as_deref() {
                None => ItemKind::Folder {
                    locator: "opaque-id".into(),
                },
                Some("opaque-id") => ItemKind::File { bytes: 1_u64 << 40 },
                _ => return Err(ListError::InvalidLocation),
            };
            Ok(Page {
                entries: vec![Entry {
                    modified: None,
                    id: u64::MAX.to_string(),
                    name: "文件".into(),
                    kind,
                }],
                next: None,
            })
        })
    }
}

#[test]
fn headless_window_routes_navigation_and_clears_the_list_on_sign_out() {
    i_slint_backend_testing::init_integration_test_with_system_time();
    let runtime = Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    // Drop the window (including open PDF handles) before the Tokio runtime,
    // even when an assertion unwinds while a preview is still on screen.
    let window = Shell::new().unwrap();
    let controller = Controller::bind(&window, runtime.handle().clone());
    controller.select(None);
    assert!(!window.get_connected());
    assert!(!window.get_busy());
    assert_eq!(window.get_files().row_count(), 0);

    controller.select(Some(Arc::new(ExampleDrive)));
    assert!(window.get_connected());
    assert!(window.get_busy());
    assert_eq!(window.get_provider_name(), "Test drive");

    let tick = slint::Timer::default();
    let shell = window.as_weak();
    tick.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(5),
        move || {
            let window = shell.unwrap();
            if !window.get_busy()
                && !window.global::<Ui>().get_preview_busy()
                && !window.global::<Ui>().get_read_busy()
                && !window.global::<Ui>().get_file_busy()
            {
                slint::quit_event_loop().unwrap();
            }
        },
    );
    // Fail a broken event-loop bridge instead of hanging the test runner.
    let timeout = slint::Timer::default();
    timeout.start(
        slint::TimerMode::SingleShot,
        std::time::Duration::from_secs(20),
        || {
            slint::quit_event_loop().unwrap();
        },
    );
    slint::run_event_loop_until_quit().unwrap();
    assert!(!window.get_busy());
    let folder = window.get_files().row_data(0).unwrap();
    assert!(folder.is_folder);
    window.invoke_open_folder(folder.locator);
    assert_eq!(window.get_files().row_count(), 0);
    slint::run_event_loop_until_quit().unwrap();
    let file = window.get_files().row_data(0).unwrap();
    assert!(!file.is_folder);
    assert_eq!(file.id, u64::MAX.to_string());
    assert_eq!(file.bytes, (1_u64 << 40).to_string());
    controller.select(None);
    assert!(!window.get_connected());
    assert_eq!(window.get_files().row_count(), 0);

    let ui = window.global::<Ui>();
    ui.invoke_command("demo".into());
    slint::run_event_loop_until_quit().unwrap();
    assert_eq!(ui.get_count(), 2);
    // A video can still be managed as a file, including with an explicit
    // read command left over from a previous selection.
    let video = window
        .get_files()
        .iter()
        .position(|f| f.name.ends_with(".mkv"))
        .unwrap();
    ui.set_inspector(false);
    ui.invoke_activate(video as i32);
    assert!(ui.get_inspector());
    assert_eq!(ui.get_current().kind, "video");
    assert!(!ui.get_can_preview());
    ui.invoke_command("read-file".into());
    assert_eq!(ui.get_modal(), 0);
    assert!(ui.get_read_notice().is_empty());
    for (action, modal) in [("download", 5), ("share", 6), ("delete", 4)] {
        ui.invoke_command(action.into());
        assert_eq!(ui.get_modal(), modal);
        let before = window.get_files().row_count();
        ui.invoke_command("escape".into());
        assert_eq!(window.get_files().row_count(), before);
    }
    let rows = window.get_files().row_count();
    let first = window.get_files().row_data(0).unwrap().name;
    ui.invoke_select(0, false, false, false);
    ui.invoke_select(2, true, false, false);
    assert_eq!(ui.get_count(), 2);
    ui.invoke_select(4, false, true, false);
    assert_eq!(ui.get_count(), 3);
    ui.invoke_command("invert".into());
    assert_eq!(ui.get_count() as usize, rows - 3);
    ui.invoke_command("all".into());
    assert_eq!(ui.get_count() as usize, rows);
    ui.invoke_command("clear".into());
    assert_eq!(ui.get_count(), 0);

    assert!(ui.get_current().name.is_empty());
    ui.invoke_sort(1);
    slint::run_event_loop_until_quit().unwrap();
    assert_eq!(ui.get_sort_column(), 1);
    assert!(ui.get_descending());
    assert_eq!(
        window.get_files().row_data(0).unwrap().name,
        "ShareSync_Subscriptions"
    );
    ui.invoke_sort(1);
    slint::run_event_loop_until_quit().unwrap();
    assert!(!ui.get_descending());
    assert_eq!(window.get_files().row_data(0).unwrap().name, first);
    ui.set_view(2);
    ui.invoke_view_changed();
    ui.invoke_select(0, false, false, false);
    slint::run_event_loop_until_quit().unwrap();
    assert_eq!(
        ui.get_preview_rows().row_data(0).unwrap().name,
        "README.txt"
    );
    ui.invoke_preview_open(0);
    assert_eq!(ui.get_current().name, "README.txt");
    assert!(ui.get_has_parent());
    assert!(ui.get_can_preview());
    ui.invoke_command("read-file".into());
    assert_eq!(ui.get_modal(), 7);
    slint::run_event_loop_until_quit().unwrap();
    assert_eq!(ui.get_read_lines().row_data(0).unwrap(), "CirroPort");
    ui.invoke_command("escape".into());
    assert_eq!(ui.get_modal(), 0);
    assert_eq!(ui.get_read_lines().row_count(), 0);
    assert_eq!(ui.get_preview_rows().row_count(), 0);
    ui.invoke_command("up".into());
    slint::run_event_loop_until_quit().unwrap();
    ui.set_view(0);
    ui.invoke_view_changed();
    for idx in [1, 2, 3] {
        ui.invoke_navigate(idx);
        slint::run_event_loop_until_quit().unwrap();
        assert_ne!(window.get_files().row_data(0).unwrap().name, first);
        assert_eq!(ui.get_count(), 0);
    }
    // Local files never open a download. Neither cancel nor a one-off
    // destination/strategy may mutate the user's saved preferences.
    ui.invoke_select(0, false, false, false);
    ui.invoke_command("share".into());
    assert_eq!(ui.get_modal(), 0);
    ui.invoke_command("download".into());
    assert_eq!(ui.get_modal(), 0);
    ui.invoke_navigate(0);
    slint::run_event_loop_until_quit().unwrap();
    let queued = controller
        .tasks
        .borrow()
        .iter()
        .filter(|t| t.queue == 0)
        .count();
    let jobs = ui.get_jobs().row_count();
    let default_path = ui.get_path();
    ui.invoke_select(0, false, false, false);
    ui.invoke_command("share".into());
    assert_eq!(ui.get_modal(), 6);
    assert_eq!(ui.get_share_period(), 1);
    assert_eq!(ui.get_share_code().len(), 4);
    ui.set_share_code("abc?".into());
    ui.invoke_command("create-link".into());
    assert!(ui.get_share_note().contains("4 位"));
    ui.invoke_command("random-code".into());
    ui.invoke_command("create-link".into());
    assert!(ui.get_share_link().is_empty());
    assert!(!ui.get_share_busy());
    assert_eq!(ui.get_jobs().row_count(), jobs);
    ui.invoke_command("escape".into());
    assert!(ui.get_share_code().is_empty());
    ui.invoke_command("download".into());
    assert_eq!(ui.get_modal(), 5);
    assert_eq!(ui.get_destination(), default_path);
    ui.set_destination("different".into());
    ui.set_download_conflict(1);
    ui.invoke_command("escape".into());
    assert_eq!(ui.get_modal(), 0);
    assert_eq!(ui.get_path(), default_path);
    assert_eq!(ui.get_jobs().row_count(), jobs);
    ui.invoke_select(2, true, false, false);
    ui.invoke_command("download".into());
    assert_eq!(ui.get_modal(), 5);
    assert_eq!(ui.get_destination(), default_path);
    assert_eq!(ui.get_download_conflict(), ui.get_conflict());
    assert_eq!(ui.get_jobs().row_count(), jobs);
    ui.invoke_command("confirm".into());
    assert_eq!(ui.get_page(), 4);
    assert_eq!(ui.get_jobs().row_count(), queued + 2);
    ui.invoke_navigate(4);
    assert_eq!(window.get_files().row_count(), 0);
    let download = ui.get_jobs().row_data(0).unwrap().name;
    ui.invoke_command("pause".into());
    assert_eq!(ui.get_speed(), "0 B/s");
    ui.invoke_navigate(5);
    let mut seen = HashSet::from([download.to_string()]);
    for queue in 0..3 {
        ui.set_queue(queue);
        ui.invoke_command("queue".into());
        assert!(seen.insert(ui.get_jobs().row_data(0).unwrap().name.to_string()));
    }
    ui.invoke_navigate(7);
    ui.set_settings(4);
    // Exercise real pointer/keyboard routing through the Slint controls.
    use slint::platform::{PointerEventButton, WindowEvent};
    let win = window.window();
    win.dispatch_event(WindowEvent::Resized {
        size: slint::LogicalSize::new(1186., 670.),
    });
    let click = |x, y| {
        let position = slint::LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        win.dispatch_event(WindowEvent::PointerPressed { position, button });
        win.dispatch_event(WindowEvent::PointerReleased { position, button });
    };
    let type_char = |text: &str| {
        win.dispatch_event(WindowEvent::KeyPressed { text: text.into() });
        win.dispatch_event(WindowEvent::KeyReleased { text: text.into() });
    };
    // Exercise the two independent checkboxes and the actual cancel pill.
    ui.invoke_navigate(4);
    let count = ui.get_jobs().row_count();
    ui.invoke_cancel_download(2); // completed demo item
    assert_eq!(ui.get_modal(), 0);
    click(1103., 272.);
    assert_eq!(ui.get_modal(), 10);
    assert_eq!(ui.get_cancel_name(), download);
    assert!(ui.get_keep_download() && ui.get_keep_original());
    click(402., 321.);
    assert!(!ui.get_keep_download() && ui.get_keep_original());
    click(480., 370.);
    assert!(!ui.get_keep_download() && !ui.get_keep_original());
    ui.invoke_navigate(5);
    assert_eq!(ui.get_page(), 4);
    ui.invoke_command("escape".into());
    assert_eq!(ui.get_jobs().row_count(), count);
    ui.invoke_cancel_download(1);
    assert!(ui.get_keep_download() && ui.get_keep_original());
    let removed = ui.get_cancel_name();
    click(762., 452.);
    assert_eq!(ui.get_modal(), 0);
    assert_eq!(ui.get_jobs().row_count(), count - 1);
    assert!(!ui.get_jobs().iter().any(|j| j.name == removed));
    ui.invoke_navigate(5);
    ui.invoke_cancel_download(0);
    assert_eq!(ui.get_modal(), 0);
    ui.invoke_navigate(7);
    ui.set_settings(4);
    assert_eq!(ui.get_steps().row_data(4), Some(30));
    click(1069., 292.);
    type_char("4");
    type_char("4");
    assert_eq!(ui.get_steps().row_data(4), Some(44));
    click(1120., 292.);
    assert_eq!(ui.get_steps().row_data(4), Some(45));
    click(1069., 352.);
    type_char("x");
    assert!(ui.get_ignore_rules().contains("x"));
    ui.set_ignore_rules("*.bak, .cache".into());
    ui.invoke_navigate(6);
    assert_eq!(ui.get_ignore_rules(), "*.bak, .cache");
    ui.invoke_navigate(7);
    ui.invoke_command("reset".into());
    assert_eq!(ui.get_steps().row_data(4), Some(30));
    assert_eq!(ui.get_ignore_rules(), ".git, target, *.tmp");
    assert!(ui.get_remember());
    ui.invoke_step(0, 100);
    ui.invoke_step(1, -100);
    assert_eq!(ui.get_steps().row_data(0), Some(16));
    assert_eq!(ui.get_steps().row_data(1), Some(1));
    ui.invoke_command("login".into());
    assert!(ui.get_login());
    assert!(!ui.get_verifying());
    assert_eq!(ui.get_qr_state(), 4);
    ui.invoke_command("escape".into());
    assert!(!ui.get_login());

    // Use a temporary local directory, never the user's profile or network.
    let dir = tempfile::tempdir().unwrap();
    let files = dir.path();
    let sample = |name: &str| {
        reader::SAMPLES
            .iter()
            .find(|(n, _)| n.ends_with(name))
            .unwrap()
            .1
    };
    for (name, suffix) in [
        ("01.PNG", "png"),
        ("02.png", "png"),
        ("Report.DOCX", "docx"),
        ("Book.Pdf", "pdf"),
    ] {
        std::fs::write(files.join(name), sample(suffix)).unwrap();
    }
    std::fs::write(files.join("bad.png"), b"bad png").unwrap();
    ui.set_demo(false);
    controller.local.replace(files.to_owned());
    ui.invoke_navigate(3);
    slint::run_event_loop_until_quit().unwrap();
    ui.invoke_select(0, false, false, false);
    ui.invoke_command("delete".into());
    assert_eq!(ui.get_modal(), 4);
    assert_eq!(
        ui.get_delete_names(),
        window.get_files().row_data(0).unwrap().name
    );
    ui.invoke_navigate(0);
    assert_eq!(ui.get_page(), 3);
    ui.invoke_command("escape".into());
    assert!(controller.deletion.borrow().is_none());
    assert_eq!(std::fs::read_dir(files).unwrap().count(), 5);
    ui.invoke_command("upload".into());
    assert_eq!(ui.get_modal(), 0); // No account, no upload.
    controller
        .accounts
        .borrow_mut()
        .push(session::Account::offline_fixture());
    controller.active.set(0);
    ui.invoke_command("upload".into());
    assert_eq!(ui.get_modal(), 8);
    slint::run_event_loop_until_quit().unwrap();
    assert!(ui.get_upload_summary().contains("1 个文件"));
    assert_eq!(ui.get_upload_target(), "/");
    assert_eq!(ui.get_upload_conflict(), 0);
    ui.set_upload_target("/../".into());
    ui.invoke_command("confirm-upload".into());
    assert_eq!(ui.get_modal(), 8);
    assert!(controller.accounts.borrow()[0].upload_submission.is_none());
    ui.invoke_command("escape".into());
    assert!(controller.upload.borrow().is_none());
    controller.accounts.borrow_mut().clear();
    ui.invoke_command("clear".into());
    let activate = |name: &str| {
        let i = window
            .get_files()
            .iter()
            .position(|r| r.name == name)
            .unwrap();
        ui.invoke_activate(i as i32);
        assert_eq!(ui.get_modal(), 7);
        slint::run_event_loop_until_quit().unwrap();
        assert!(!ui.get_read_busy());
    };
    activate("01.PNG");
    assert_eq!(ui.get_read_image().size().width, 256);
    assert_eq!(ui.get_read_total(), 3);
    assert_eq!(ui.get_preview_label(), "预览图片");
    assert!(ui.get_read_error().is_empty());
    win.dispatch_event(WindowEvent::PointerScrolled {
        position: slint::LogicalPosition::new(593., 320.),
        delta_x: 0.,
        delta_y: 120.,
    });
    assert_eq!(ui.get_read_zoom(), 125);
    // Activate the actual next-image pill in the 1186 x 670 test window.
    click(560., 616.);
    slint::run_event_loop_until_quit().unwrap();
    assert_eq!(ui.get_read_zoom(), 100);
    assert_eq!(ui.get_current().name, "02.png");
    assert!(ui.get_read_image().size().width > 0);
    ui.invoke_command("read-prev".into());
    ui.invoke_command("escape".into());
    slint::run_event_loop_until_quit().unwrap();
    assert_eq!(ui.get_read_image().size().width, 0);
    assert!(ui.get_read_error().is_empty());
    activate("bad.png");
    assert!(!ui.get_read_error().is_empty());
    assert_eq!(ui.get_read_image().size().width, 0);
    ui.invoke_command("escape".into());
    activate("Report.DOCX");
    assert!(ui.get_read_lines().iter().any(|s| s.contains("图片缩放")));
    assert!(ui.get_read_lines().iter().any(|s| s.contains("CirroPort")));
    ui.invoke_command("escape".into());
    #[cfg(any(windows, target_os = "macos"))]
    {
        activate("Book.Pdf");
        assert_eq!(ui.get_read_total(), 2, "{}", ui.get_read_error());
        assert_eq!(ui.get_read_index(), 1);
        // Even if the original disappears, turning a page uses the open document.
        std::fs::remove_file(files.join("Book.Pdf")).unwrap();
        win.dispatch_event(WindowEvent::KeyPressed {
            text: slint::platform::Key::RightArrow.into(),
        });
        win.dispatch_event(WindowEvent::KeyReleased {
            text: slint::platform::Key::RightArrow.into(),
        });
        slint::run_event_loop_until_quit().unwrap();
        assert_eq!(ui.get_read_index(), 2, "{}", ui.get_read_error());
        ui.invoke_command("read-next".into());
        assert!(!ui.get_read_busy());
        ui.invoke_command("escape".into());
        assert_eq!(ui.get_read_total(), 0);
        assert_eq!(ui.get_read_image().size().width, 0);
    }
    controller.select(None);
    assert_eq!(ui.get_thumb().size().width, 0);
    check_paused_download_cancel(&controller, &window, &runtime);
}

// Exercise the complete desktop path with a restored partial download and an
// existing file at the destination. Never consult the user's vault or network.
fn check_paused_download_cancel(
    controller: &Rc<Controller>,
    window: &Shell,
    runtime: &tokio::runtime::Runtime,
) {
    use cirroport_baidu::{BaiduDrive, DownloadOptions, UserAuth};
    use cirroport_engine::{
        downloader::{engine::build_download_temp_path, DownloadConflictStrategy},
        persistence::{scan_all_metadata, PersistenceManager},
    };
    let ui = window.global::<Ui>();
    let tmp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let journal = tmp.path().join("1001");
    let target = tmp.path().join("sample.txt");
    let id = "480c47ad-2628-430c-9775-a61402bd5475";
    let part = build_download_temp_path(&target, id);
    let mut account = session::Account::offline_fixture();
    account.drive = Arc::new(
        BaiduDrive::from_session(UserAuth::new(1001, "test".into(), "offline".into()))
            .unwrap()
            .with_download_store(tmp.path().to_path_buf()),
    );
    runtime.block_on(async {
        let mut pm = PersistenceManager::for_downloads(journal.clone(), 1001).unwrap();
        pm.register_download_task(
            id.into(),
            1,
            "/sample.txt".into(),
            target.clone(),
            4096,
            1024,
            4,
            None,
            None,
            None,
            false,
            None,
            None,
            None,
            None,
            Some(1001),
        )
        .unwrap();
        pm.on_chunk_completed(id, 0);
        pm.shutdown().await;
        std::fs::write(&part, [1; 4096]).unwrap();
        let options = DownloadOptions {
            destination: tmp.path().to_owned(),
            conflict: DownloadConflictStrategy::AutoRename,
            concurrent: 1,
            threads: 1,
            retries: 1,
        };
        account
            .drive
            .restore_downloads(options, false)
            .await
            .unwrap();
    });
    std::fs::write(&target, b"original").unwrap();
    ui.invoke_navigate(4);
    controller.accounts.borrow_mut().push(account);
    controller.reset_tasks();
    let wait_for = |ready: &dyn Fn() -> bool| {
        for _ in 0..100 {
            if ready() {
                return;
            }
            slint::run_event_loop_until_quit().unwrap();
        }
        panic!("download dialog timed out");
    };
    wait_for(&|| ui.get_jobs().row_count() == 1);
    let row = ui.get_jobs().row_data(0).unwrap();
    assert_eq!(row.state, "paused");
    ui.invoke_cancel_download(row.row_id);
    ui.invoke_command("escape".into());
    ui.invoke_cancel_download(row.row_id);
    wait_for(&|| !ui.get_cancel_checking());
    assert_eq!(ui.get_modal(), 10);
    assert!(ui.get_has_part() && ui.get_keep_download());
    assert_eq!(ui.get_original_size(), "8 B");
    assert!(ui.get_keep_original());
    ui.set_keep_download(false);
    ui.invoke_command("confirm-download-cancel".into());
    wait_for(&|| ui.get_modal() == 0 && ui.get_jobs().row_count() == 0);
    assert_eq!(std::fs::read(&target).unwrap(), b"original");
    assert!(!part.exists());
    let account = controller.accounts.borrow_mut().pop().unwrap();
    runtime.block_on(account.drive.close_downloads(false));
    assert!(scan_all_metadata(&journal).unwrap().is_empty());
}
