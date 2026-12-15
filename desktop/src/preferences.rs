use super::*;
use serde::{Deserialize, Serialize};
use std::fs;

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    palette: i32,
    appearance: i32,
    material: i32,
    network: i32,
    conflict: i32,
    interval: i32,
    switches: [bool; 9],
    steps: [i32; 4],
    path: String,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            palette: 0,
            appearance: 2,
            material: 0,
            network: 0,
            conflict: 0,
            interval: 1,
            switches: [false, true, true, true, false, true, true, true, true],
            steps: [4, 16, 3, 3],
            path: drives::home()
                .join("Downloads")
                .to_string_lossy()
                .into_owned(),
        }
    }
}
fn file() -> PathBuf {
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
    t.set_appearance(p.appearance.clamp(0, 2));
    t.set_material(p.material.clamp(0, 1));
    t.set_palette_index(p.palette.clamp(0, 3));
    ui.set_path(p.path.into());
    ui.set_conflict(p.conflict.clamp(0, 2));
    ui.set_interval(p.interval.clamp(0, 3));
    ui.set_network(p.network.clamp(0, 2));
    ui.set_switches(Rc::new(VecModel::from(p.switches.to_vec())).into());
    let steps = p
        .steps
        .iter()
        .enumerate()
        .map(|(i, n)| clamp(i, *n))
        .collect::<Vec<_>>();
    ui.set_steps(Rc::new(VecModel::from(steps)).into());
}
pub fn clamp(i: usize, n: i32) -> i32 {
    n.clamp([1, 1, 1, 0][i], [16, 64, 60, 10][i])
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
        palette: t.get_palette_index(),
        appearance: t.get_appearance(),
        material: t.get_material(),
        network: ui.get_network(),
        conflict: ui.get_conflict(),
        interval: ui.get_interval(),
        path: ui.get_path().to_string(),
        switches: std::array::from_fn(|i| ui.get_switches().row_data(i).unwrap_or(false)),
        steps: std::array::from_fn(|i| ui.get_steps().row_data(i).unwrap_or(1)),
    };
    let dest = file();
    fs::create_dir_all(dest.parent().unwrap())?;
    let tmp = dest.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(&prefs)?)?;
    fs::rename(tmp, dest)
}
