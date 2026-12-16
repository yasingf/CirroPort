//! Offline release tool. Only detached signatures and the public key may be published.
#[cfg(windows)]
#[path = "../src/dpapi.rs"]
mod dpapi;
#[path = "../src/update/signature.rs"]
mod signature;

use base64::{engine::general_purpose::STANDARD, Engine};
use ring::signature::{UnparsedPublicKey, ED25519};
use std::{fs, path::PathBuf};

fn verify(
    public: &std::path::Path,
    path: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let key = STANDARD.decode(fs::read_to_string(public)?.trim())?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Invalid filename")?;
    let data = signature::message(name, fs::File::open(path)?)?;
    let sig = fs::read(path.with_file_name(format!("{name}.sig")))?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&data, &sig)
        .map_err(|_| "Verification failed")?;
    println!("Verified {name}.sig");
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let public = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/update.pub");
    let mut args = std::env::args_os().skip(1);
    let command = args
        .next()
        .ok_or("Use init, sign or verify <packages...>")?;
    if command == "verify" {
        let mut files = args.peekable();
        files.peek().ok_or("Pass the final MSI or ZIP file(s)")?;
        for file in files {
            verify(&public, &PathBuf::from(file))?;
        }
        return Ok(());
    }
    #[cfg(windows)]
    return sign(public, command, args);
    #[cfg(not(windows))]
    Err("Signing requires the Windows machine that holds the DPAPI key.".into())
}

#[cfg(windows)]
fn sign(
    public: PathBuf,
    command: std::ffi::OsString,
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<(), Box<dyn std::error::Error>> {
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::io::Write;

    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("No local profile")?)
        .join("CirroPort-Signing");
    let keyfile = dir.join("update-v1.dpapi");
    if command == "init" {
        if args.next().is_some() || public.exists() {
            return Err("A public key already exists. Refusing to replace it.".into());
        }
        if !keyfile.try_exists()? {
            fs::create_dir_all(&dir)?;
            let secret = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
                .map_err(|_| "Key generation failed")?;
            let encrypted = dpapi::transform(secret.as_ref(), true)?;
            let mut file = fs::File::create_new(&keyfile)?;
            file.write_all(&encrypted)?;
            file.sync_all()?;
        }
    } else if command != "sign" {
        return Err("Use init or sign <packages...>".into());
    }
    let secret = dpapi::transform(&fs::read(keyfile)?, false)?;
    let pair = Ed25519KeyPair::from_pkcs8(&secret).map_err(|_| "Invalid private key")?;
    let encoded = STANDARD.encode(pair.public_key().as_ref());
    if command == "init" {
        writeln!(fs::File::create_new(public)?, "{encoded}")?;
        println!("Public key initialized. The private key remains encrypted in the local profile.");
        return Ok(());
    }
    if fs::read_to_string(&public)?.trim() != encoded {
        return Err("Signing key does not match assets/update.pub".into());
    }
    let mut files = args.peekable();
    files.peek().ok_or("Pass the final MSI or ZIP file(s)")?;
    for file in files {
        let path = PathBuf::from(file);
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Invalid filename")?;
        let base = concat!("CirroPort-", env!("CARGO_PKG_VERSION"), "-");
        if !matches!(
            name.strip_prefix(base),
            Some(
                "windows-x64-setup.msi"
                    | "windows-x64-portable.zip"
                    | "macos-arm64.zip"
                    | "macos-x86_64.zip"
            )
        ) {
            return Err("Expected a release package matching the workspace version".into());
        }
        let data = signature::message(name, fs::File::open(&path)?)?;
        let sig = pair.sign(&data);
        fs::write(path.with_file_name(format!("{name}.sig")), sig.as_ref())?;
        verify(&public, &path)?;
    }
    Ok(())
}
