//! Launch installed players directly with one local URL argument, never a shell.
use super::*;
use std::{path::Path, process::Command};

#[cfg(windows)]
const KNOWN: &[(&str, &str)] = &[
    ("mpv.net", r"mpv.net\mpvnet.exe"),
    ("mpv.net", r"mpv.net\mpv.net.exe"),
    ("mpv", r"mpv\mpv.exe"),
    ("VLC", r"VideoLAN\VLC\vlc.exe"),
    ("PotPlayer", r"DAUM\PotPlayer\PotPlayerMini64.exe"),
    ("PotPlayer", r"DAUM\PotPlayer\PotPlayerMini.exe"),
    ("MPC-HC", r"MPC-HC\mpc-hc64.exe"),
    ("MPC-HC", r"MPC-HC\mpc-hc.exe"),
    ("MPC-BE", r"MPC-BE x64\mpc-be64.exe"),
    ("MPC-BE", r"MPC-BE\mpc-be.exe"),
    ("Windows Media Player", r"Windows Media Player\wmplayer.exe"),
];
#[cfg(target_os = "macos")]
const KNOWN: &[(&str, &str)] = &[
    ("IINA", "IINA.app"),
    ("mpv", "mpv.app"),
    ("VLC", "VLC.app"),
    ("QuickTime Player", "QuickTime Player.app"),
];
#[cfg(not(any(windows, target_os = "macos")))]
const KNOWN: &[(&str, &str)] = &[
    ("mpv", "mpv"),
    ("VLC", "vlc"),
    ("Celluloid", "celluloid"),
    ("GNOME Videos", "totem"),
];

#[cfg(windows)]
mod registry;

fn roots() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        ["ProgramFiles", "ProgramFiles(x86)"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .chain(std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("Programs")))
            .collect()
    }
    #[cfg(target_os = "macos")]
    {
        vec![
            "/Applications".into(),
            drives::home().join("Applications"),
            "/System/Applications".into(),
        ]
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        vec![
            "/usr/bin".into(),
            "/usr/local/bin".into(),
            "/snap/bin".into(),
            drives::home().join(".local/bin"),
        ]
    }
}

fn valid(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    #[cfg(windows)]
    {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            && path.is_file()
    }
    #[cfg(target_os = "macos")]
    {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
            && path.join("Contents/Info.plist").is_file()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
}

fn name(path: &str) -> String {
    if path.is_empty() {
        return "自动选择".into();
    }
    let path = Path::new(path);
    if let Some((name, _)) = KNOWN.iter().find(|(_, p)| {
        Path::new(p)
            .file_name()
            .zip(path.file_name())
            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
    }) {
        return name.to_string();
    }
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub(super) fn installed() -> Vec<PathBuf> {
    let mut found = Vec::new();
    let roots = roots();
    #[cfg(windows)]
    let registered = registry::installed();
    for (_, relative) in KNOWN {
        let candidates = roots.iter().map(|root| root.join(relative));
        #[cfg(windows)]
        let candidates = candidates.chain(
            registered
                .iter()
                .filter(|path| registry::matches_program(path, relative))
                .cloned(),
        );
        for path in candidates {
            if valid(&path)
                && path.to_str().is_some()
                && !found.iter().any(|p: &PathBuf| {
                    if cfg!(windows) {
                        p.as_os_str().eq_ignore_ascii_case(path.as_os_str())
                    } else {
                        p == &path
                    }
                })
            {
                found.push(path);
            }
        }
    }
    found
}

pub(super) fn command(path: &Path, url: &str) -> Option<Command> {
    if !valid(path) || !url.starts_with("http://127.0.0.1:") {
        return None;
    }
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut cmd = Command::new("/usr/bin/open");
        cmd.arg("-a").arg(path);
        cmd
    };
    #[cfg(not(target_os = "macos"))]
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW for console players
    }
    cmd.arg(url);
    Some(cmd)
}

fn launch(path: &Path, url: &str) -> bool {
    let Some(mut child) = command(path, url).and_then(|mut cmd| cmd.spawn().ok()) else {
        return false;
    };
    #[cfg(unix)]
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    #[cfg(windows)]
    let _ = child.try_wait();
    true
}

pub(super) fn play(window: &Shell) {
    let ui = window.global::<Ui>();
    let url = ui.get_player_url();
    if url.is_empty() || ui.get_demo() {
        return;
    }
    let chosen = ui.get_player_path();
    let launched = if chosen.is_empty() {
        installed().into_iter().find(|p| launch(p, &url))
    } else {
        let path = PathBuf::from(chosen.as_str());
        launch(&path, &url).then_some(path)
    };
    let message = match launched {
        Some(p) => format!("已请求 {} 打开视频", name(&p.to_string_lossy())),
        None => "无法启动播放器，可切换播放器或复制播放地址".into(),
    };
    ui.set_read_notice(message.into());
}

pub(super) fn set(window: &Shell, path: &str) {
    let ui = window.global::<Ui>();
    ui.set_player_path(path.into());
    ui.set_player_name(name(path).into());
}

pub(super) fn show(window: &Shell) {
    let ui = window.global::<Ui>();
    let current = ui.get_player_path();
    let mut paths = if ui.get_demo() { vec![] } else { installed() };
    if !current.is_empty() && !paths.iter().any(|p| p == Path::new(current.as_str())) {
        paths.insert(0, PathBuf::from(current.as_str()));
    }
    let mut rows = vec![PlayerOption {
        title: "自动选择".into(),
        path: "".into(),
    }];
    for path in paths {
        let path = path.to_string_lossy();
        rows.push(PlayerOption {
            title: name(&path).into(),
            path: path.as_ref().into(),
        });
    }
    ui.set_player_options(Rc::new(VecModel::from(rows)).into());
    ui.set_modal(9);
}

impl Controller {
    pub(super) fn choose_player(self: &Rc<Self>, idx: i32) {
        let window = self.window.unwrap();
        let ui = window.global::<Ui>();
        if ui.get_modal() != 9 || ui.get_locked() {
            return;
        }
        let path = if idx == -1 {
            if ui.get_demo() {
                self.notify("请退出示例模式后选择程序");
                return;
            }
            use slint::winit_030::WinitWindowAccessor;
            let dialog = rfd::FileDialog::new().set_title("选择已安装的视频播放器");
            #[cfg(windows)]
            let dialog = dialog.add_filter("播放器程序", &["exe"]);
            #[cfg(target_os = "macos")]
            let dialog = dialog.add_filter("应用程序", &["app"]);
            let dialog = window
                .window()
                .with_winit_window(|w| dialog.clone().set_parent(w))
                .unwrap_or(dialog);
            let Some(path) = dialog.pick_file() else {
                return;
            };
            let Some(path) = path.to_str() else {
                self.notify("无法识别程序路径");
                return;
            };
            path.to_owned()
        } else if let Some(option) = ui.get_player_options().row_data(idx as usize) {
            option.path.to_string()
        } else {
            return;
        };
        if !path.is_empty() && !valid(Path::new(&path)) {
            self.notify("播放器不可用，请重新选择程序");
            return;
        }
        let playing = !ui.get_player_url().is_empty();
        set(&window, &path);
        ui.set_modal(0);
        if !ui.get_demo() && preferences::save_player(path).is_err() {
            self.notify("仅本次使用该播放器，未能保存偏好");
        }
        if playing {
            // Retire the old address so two external processes cannot keep
            // downloading the same movie. Never terminate the user's player.
            self.reader.stop(&window);
            self.preview_file();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choices_use_only_absolute_programs() {
        assert_eq!(name(""), "自动选择");
        assert!(!valid(Path::new("mpv.exe")));
        assert!(!valid(Path::new("https://example.com/mpv.exe")));
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("My Player.exe");
        assert_eq!(name(file.to_str().unwrap()), "My Player");
        assert!(!valid(&file));
        assert!(!valid(dir.path()));
        #[cfg(windows)]
        {
            std::fs::write(&file, b"test").unwrap();
            assert!(valid(&file));
            assert!(!launch(&file, "https://example.com/"));
            let script = dir.path().join("player.cmd");
            std::fs::write(&script, b"").unwrap();
            assert!(!valid(&script));
        }
    }
}
