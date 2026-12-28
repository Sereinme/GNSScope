//! Installation only receives a fully downloaded, authenticated package.
use super::*;
#[cfg(target_os = "macos")]
use std::process::Stdio;
use tempfile::TempDir;

pub struct Staged {
    directory: TempDir,
    file: PathBuf,
    #[cfg(target_os = "macos")]
    current: PathBuf,
    #[cfg(not(target_os = "macos"))]
    asset: Asset,
}

#[cfg(target_os = "macos")]
fn run(cmd: &mut Command) -> io::Result<()> {
    if cmd.status()?.success() {
        Ok(())
    } else {
        Err(io::Error::other("System tool failed"))
    }
}

#[cfg(target_os = "macos")]
pub(super) fn unpack(file: &Path, mount: &Path, target: &Path, tag: &str) -> io::Result<()> {
    fs::create_dir(mount)?;
    run(Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-readonly",
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(mount)
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null()))?;
    let copied = run(Command::new("/usr/bin/ditto")
        .arg(mount.join("GNSScope.app"))
        .arg(target));
    let detached = run(Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(mount)
        .stdout(Stdio::null()));
    copied?;
    detached?;
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(target))?;
    check_bundle(target, Some(tag))
}

#[cfg(target_os = "macos")]
fn check_bundle(target: &Path, tag: Option<&str>) -> io::Result<()> {
    let fields = [
        ("CFBundleIdentifier", "org.gnsscope.workbench"),
        ("CFBundleExecutable", "GNSScope"),
    ];
    for (key, expected) in fields
        .into_iter()
        .chain(tag.map(|v| ("CFBundleShortVersionString", v.trim_start_matches('v'))))
    {
        let field = Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(target.join("Contents/Info.plist"))
            .output()?;
        if !field.status.success() || String::from_utf8_lossy(&field.stdout).trim() != expected {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    if !target.join("Contents/MacOS/GNSScope").is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn current_bundle() -> io::Result<PathBuf> {
    let exe = env::current_exe()?.canonicalize()?;
    application_at(&exe)
}

#[cfg(target_os = "macos")]
fn application_at(exe: &Path) -> io::Result<PathBuf> {
    let app = exe.ancestors().nth(3).ok_or(io::ErrorKind::Unsupported)?;
    if !exe.ends_with("Contents/MacOS/GNSScope")
        || exe.starts_with("/Volumes")
        || app.extension().is_none_or(|ext| ext != "app")
        || app
            .components()
            .any(|part| part.as_os_str() == "AppTranslocation")
    {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(app.to_owned())
}

pub(super) fn supported() -> bool {
    #[cfg(target_os = "macos")]
    return current_bundle().is_ok();
    #[cfg(target_os = "linux")]
    return Path::new("/usr/bin/xdg-open").is_file();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    cfg!(windows)
}

#[cfg(target_os = "macos")]
pub(super) fn stage(dir: TempDir, file: PathBuf, offer: &Offer) -> io::Result<Staged> {
    stage_at(dir, file, offer, current_bundle()?)
}

#[cfg(target_os = "macos")]
fn stage_at(dir: TempDir, file: PathBuf, offer: &Offer, current: PathBuf) -> io::Result<Staged> {
    check_bundle(&current, None)?;
    // Stage beside the installed application so the final exchange is atomic.
    let directory = staging_directory(current.parent().unwrap())?;
    let target = directory.path().join("GNSScope.app");
    unpack(&file, &dir.path().join("mount"), &target, &offer.tag)?;
    Ok(Staged {
        directory,
        file: target,
        current,
    })
}

#[cfg(target_os = "macos")]
#[derive(Debug, PartialEq)]
enum Launch {
    Ready,
    Unconfirmed,
}

#[cfg(target_os = "macos")]
fn launch_bundle(app: &Path, ready_dir: &Path) -> io::Result<Launch> {
    // Launch the bundle executable directly so we can distinguish an early
    // crash from a successful handoff. The child inherits the library override.
    let mut child = Command::new(app.join("Contents/MacOS/GNSScope"))
        .env_remove(INSTALL_FAILED)
        .env("RUNE_READY_DIR", ready_dir)
        .spawn()?;
    wait_for_launch(&mut child, ready_dir, Duration::from_secs(30))
}

#[cfg(target_os = "macos")]
fn wait_for_launch(
    child: &mut std::process::Child,
    ready_dir: &Path,
    timeout: Duration,
) -> io::Result<Launch> {
    let ready = ready_dir.join(format!("org.gnsscope.workbench.{}", child.id()));
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => {
                return Err(io::Error::other("Updated app exited during launch"));
            }
            Ok(None) if ready.is_file() => return Ok(Launch::Ready),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(50)),
            // A quick clean quit can remove the readiness file before we see it.
            // Keep the backup in that case and while the child might still run.
            _ => return Ok(Launch::Unconfirmed),
        }
    }
}

#[cfg(target_os = "macos")]
impl Staged {
    pub(super) fn install(self) -> io::Result<()> {
        run(Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&self.file))?;
        let ready = self.directory.path().join("ready");
        self.exchange_and_launch(|app| launch_bundle(app, &ready))
    }

    fn exchange_and_launch(
        self,
        launch: impl FnOnce(&Path) -> io::Result<Launch>,
    ) -> io::Result<()> {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        let exchange = || renameat_with(CWD, &self.file, CWD, &self.current, RenameFlags::EXCHANGE);
        exchange()?;
        match launch(&self.current) {
            Ok(Launch::Ready) => Ok(()),
            Ok(Launch::Unconfirmed) => {
                eprintln!(
                    "Launch unconfirmed. Previous version saved in {}",
                    self.directory.keep().display()
                );
                Ok(())
            }
            Err(error) => {
                if exchange().is_err() {
                    // Never delete the old app if the system refuses the rollback.
                    return Err(io::Error::other(format!(
                        "Previous version saved in {}",
                        self.directory.keep().display()
                    )));
                }
                Err(error)
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub(super) fn stage(directory: TempDir, file: PathBuf, offer: &Offer) -> io::Result<Staged> {
    if !(cfg!(windows) && file.extension().is_some_and(|e| e == "exe")
        || cfg!(target_os = "linux")
            && file.extension().is_some_and(|e| e == "deb")
            && Path::new("/usr/bin/xdg-open").is_file())
    {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let mut asset = offer.asset.clone().ok_or(io::ErrorKind::InvalidData)?;
    if asset.size.is_none() {
        asset.size = Some(file.metadata()?.len());
    }
    Ok(Staged {
        directory,
        file,
        asset,
    })
}

#[cfg(any(windows, test))]
fn windows_setup(package: &Path, installed: &Path) -> io::Result<Command> {
    let dir = installed.parent().ok_or(io::ErrorKind::InvalidInput)?;
    if !dir.join("unins000.dat").is_file() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    // Keep a custom destination as one native argument, including spaces and Unicode.
    let mut destination = std::ffi::OsString::from("/DIR=");
    destination.push(dir);
    let mut setup = Command::new(package);
    setup
        .args([
            "/SP-",
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/NOCLOSEAPPLICATIONS",
            "/NORESTARTAPPLICATIONS",
            "/GNSSCOPEUPDATE=1",
        ])
        .arg(destination)
        .env_remove(INSTALL_FAILED);
    Ok(setup)
}

#[cfg(not(target_os = "macos"))]
impl Staged {
    pub(super) fn install(self) -> io::Result<()> {
        copy_verified(
            fs::File::open(&self.file)?,
            &mut io::sink(),
            &self.asset,
            |_| {},
        )?;
        // Setup waits for this process to release the installed EXE and owns the
        // single relaunch. Waiting for Setup here would keep the EXE locked.
        #[cfg(windows)]
        windows_setup(&self.file, &env::current_exe()?)?.spawn()?;
        #[cfg(not(windows))]
        if !Command::new("/usr/bin/xdg-open")
            .arg(&self.file)
            .env_remove(INSTALL_FAILED)
            .status()?
            .success()
        {
            return Err(io::Error::other("Could not open the system installer"));
        }
        // The installer may consume the package after the launcher has exited.
        self.directory.keep();
        Ok(())
    }
}

#[test]
fn windows_update_is_unattended_and_keeps_the_installed_directory() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path().join("观测 & GNSScope");
    fs::create_dir(&dir)?;
    let installed = dir.join("GNSScope.exe");
    let package = root.path().join("setup.exe");
    assert_eq!(
        windows_setup(&package, &installed).unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
    fs::write(dir.join("unins000.dat"), b"marker")?;
    let setup = windows_setup(&package, &installed)?;
    assert_eq!(setup.get_program(), package);
    assert!(setup.get_args().eq([
        "/SP-",
        "/VERYSILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/NOCLOSEAPPLICATIONS",
        "/NORESTARTAPPLICATIONS",
        "/GNSSCOPEUPDATE=1",
        &format!("/DIR={}", dir.display()),
    ]));
    assert!(
        setup
            .get_envs()
            .any(|(key, value)| key == INSTALL_FAILED && value.is_none())
    );
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "Windows CI only, runs Setup against a disposable per-user installation"]
fn packaged_windows_update() -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let installed = PathBuf::from(env::var_os("GNSSCOPE_TEST_WINDOWS_EXE").unwrap());
    let package = PathBuf::from(env::var_os("GNSSCOPE_TEST_WINDOWS_SETUP").unwrap());
    assert!(env::var_os("GNSSCOPE_RUNE_LIBRARY").is_some());
    // Simulate an exiting instance still holding the old image across Setup startup.
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&installed)?;
    let mut child = windows_setup(&package, &installed)?.spawn()?;
    std::thread::sleep(Duration::from_secs(2));
    assert!(child.try_wait()?.is_none());
    drop(lock);
    assert!(child.wait()?.success());
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn only_a_live_child_with_its_own_ready_file_confirms_launch() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut child = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    let check =
        |child: &mut std::process::Child| wait_for_launch(child, dir.path(), Duration::ZERO);
    fs::write(dir.path().join("org.gnsscope.workbench.0"), "stale")?;
    assert_eq!(check(&mut child)?, Launch::Unconfirmed);
    fs::write(
        dir.path()
            .join(format!("org.gnsscope.workbench.{}", child.id())),
        "ready",
    )?;
    assert_eq!(check(&mut child)?, Launch::Ready);
    assert!(child.wait()?.success());
    assert_eq!(check(&mut child)?, Launch::Unconfirmed);
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn bundle_exchange_restores_previous_app_on_launch_failure() -> io::Result<()> {
    for (outcome, rollback, keep) in [
        (Some(Launch::Ready), false, false),
        (Some(Launch::Unconfirmed), false, true),
        (None, true, false),
    ] {
        let root = tempfile::tempdir()?;
        let current = root.path().join("GNSScope.app");
        let directory = staging_directory(root.path())?;
        let file = directory.path().join("GNSScope.app");
        for (dir, version) in [(&current, "before"), (&file, "after")] {
            fs::create_dir(dir)?;
            fs::write(dir.join("version"), version)?;
        }
        let backup = file.clone();
        let update = Staged {
            directory,
            file,
            current: current.clone(),
        };
        let result = update.exchange_and_launch(|path| {
            assert_eq!(fs::read_to_string(path.join("version"))?, "after");
            if let Some(outcome) = outcome {
                Ok(outcome)
            } else {
                let mut child = Command::new("/usr/bin/false").spawn()?;
                wait_for_launch(&mut child, root.path(), Duration::from_secs(5))
            }
        });
        assert_eq!(result.is_err(), rollback);
        assert_eq!(
            fs::read_to_string(current.join("version"))?,
            if rollback { "before" } else { "after" }
        );
        assert_eq!(backup.parent().unwrap().exists(), keep);
        if keep {
            assert_eq!(fs::read_to_string(backup.join("version"))?, "before");
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn copied_and_renamed_apps_support_updates_but_mounted_or_translocated_apps_do_not() {
    for (path, allowed) in [
        ("/Applications/GNSScope.app", true),
        ("/Applications/GNSScope Workbench.app", true),
        ("/Volumes/Installer/GNSScope.app", false),
        ("/private/new/AppTranslocation/tmp/GNSScope.app", false),
        ("/Applications/Other", false),
    ] {
        assert_eq!(
            application_at(&Path::new(path).join("Contents/MacOS/GNSScope")).is_ok(),
            allowed
        );
    }
    assert!(application_at(Path::new("/usr/bin/gnsscope")).is_err());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "two official DMGs, a disposable renamed app and an isolated run library"]
fn automatic_upgrade_of_disposable_copy() -> io::Result<()> {
    // The real 0.8.1 → 0.8.2 pair lets development builds exercise the stable
    // upgrade path without changing the version of the running program.
    let root = tempfile::tempdir()?;
    let current = root.path().join("GNSScope Workbench.app");
    let previous = PathBuf::from(env::var_os("GNSSCOPE_TEST_DMG").unwrap());
    let next = PathBuf::from(env::var_os("GNSSCOPE_CANDIDATE_DMG").unwrap());
    let digest = "8d1453ec15078b42409f3dc69887636c4a4a90cfb9937205a0ce4bd98b71d7e6";
    let name = "GNSScope-v0.8.2-macos-arm64.dmg";
    let offer = public_offer(
        &format!("{digest}  {name}"),
        "0.8.1",
        Route::GitHub,
        "macos-arm64.dmg",
    )
    .unwrap()
    .unwrap();
    let dir = staging_directory(root.path())?;
    let file = dir.path().join(name);
    copy_verified(
        fs::File::open(&next)?,
        &mut fs::File::create_new(&file)?,
        offer.asset.as_ref().unwrap(),
        |_| {},
    )?;
    assert!(provenance::authorized(
        include_str!("v0.8.2.sigstore.json"),
        &offer.tag,
        name,
        digest
    ));
    unpack(&previous, &root.path().join("old"), &current, "v0.8.1")?;
    let staged = stage_at(dir, file, &offer, current.clone())?;
    let db = root.path().join("runs.sqlite3");
    let mut main = State {
        archive: Some(crate::Archive::at(db.clone()).unwrap()),
        ..Default::default()
    };
    let mut settings = SettingsWindow::new();
    assert!(!settings.prefs.auto_update);
    main.ui = settings.prefs;
    main.pending_update = settings.pending.clone();
    settings.download_complete(offer, Ok(staged));
    assert!(matches!(settings.update, Status::Ready(_)) && main.pending_update.scheduled());
    main.transport.playing = true;
    assert!(main.take_scheduled_update().is_none());
    main.transport.playing = false;
    main.queue
        .push_back((crate::Source::Demo, Default::default()));
    assert!(main.take_scheduled_update().is_none());
    main.queue.clear();
    settings.defer_update();
    assert!(main.take_scheduled_update().is_none());
    settings.pending.schedule(true);
    let old = settings.prefs;
    settings.failed = true;
    settings.update_preferences_changed(old);
    assert!(main.take_scheduled_update().is_none());
    settings.failed = false;
    settings.pending.schedule(true);
    main.close_workbench();
    main.close_workbench();
    assert!(main.archive_error.is_none() && main.replays.closed);
    assert!(settings.pending.take().is_none());
    let staged = ON_EXIT.lock().unwrap().take().unwrap();
    let tree = root.path().join("about.json");
    let script = root.path().join("script.json");
    fs::write(
        &script,
        r#"[{"t":0.2,"type":"tap","key":"settings-about"}]"#,
    )?;
    staged.exchange_and_launch(|app| {
        assert_eq!(app, current);
        check_bundle(app, Some("v0.8.2"))?;
        run(Command::new(app.join("Contents/MacOS/GNSScope"))
            .env("GNSSCOPE_RUNE_LIBRARY", &db)
            .env("GNSSCOPE_SPLASH", "0")
            .current_dir(root.path())
            .args([
                "--window", "settings", "--size", "548x608", "--at", "1", "--settle", "--script",
            ])
            .arg(&script)
            .arg("--tree")
            .arg(&tree))?;
        let data: serde_json::Value = serde_json::from_slice(&fs::read(&tree)?)?;
        assert!(
            data["elements"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["key"] == "about-version"
                    && e["text"].as_str().unwrap().starts_with("v0.8.2  ·"))
        );
        Ok(Launch::Ready)
    })
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "two local DMGs, exchange and launch only inside a disposable directory"]
fn packaged_exchange_restarts_on_the_new_build() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let current = root.path().join("GNSScope.app");
    let directory = staging_directory(root.path())?;
    let file = directory.path().join("GNSScope.app");
    let version = VERSION.split(['-', '+']).next().unwrap();
    for (variable, target, tag) in [
        ("GNSSCOPE_TEST_DMG", &current, "0.8.0"),
        ("GNSSCOPE_CANDIDATE_DMG", &file, version),
    ] {
        let image = PathBuf::from(env::var_os(variable).expect(variable));
        unpack(&image, &root.path().join(variable), target, tag)?;
    }
    let tree = root.path().join("about.json");
    let script = root.path().join("script.json");
    fs::write(
        &script,
        r#"[{"t":0.2,"type":"tap","key":"settings-about"}]"#,
    )?;
    let staged = Staged {
        directory,
        file,
        current,
    };
    staged.exchange_and_launch(|app| {
        run(Command::new(app.join("Contents/MacOS/GNSScope"))
            .env("GNSSCOPE_RUNE_LIBRARY", root.path().join("runs.sqlite3"))
            .env("GNSSCOPE_SPLASH", "0")
            .current_dir(root.path())
            .args([
                "--window", "settings", "--size", "548x608", "--at", "1", "--settle", "--script",
            ])
            .arg(script)
            .arg("--tree")
            .arg(&tree))?;
        let data: serde_json::Value = serde_json::from_slice(&fs::read(&tree)?)?;
        let version = data["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["key"] == "about-version")
            .unwrap();
        assert_eq!(version["text"], version_info());
        Ok(Launch::Ready)
    })
}
