//! Read Windows installation records as paths only. Never run a registered
//! command line or use an uninstaller as a video player.
use super::KNOWN;
use std::path::{Component, Path, PathBuf, Prefix};
use winreg::{
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY},
    RegKey,
};

const BASE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion";

pub(super) fn matches_program(path: &Path, relative: &str) -> bool {
    path.file_name()
        .zip(Path::new(relative).file_name())
        .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
}

fn local_path(value: &str) -> Option<PathBuf> {
    let value = value.trim();
    let value = value
        .rsplit_once(',')
        .filter(|(_, n)| n.trim().parse::<i32>().is_ok())
        .map_or(value, |(path, _)| path.trim());
    let value = value
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(value);
    let path = Path::new(value);
    if value.contains('"')
        || !path.is_absolute()
        || !matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        || path.components().any(|c| c == Component::ParentDir)
    {
        return None;
    }
    Some(path.to_owned())
}

fn matches_name(display: &str, player: &str) -> bool {
    let display = display.trim();
    display
        .get(..player.len())
        .is_some_and(|n| n.eq_ignore_ascii_case(player))
        && display[player.len()..]
            .chars()
            .next()
            .is_none_or(|c| c.is_whitespace() || c == '(')
}

fn value(key: &RegKey, name: &str) -> Option<PathBuf> {
    local_path(&key.get_value::<String, _>(name).ok()?)
}

pub(super) fn installed() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let Ok(base) = RegKey::predef(hive).open_subkey_with_flags(BASE, KEY_READ | view)
            else {
                continue;
            };
            for (_, relative) in KNOWN {
                let Some(exe) = Path::new(relative).file_name() else {
                    continue;
                };
                let app = Path::new("App Paths").join(exe);
                if let Ok(key) = base.open_subkey_with_flags(app, KEY_READ | view) {
                    if let Some(path) = value(&key, "").filter(|p| matches_program(p, relative)) {
                        paths.push(path);
                    }
                }
            }
            // The mpv.net installer registers its directory and icon but no App Paths entry.
            let Ok(apps) = base.open_subkey_with_flags("Uninstall", KEY_READ | view) else {
                continue;
            };
            for id in apps.enum_keys().flatten() {
                let Ok(key) = apps.open_subkey_with_flags(id, KEY_READ | view) else {
                    continue;
                };
                let Ok(display) = key.get_value::<String, _>("DisplayName") else {
                    continue;
                };
                for (name, relative) in KNOWN {
                    if !matches_name(&display, name) {
                        continue;
                    }
                    if let Some(dir) = value(&key, "InstallLocation") {
                        if let Some(exe) = Path::new(relative).file_name() {
                            paths.push(dir.join(exe));
                        }
                    }
                    if let Some(path) =
                        value(&key, "DisplayIcon").filter(|p| matches_program(p, relative))
                    {
                        paths.push(path);
                    }
                }
            }
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_default_drive_and_installer_icon() {
        assert!(matches_name("mpv.net version 7.1.2.0", "mpv.net"));
        assert!(!matches_name("mpv.net version 7.1.2.0", "mpv"));
        let file = local_path(r#""E:\Program Files\mpv.net\mpvnet.exe",0"#).unwrap();
        assert!(matches_program(&file, r"mpv.net\mpvnet.exe"));
        assert!(!matches_program(&file, r"mpv\mpv.exe"));
        assert_eq!(
            file,
            local_path(r"E:\Program Files\mpv.net\")
                .unwrap()
                .join("mpvnet.exe")
        );
        assert!(local_path(r"\\shared\apps\mpvnet.exe").is_none());
        assert!(local_path(r"relative\mpvnet.exe").is_none());
        assert!(local_path(r#""D:\mpvnet.exe" --flag"#).is_none());
        assert!(!matches_program(
            Path::new(r"D:\mpvnet.exe --flag"),
            r"mpv.net\mpvnet.exe"
        ));
    }
}
