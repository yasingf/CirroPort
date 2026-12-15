use serde_json::Value;
use std::{collections::HashMap, env, fs, path::PathBuf};

fn main() {
    for asset in [
        "assets/design-tokens.json",
        "assets/cirroport.ico",
        "ui/theme.slint.in",
    ] {
        println!("cargo:rerun-if-changed={asset}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // Reuse the approved ICO's largest PNG at runtime. The largest in-app use
    // is 78 logical pixels, so this retains a sharp image even at 3x DPI.
    let ico = include_bytes!("assets/cirroport.ico");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let entry = ico[6..]
        .as_chunks::<16>()
        .0
        .iter()
        .take(count)
        .find(|e| e[0] == 0 && e[1] == 0)
        .expect("256px icon");
    let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
    let start = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
    let mark = &ico[start..start + len];
    assert!(mark.starts_with(b"\x89PNG"));
    fs::write(out.join("mark.png"), mark).unwrap();
    let theme = out.join("theme.slint");
    fs::write(&theme, theme_source()).unwrap();
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(HashMap::from([("theme".to_string(), theme)]))
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/shell.slint", config).expect("compile desktop UI");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() == "macos" {
        println!("cargo:rerun-if-changed=src/platform/glass.m");
        println!("cargo:rerun-if-changed=src/reader/pdf/quartz.m");
        println!("cargo:rustc-link-lib=framework=CoreGraphics");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
        cc::Build::new()
            .file("src/reader/pdf/quartz.m")
            .file("src/platform/glass.m")
            .flag("-fobjc-arc")
            .compile("cirro_glass");
        println!("cargo:rustc-link-lib=framework=Security");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=QuartzCore");
    }
    if env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows" {
        // Keep the filename passed to windres independent of the repository's Unicode path.
        let icon = out.join("cirroport.ico");
        fs::copy("assets/cirroport.ico", &icon).unwrap();
        let mut rc = winresource::WindowsResource::new();
        rc.set_icon(icon.to_str().unwrap())
            .set("ProductName", "CirroPort")
            .set("FileDescription", "CirroPort")
            .set("OriginalFilename", "CirroPort.exe");
        if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "gnu" {
            rc.set_windres_path("windres").set_ar_path("ar");
        }
        rc.compile().expect("embed Windows application icon");
    }
}

// The final handoff specifies these three primary swatches explicitly. All other
// values come from the supplied tokens. Missing dark neutrals inherit from Haiqing.
fn theme_source() -> String {
    let json: Value = serde_json::from_str(include_str!("assets/design-tokens.json")).unwrap();
    let palettes = &json["themes"]["palettes"];
    let mut generated = String::new();
    for (key, name) in [
        ("textPrimary", "ink"),
        ("textSecondary", "secondary"),
        ("textAux", "aux"),
        ("primary", "primary"),
        ("primaryDeep", "deep"),
        ("accent", "accent"),
        ("accentBright", "bright"),
        ("accentGlass", "action"),
        ("primarySoft", "folder"),
        ("accentSoft", "soft"),
        ("accentBorder", "rim"),
        ("bgBase", "base"),
    ] {
        let mut values = Vec::new();
        for (i, key_id) in ["haiqing", "songlv", "lanlan", "taoyou"].iter().enumerate() {
            let pick = |mode: &str| {
                let colors = &palettes[*key_id][mode];
                if key == "accent" && mode == "light" && i > 0 {
                    return ["#1F6B52", "#2D5D9B", "#B45334"][i - 1].to_string();
                }
                if let Some(v) = colors[key].as_str() {
                    return v.to_owned();
                }
                match key {
                    "primarySoft" => {
                        format!("{}.with-alpha(0.22)", colors["primary"].as_str().unwrap())
                    }
                    "accentBorder" => format!(
                        "{}.with-alpha(0.30)",
                        colors["accentBright"].as_str().unwrap()
                    ),
                    "bgBase" => "#16252b".to_string(),
                    _ => palettes["haiqing"][mode][key].as_str().unwrap().to_owned(),
                }
            };
            if key == "accent" {
                generated.push_str(&format!(
                    "out property <color> swatch{i}: dark ? {} : {};\n",
                    pick("dark"),
                    pick("light")
                ));
            }
            values.push(format!("(dark ? {} : {})", pick("dark"), pick("light")));
        }
        generated.push_str(&format!("out property <color> {name}: palette-index == 1 ? {} : palette-index == 2 ? {} : palette-index == 3 ? {} : {};\n",values[1],values[2],values[3],values[0]));
    }
    include_str!("ui/theme.slint.in").replace("// GENERATED_COLORS", &generated)
}
