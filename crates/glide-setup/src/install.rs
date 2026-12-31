use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{System::Com::*, UI::Shell::*},
    core::{GUID, HSTRING, Interface},
};
use windows_registry::{CURRENT_USER, Transaction};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const EXE: &str = "Plexa.Glide.exe";
const SETUP: &str = "Plexa.Glide.Setup.exe";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PlexaGlide";
const SHORTCUT: &str = "Plexa Glide.lnk";
#[cfg(packaged)]
const DATA: (&[u8], &[u8]) = (
    include_bytes!(env!("GLIDE_APP")),
    include_bytes!(env!("GLIDE_NOTICES")),
);
#[cfg(not(packaged))]
const DATA: (&[u8], &[u8]) = (&[], &[]);

#[derive(Clone)]
pub struct Layout {
    pub root: PathBuf,
    menu: PathBuf,
    desktop: PathBuf,
    key: String,
    run: String,
}
fn folder(id: &GUID) -> Result<PathBuf> {
    // The shell allocates the result with the COM allocator.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let name = p.to_string();
        CoTaskMemFree(Some(p.0.cast()));
        Ok(name?.into())
    }
}
fn link() -> Result<IShellLinkW> {
    // Called only inside the worker thread's COM apartment.
    Ok(unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? })
}
fn target(path: &Path) -> Result<PathBuf> {
    let l = link()?;
    let mut buf = [0u16; 32768];
    unsafe {
        l.cast::<IPersistFile>()?
            .Load(&HSTRING::from(path), STGM_READ)?;
        l.GetPath(&mut buf, std::ptr::null_mut(), 0)?;
    }
    let end = buf.iter().position(|v| *v == 0).unwrap_or(buf.len());
    Ok(String::from_utf16(&buf[..end])?.into())
}
fn shortcut(path: &Path, exe: &Path) -> Result<()> {
    let l = link()?;
    unsafe {
        l.SetPath(&HSTRING::from(exe))?;
        l.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap()))?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(path), true)?;
    }
    Ok(())
}

// Keep the previous files beside their originals until registration succeeds.
#[derive(Default)]
struct Changes(Vec<(PathBuf, Option<PathBuf>)>);
impl Changes {
    fn take(&mut self, path: &Path) -> Result<()> {
        let old = if path.try_exists()? {
            if !fs::symlink_metadata(path)?.is_file() {
                return Err("Expected a regular application file.".into());
            }
            let backup = path.with_extension(format!(
                "{}.{}.old",
                path.extension().unwrap().to_string_lossy(),
                std::process::id()
            ));
            if backup.try_exists()? {
                return Err("A previous setup backup is still present.".into());
            }
            fs::rename(path, &backup)?;
            Some(backup)
        } else {
            None
        };
        self.0.push((path.to_owned(), old));
        Ok(())
    }
    fn put(&mut self, path: &Path, bytes: &[u8]) -> Result<()> {
        self.take(path)?;
        let mut f = fs::File::create_new(path)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        Ok(())
    }
    fn commit(mut self) {
        for (_, old) in self.0.drain(..) {
            if let Some(old) = old {
                let _ = fs::remove_file(old);
            }
        }
    }
}
impl Drop for Changes {
    fn drop(&mut self) {
        for (path, old) in self.0.drain(..).rev() {
            let _ = fs::remove_file(&path);
            if let Some(old) = old {
                let _ = fs::rename(old, path);
            }
        }
    }
}

impl Layout {
    pub fn user() -> Result<Self> {
        Ok(Self {
            root: folder(&FOLDERID_LocalAppData)?.join(r"Programs\Plexa Glide"),
            menu: folder(&FOLDERID_Programs)?.join(SHORTCUT),
            desktop: folder(&FOLDERID_Desktop)?.join(SHORTCUT),
            key: KEY.into(),
            run: RUN.into(),
        })
    }
    pub fn exe(&self) -> PathBuf {
        self.root.join(EXE)
    }
    pub fn installed(&self) -> bool {
        CURRENT_USER
            .open(&self.key)
            .and_then(|k| k.get_string("InstallLocation"))
            .is_ok_and(|s| Path::new(&s) == self.root)
    }
    pub fn has_desktop(&self) -> bool {
        self.installed() && self.desktop.is_file()
    }
    pub fn apply(&self, remove: bool, desktop: bool) -> std::result::Result<(), String> {
        if !remove && !DATA.0.starts_with(b"MZ") {
            return Err("Build Setup using scripts/release.ps1 to include the application.".into());
        }
        // A dedicated worker initializes and releases its own COM apartment.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .map_err(|e| e.to_string())?;
        }
        let result = self.change(remove, desktop, DATA);
        unsafe {
            CoUninitialize();
        }
        result.map_err(|e| e.to_string())
    }
    fn change(&self, remove: bool, desktop: bool, data: (&[u8], &[u8])) -> Result<()> {
        let known = self.installed();
        let exe = self.exe();
        let setup = self.root.join(SETUP);
        let notices = self.root.join("Notices.txt");
        if !known
            && (remove
                || CURRENT_USER.open(&self.key).is_ok()
                || [&exe, &setup, &notices].iter().any(|p| p.exists()))
        {
            return Err("The destination is in use or the installation record is missing.".into());
        }
        fs::create_dir_all(&self.root)?;
        if self.root.exists() && fs::symlink_metadata(&self.root)?.is_symlink() {
            return Err("Choose a regular installation directory.".into());
        }
        // The exclusive handle prevents two concurrent setup operations.
        use std::os::windows::fs::OpenOptionsExt;
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .create_new(true)
            .custom_flags(windows::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE.0)
            .open(self.root.join(".setup.lock"))?;
        if exe.exists() && fs::OpenOptions::new().write(true).open(&exe).is_err() {
            return Err("Exit Plexa Glide from the system tray and try again.".into());
        }
        let mut files = Changes::default();
        if !remove {
            files.put(&exe, data.0)?;
            files.put(&notices, data.1)?;
            files.put(&setup, &fs::read(env::current_exe()?)?)?;
        }
        for (path, wanted) in [(&self.menu, !remove), (&self.desktop, desktop && !remove)] {
            if path.try_exists()? && target(path).ok().as_ref() != Some(&exe) {
                if wanted {
                    return Err(
                        format!("A different shortcut already uses {}.", path.display()).into(),
                    );
                }
                continue;
            }
            if wanted || path.exists() {
                files.take(path)?;
            }
            if wanted {
                shortcut(path, &exe)?;
            }
        }
        if remove {
            files.take(&exe)?;
            files.take(&notices)?;
            let running = env::current_exe()?;
            let active = setup.exists() && running.canonicalize()? == setup.canonicalize()?;
            if active {
                // A running Windows executable cannot be unlinked in place.
                let temp = env::temp_dir().join(format!(
                    "Plexa-Glide-removed-{}-{}.tmp",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_nanos()
                ));
                fs::rename(&setup, &temp)?;
                files.0.push((setup, Some(temp)));
            } else {
                files.take(&setup)?;
            }
            let command = format!("\"{}\" --autostart", exe.display());
            if let Ok(run) = CURRENT_USER.open(&self.run)
                && run.get_string("PlexaGlide").as_deref() == Ok(command.as_str())
            {
                CURRENT_USER
                    .options()
                    .write()
                    .open(&self.run)?
                    .remove_value("PlexaGlide")?;
            }
            CURRENT_USER.remove_tree(&self.key)?;
        } else {
            let tx = Transaction::new()?;
            let k = CURRENT_USER
                .options()
                .read()
                .write()
                .create()
                .transaction(&tx)
                .open(&self.key)?;
            k.set_string("DisplayName", "Plexa Glide")?;
            k.set_string("DisplayVersion", env!("CARGO_PKG_VERSION"))?;
            k.set_string("Publisher", "Plexa")?;
            k.set_string("InstallLocation", self.root.to_string_lossy())?;
            k.set_string("DisplayIcon", exe.to_string_lossy())?;
            k.set_string(
                "UninstallString",
                format!("\"{}\" --uninstall", setup.display()),
            )?;
            k.set_u32(
                "EstimatedSize",
                ((fs::metadata(&setup)?.len() + data.0.len() as u64 + data.1.len() as u64) / 1024)
                    as u32,
            )?;
            k.set_u32("NoModify", 1)?;
            k.set_u32("NoRepair", 1)?;
            drop(k);
            tx.commit()?;
        }
        files.commit();
        drop(lock);
        if remove {
            let _ = fs::remove_dir(&self.root);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
