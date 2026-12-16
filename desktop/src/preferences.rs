use super::*;
use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    auto_update: bool,
    palette: i32,
    appearance: i32,
    material: i32,
    network: i32,
    conflict: i32,
    interval: i32,
    switches: [bool; 9],
    // Keep the original four-element array readable by older desktop builds.
    steps: [i32; 4],
    retention_days: i32,
    ignore_rules: String,
    path: String,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            auto_update: true,
            palette: 0,
            appearance: 2,
            material: 0,
            network: 0,
            conflict: 0,
            interval: 1,
            switches: [false, true, true, true, false, true, true, true, true],
            steps: [4, 16, 3, 3],
            retention_days: 30,
            ignore_rules: ".git, target, *.tmp".into(),
            path: drives::home()
                .join("Downloads")
                .to_string_lossy()
                .into_owned(),
        }
    }
}
fn file() -> PathBuf {
    if let Some(data) = vault::portable_dir() {
        return data.join("preferences.json");
    }
    let dir = if cfg!(target_os = "macos") {
        drives::home().join("Library/Application Support")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(drives::home)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| drives::home().join(".config"))
    };
    dir.join("CirroPort/preferences.json")
}
fn apply(w: &Shell, p: Preferences) {
    let t = w.global::<CirroTheme>();
    let ui = w.global::<Ui>();
    ui.set_auto_update(p.auto_update);
    t.set_appearance(p.appearance.clamp(0, 2));
    t.set_material(p.material.clamp(0, 1));
    t.set_palette_index(p.palette.clamp(0, 3));
    ui.set_path(p.path.into());
    ui.set_conflict(p.conflict.clamp(0, 2));
    ui.set_interval(p.interval.clamp(0, 3));
    ui.set_network(p.network.clamp(0, 2));
    ui.set_switches(Rc::new(VecModel::from(p.switches.to_vec())).into());
    ui.set_ignore_rules(p.ignore_rules.into());
    let mut steps = p
        .steps
        .iter()
        .enumerate()
        .map(|(i, n)| clamp(i, *n))
        .collect::<Vec<_>>();
    steps.push(clamp(4, p.retention_days));
    ui.set_steps(Rc::new(VecModel::from(steps)).into());
}
pub fn clamp(i: usize, n: i32) -> i32 {
    n.clamp([1, 1, 1, 0, 1][i], [16, 64, 60, 10, 9999][i])
}
fn rules(raw: &str) -> String {
    let mut seen = HashSet::new();
    raw.split([',', '，', '\n'])
        .map(str::trim)
        .filter(|part| !part.is_empty() && seen.insert(*part))
        .collect::<Vec<_>>()
        .join(", ")
}
pub fn load(w: &Shell) {
    let p = fs::read(file())
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .unwrap_or_default();
    apply(w, p)
}
pub fn reset(w: &Shell) {
    let mut p = Preferences::default();
    if w.global::<Ui>().get_demo() {
        p.path = if w.global::<CirroTheme>().get_mac() {
            "~/Downloads"
        } else {
            "D:\\Downloads"
        }
        .into();
    }
    apply(w, p);
}
pub fn save(w: &Shell) -> std::io::Result<()> {
    let ui = w.global::<Ui>();
    let t = w.global::<CirroTheme>();
    let prefs = Preferences {
        auto_update: ui.get_auto_update(),
        palette: t.get_palette_index(),
        appearance: t.get_appearance(),
        material: t.get_material(),
        network: ui.get_network(),
        conflict: ui.get_conflict(),
        interval: ui.get_interval(),
        path: ui.get_path().to_string(),
        switches: std::array::from_fn(|i| ui.get_switches().row_data(i).unwrap_or(false)),
        steps: std::array::from_fn(|i| ui.get_steps().row_data(i).unwrap_or(1)),
        retention_days: clamp(4, ui.get_steps().row_data(4).unwrap_or(30)),
        ignore_rules: rules(&ui.get_ignore_rules()),
    };
    write(&prefs)?;
    ui.set_ignore_rules(prefs.ignore_rules.into());
    Ok(())
}

fn write(prefs: &Preferences) -> std::io::Result<()> {
    let dest = file();
    fs::create_dir_all(dest.parent().unwrap())?;
    let tmp = dest.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(prefs)?)?;
    fs::rename(tmp, dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn portable_preferences_follow_profile() {
        let expected = std::env::current_exe()
            .unwrap()
            .with_file_name("Data")
            .join("preferences.json");
        assert_eq!(file() == expected, cfg!(feature = "portable"));
    }

    #[test]
    fn legacy_playback_preference_is_ignored_on_upgrade() {
        let prefs: Preferences = serde_json::from_str(
            r#"{"path":"D:/Downloads","player":"E:/Apps/legacy.exe","palette":3,"steps":[3,8,2,1]}"#
        ).unwrap();
        assert_eq!(prefs.palette, 3);
        assert_eq!(prefs.path, "D:/Downloads");
        assert_eq!(prefs.steps, [3, 8, 2, 1]);
        assert!(serde_json::to_value(&prefs)
            .unwrap()
            .get("player")
            .is_none());
    }
    #[test]
    fn old_preferences_and_backup_rules_round_trip() {
        let mut prefs: Preferences =
            serde_json::from_str(r#"{"steps":[2,8,5,1],"palette":2,"path":"D:/Files"}"#).unwrap();
        assert_eq!(prefs.retention_days, 30);
        assert!(prefs.auto_update);
        prefs.auto_update = false;
        assert_eq!(prefs.steps, [2, 8, 5, 1]);
        prefs.retention_days = 45;
        prefs.ignore_rules = rules(" .git， *.tmp, .git, 备份 文件, , ");
        let serialized = serde_json::to_vec(&prefs).unwrap();
        let saved: Preferences = serde_json::from_slice(&serialized).unwrap();
        assert_eq!(saved.ignore_rules, ".git, *.tmp, 备份 文件");
        assert_eq!(saved.retention_days, 45);
        assert!(!saved.auto_update);
        assert_eq!(saved.palette, 2);
        assert_eq!(saved.path, "D:/Files");
        assert_eq!(clamp(4, 0), 1);
        assert_eq!(rules(""), "");
    }
}
