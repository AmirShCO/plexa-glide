use super::*;

fn isolated(name: &str) -> Result<Layout> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? }
    let id = format!(
        "GlideSetupTest-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    );
    let base = env::temp_dir().join(&id);
    fs::create_dir(&base)?;
    Ok(Layout {
        root: base.join("Glide تست"),
        menu: base.join("Menu.lnk"),
        desktop: base.join("Desktop.lnk"),
        key: format!(r"Software\{id}"),
        run: format!(r"Software\{id}-Run"),
    })
}
fn clean(l: &Layout) -> Result<()> {
    fs::remove_dir(l.root.parent().unwrap())?;
    unsafe {
        CoUninitialize();
    }
    Ok(())
}
#[test]
fn install_repair_and_remove_preserve_unrelated_files() -> Result<()> {
    let l = isolated("cycle")?;
    l.change(false, true, (b"first", b"license"))?;
    assert_eq!(target(&l.desktop)?, l.exe());
    assert_eq!(target(&l.menu)?, l.exe());
    assert_eq!(
        CURRENT_USER.open(&l.key)?.get_string("UninstallString")?,
        format!(
            "\"{}\" --uninstall",
            l.root.join("Plexa.Glide.Setup.exe").display()
        )
    );
    l.change(false, false, (b"update", b"new notices"))?;
    assert_eq!(fs::read(l.exe())?, b"update");
    assert!(!l.desktop.exists());
    fs::write(l.root.join("mine"), b"keep")?;
    CURRENT_USER
        .create(&l.run)?
        .set_string("PlexaGlide", "portable")?;
    l.change(true, false, (&[], &[]))?;
    assert!(!l.installed() && !l.exe().exists() && !l.menu.exists());
    assert_eq!(
        CURRENT_USER.open(&l.run)?.get_string("PlexaGlide")?,
        "portable"
    );
    CURRENT_USER.remove_tree(&l.run)?;
    assert_eq!(fs::read(l.root.join("mine"))?, b"keep");
    fs::remove_file(l.root.join("mine"))?;
    fs::remove_dir(&l.root)?;
    clean(&l)
}
#[test]
fn failed_shortcut_restores_previous_version() -> Result<()> {
    let l = isolated("rollback")?;
    l.change(false, false, (b"initial", b"license"))?;
    fs::write(&l.desktop, b"unrelated")?;
    assert!(l.change(false, true, (b"update", b"other")).is_err());
    assert_eq!(fs::read(l.exe())?, b"initial");
    assert_eq!(target(&l.menu)?, l.exe());
    l.change(true, false, (&[], &[]))?;
    assert_eq!(fs::read(&l.desktop)?, b"unrelated");
    fs::remove_file(&l.desktop)?;
    clean(&l)
}
#[test]
fn removal_cleans_registration_if_folder_already_deleted() -> Result<()> {
    let l = isolated("missing")?;
    CURRENT_USER
        .create(&l.key)?
        .set_string("InstallLocation", l.root.to_string_lossy())?;
    l.change(true, false, (&[], &[]))?;
    assert!(!l.installed());
    assert!(!l.root.exists());
    clean(&l)
}
#[test]
fn remove_from_installed_executable() -> Result<()> {
    let me = env::current_exe()?;
    if me.file_name().unwrap() == "Plexa.Glide.Setup.exe" {
        let root = me.parent().unwrap();
        let base = root.parent().unwrap();
        let id = base.file_name().unwrap().to_str().unwrap();
        assert_eq!(base.parent(), Some(env::temp_dir().as_path()));
        assert!(id.starts_with("GlideSetupTest-self-"));
        let layout = Layout {
            root: root.into(),
            menu: base.join("Menu.lnk"),
            desktop: base.join("Desktop.lnk"),
            key: format!(r"Software\{id}"),
            run: format!(r"Software\{id}-Run"),
        };
        layout.apply(true, false)?;
        return Ok(());
    }
    let l = isolated("self")?;
    l.change(false, true, (b"first", b"license"))?;
    CURRENT_USER.create(&l.run)?.set_string(
        "PlexaGlide",
        format!("\"{}\" --autostart", l.exe().display()),
    )?;
    let status = std::process::Command::new(l.root.join("Plexa.Glide.Setup.exe"))
        .args([
            "--exact",
            "install::tests::remove_from_installed_executable",
            "--nocapture",
        ])
        .status()?;
    assert!(status.success());
    assert!(!l.root.exists());
    assert!(!l.installed());
    assert!(CURRENT_USER.open(&l.run)?.get_string("PlexaGlide").is_err());
    CURRENT_USER.remove_tree(&l.run)?;
    clean(&l)
}
