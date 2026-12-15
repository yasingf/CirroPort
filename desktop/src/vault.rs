//! Desktop-only login store. Never fall back to plaintext preferences.
use super::drives;
use cirroport_engine::auth::AccountsData;
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

// Only the Windows portable build uses this location. Resolve it from the
// executable once, never from the current directory or a caller's arguments.
pub const PORTABLE: bool = cfg!(all(windows, feature = "portable"));

pub fn portable_dir() -> Option<&'static Path> {
    static DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        if !PORTABLE {
            return None;
        }
        let exe = std::env::current_exe().ok()?;
        Some(exe.parent()?.join("Data"))
    })
    .as_deref()
}

pub fn root() -> PathBuf {
    if let Some(data) = portable_dir() {
        return data.to_path_buf();
    }
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| drives::home().join("AppData/Local"))
    } else if cfg!(target_os = "macos") {
        drives::home().join("Library/Application Support")
    } else {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| drives::home().join(".local/state"))
    };
    base.join("CirroPort")
}

/// One writer owns the vault and unfinished downloads for the whole process.
pub struct Profile {
    _guard: fs::File,
    directory: PathBuf,
}

impl Profile {
    pub fn open(directory: PathBuf) -> io::Result<Self> {
        if !directory.is_absolute() {
            return Err(io::Error::other("需要绝对路径"));
        }
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&directory)?;
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join("desktop.lock"))?;
        file.try_lock()?;
        Ok(Self {
            _guard: file,
            directory,
        })
    }

    pub fn load(&self) -> io::Result<AccountsData> {
        let Some(bytes) = platform::read(&self.directory)? else {
            return Ok(AccountsData::default());
        };
        let data: AccountsData = serde_json::from_slice(&bytes)?;
        let mut seen = std::collections::HashSet::new();
        if data
            .users
            .iter()
            .any(|u| u.uid == 0 || u.bduss.is_empty() || !seen.insert(u.uid))
        {
            return Err(io::Error::other("无效账号"));
        }
        Ok(data)
    }

    pub fn save(&self, accounts: &AccountsData) -> io::Result<()> {
        if accounts.users.is_empty() {
            return platform::remove(&self.directory);
        }
        let bytes = Zeroizing::new(serde_json::to_vec(accounts)?);
        platform::store(&self.directory, &bytes)
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };
    use zeroize::Zeroize;

    const FILE: &str = "accounts.dpapi";

    fn transform(bytes: &[u8], protect: bool) -> io::Result<Zeroizing<Vec<u8>>> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: bytes.len().try_into().map_err(io::Error::other)?,
            pbData: bytes.as_ptr().cast_mut(),
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        // Both APIs treat the input as read-only. The output is owned by
        // LocalAlloc. Deliberately omit CRYPTPROTECT_LOCAL_MACHINE.
        unsafe {
            let ok = if protect {
                CryptProtectData(
                    &input,
                    null(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    null_mut(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            };
            if ok == 0 || output.pbData.is_null() {
                return Err(io::Error::last_os_error());
            }
            let slice = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
            let result = Zeroizing::new(slice.to_vec());
            slice.zeroize();
            LocalFree(output.pbData.cast());
            Ok(result)
        }
    }
    pub(super) fn read(dir: &Path) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        match fs::read(dir.join(FILE)) {
            Ok(bytes) => transform(&bytes, false).map(Some),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    pub(super) fn store(dir: &Path, bytes: &[u8]) -> io::Result<()> {
        use std::io::Write;
        let tmp = dir.join(format!("accounts-{:016x}.tmp", rand::random::<u64>()));
        let mut file = fs::File::create_new(&tmp)?;
        file.write_all(&transform(bytes, true)?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(tmp, dir.join(FILE))
    }
    pub(super) fn remove(dir: &Path) -> io::Result<()> {
        match fs::remove_file(dir.join(FILE)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::ffi::c_void;
    unsafe extern "C" {
        fn cp_keychain_read(
            callback: extern "C" fn(*mut c_void, *const u8, usize),
            dst: *mut c_void,
        ) -> bool;
        fn cp_keychain_write(bytes: *const u8, len: usize) -> bool;
    }
    extern "C" fn copy(dst: *mut c_void, data: *const u8, len: usize) {
        if !dst.is_null() && !data.is_null() && len != 0 {
            // The C bridge only forwards the opaque pointer synchronously.
            unsafe {
                (*dst.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(data, len));
            }
        }
    }
    pub(super) fn read(_: &Path) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        let mut dst = Zeroizing::new(Vec::new());
        if !unsafe { cp_keychain_read(copy, std::ptr::from_mut(&mut *dst).cast()) } {
            return Err(io::Error::other("无法访问钥匙串"));
        }
        Ok((!dst.is_empty()).then_some(dst))
    }
    pub(super) fn store(_: &Path, bytes: &[u8]) -> io::Result<()> {
        if unsafe { cp_keychain_write(bytes.as_ptr(), bytes.len()) } {
            Ok(())
        } else {
            Err(io::Error::other("无法更新钥匙串"))
        }
    }
    pub(super) fn remove(dir: &Path) -> io::Result<()> {
        store(dir, &[])
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::*;
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    fn command(action: &str) -> Command {
        let mut cmd = Command::new("/usr/bin/secret-tool");
        cmd.arg(action);
        if action == "store" {
            cmd.arg("--label=CirroPort");
        }
        cmd.args([
            "application",
            "io.github.yasingf.CirroPort",
            "service",
            "baidu",
        ])
        .stderr(Stdio::null());
        cmd
    }
    pub(super) fn read(_: &Path) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        let result = command("lookup").output()?;
        Ok(result
            .status
            .success()
            .then(|| Zeroizing::new(result.stdout)))
    }
    pub(super) fn store(_: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut child = command("store").stdin(Stdio::piped()).spawn()?;
        let sent = child.stdin.take().unwrap().write_all(bytes);
        let status = child.wait()?;
        sent?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other("无法保存登录"))
        }
    }
    pub(super) fn remove(_: &Path) -> io::Result<()> {
        if command("clear").status()?.success() {
            Ok(())
        } else {
            Err(io::Error::other("无法移除登录"))
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use cirroport_baidu::UserAuth;

    #[test]
    fn portable_mode_is_executable_relative_and_opt_in() {
        let expected = std::env::current_exe().unwrap().with_file_name("Data");
        if cfg!(feature = "portable") {
            assert_eq!(root(), expected);
        } else {
            assert!(portable_dir().is_none());
            assert_ne!(root(), expected);
        }
    }

    #[test]
    fn encrypted_multi_account_reopen_tamper_and_logout() {
        let dir = tempfile::tempdir().unwrap();
        let open = || Profile::open(dir.path().to_owned());
        let vault = open().unwrap();
        assert!(open().is_err());
        let token = "example-only-credential";
        let mut data = AccountsData {
            active_uid: Some(42),
            users: vec![
                UserAuth::new(7, "七".into(), token.into()),
                UserAuth::new(42, "云".into(), token.into()),
            ],
        };
        vault.save(&data).unwrap();
        drop(vault);
        let vault = open().unwrap();
        let saved = vault.load().unwrap();
        assert_eq!(saved.active_uid, Some(42));
        assert_eq!(saved.users[1].bduss, token);
        let file = dir.path().join("accounts.dpapi");
        let mut raw = fs::read(&file).unwrap();
        assert!(!raw
            .windows(token.len())
            .any(|bytes| bytes == token.as_bytes()));
        raw[0] ^= 1;
        fs::write(&file, raw).unwrap();
        assert!(vault.load().is_err());
        data.users.pop();
        data.active_uid = Some(7);
        vault.save(&data).unwrap();
        assert_eq!(vault.load().unwrap().users.len(), 1);
        vault.save(&AccountsData::default()).unwrap();
        assert!(!file.exists());
        assert!(vault.load().unwrap().users.is_empty());
    }
}
