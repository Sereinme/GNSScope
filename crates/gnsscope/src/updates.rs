//! Stable-channel updates from the official repository and GitHub's asset CDN.
//! A release digest checks transport. The workflow attestation authorizes install.
use crate::{State, preferences::SettingsWindow};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

mod install;
#[cfg(test)]
mod tests;
use install::Staged;

pub const RELEASES: &str = "https://github.com/Sereinme/GNSScope/releases";
const LATEST: &str = "https://api.github.com/repos/Sereinme/GNSScope/releases/latest";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const LIMIT: u64 = 256 * 1024 * 1024;

pub fn build_info() -> String {
    format!("GNSScope {}", version_info())
}

pub fn version_info() -> String {
    let system = match env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        os => os,
    };
    let arch = match env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    };
    format!("v{VERSION}  ·  {system} / {arch}")
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Clone, Deserialize)]
pub struct Asset {
    name: String,
    size: Option<u64>,
    digest: Option<String>,
}

#[derive(Clone)]
pub struct Offer {
    pub tag: String,
    pub summary: String,
    asset: Option<Asset>,
}

impl Offer {
    pub fn notes(&self) -> String {
        format!("{RELEASES}/tag/{}", self.tag)
    }
    pub fn download(&self) -> String {
        self.asset.as_ref().map_or_else(
            || self.notes(),
            |a| format!("{RELEASES}/download/{}/{}", self.tag, a.name),
        )
    }
    pub fn can_install(&self) -> bool {
        self.asset.as_ref().is_some_and(|a| {
            !a.name.ends_with(".zip") && !a.name.ends_with(".tar.gz") && a.sha256().is_some()
        })
    }
}

impl Asset {
    fn sha256(&self) -> Option<&str> {
        let digest = self.digest.as_deref()?.strip_prefix("sha256:")?;
        (digest.len() == 64
            && digest.bytes().all(|b| b.is_ascii_hexdigit())
            && self.size.is_none_or(|size| (1..=LIMIT).contains(&size)))
        .then_some(digest)
    }
}

fn suffix(os: &str, arch: &str, installed: bool) -> Option<&'static str> {
    match (os, arch, installed) {
        ("macos", "aarch64", _) => Some("macos-arm64.dmg"),
        ("macos", "x86_64", _) => Some("macos-x86_64.dmg"),
        ("windows", "x86_64", true) => Some("windows-x86_64-setup.exe"),
        ("windows", "x86_64", false) => Some("windows-x86_64-portable.zip"),
        ("linux", "x86_64", true) => Some("linux-x86_64.deb"),
        ("linux", "x86_64", false) => Some("linux-x86_64.tar.gz"),
        _ => None,
    }
}

fn target() -> Option<&'static str> {
    let exe = env::current_exe().ok()?;
    let installed = match env::consts::OS {
        "windows" => exe.with_file_name("unins000.dat").is_file(),
        "linux" => {
            exe == Path::new("/usr/bin/gnsscope")
                && Path::new("/var/lib/dpkg/info/gnsscope.list").is_file()
        }
        _ => false,
    };
    suffix(env::consts::OS, env::consts::ARCH, installed)
}

fn select(release: Release, current: &str, platform: Option<&str>) -> Result<Option<Offer>, ()> {
    let tag = release.tag_name;
    let version = Version::parse(tag.strip_prefix('v').ok_or(())?).map_err(|_| ())?;
    if release.draft
        || release.prerelease
        || !version.pre.is_empty()
        || !version.build.is_empty()
        || !version
            .cmp_precedence(&Version::parse(current).map_err(|_| ())?)
            .is_gt()
    {
        return Ok(None);
    }
    let asset = platform.and_then(|suffix| {
        let name = format!("GNSScope-{tag}-{suffix}");
        let mut matches = release.assets.into_iter().filter(|a| a.name == name);
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    });
    let summary = release
        .body
        .unwrap_or_default()
        .lines()
        .map(|s| s.trim().trim_start_matches('#').trim())
        .filter(|s| !s.is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(200)
        .collect();
    Ok(Some(Offer {
        tag,
        summary,
        asset,
    }))
}

fn client(seconds: u64, redirects: u32) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(redirects)
        .max_redirects_will_error(false)
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .user_agent("GNSScope-update")
        .build()
        .new_agent()
}

// Only retry establishment of an idempotent request. Once the body starts,
// any truncation discards the entire package and requires a new confirmation.
fn connect<T>(request: impl Fn() -> Result<T, ureq::Error>) -> Result<T, ureq::Error> {
    match request() {
        Err(ureq::Error::Timeout(_) | ureq::Error::Io(_) | ureq::Error::ConnectionFailed) => {
            request()
        }
        result => result,
    }
}

fn check(current: &str) -> Result<Option<Offer>, ()> {
    let mut response = match connect(|| client(12, 0).get(LATEST).call()) {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(403 | 429)) => return check_public_release(current),
        Err(_) => return Err(()),
    };
    if response.status() != 200 {
        return Err(());
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_vec()
        .map_err(|_| ())?;
    select(
        serde_json::from_slice(&bytes).map_err(|_| ())?,
        current,
        target(),
    )
}

// Shared networks can exhaust the anonymous API quota. The public stable
// release permalink and its version-specific checksum file require no login.
fn check_public_release(current: &str) -> Result<Option<Offer>, ()> {
    let head =
        connect(|| client(12, 0).head(format!("{RELEASES}/latest")).call()).map_err(|_| ())?;
    if !head.status().is_redirection() {
        return Err(());
    }
    let tag = head
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix(&format!("{RELEASES}/tag/")))
        .ok_or(())?;
    let release = Release {
        tag_name: tag.to_owned(),
        draft: false,
        prerelease: false,
        body: None,
        assets: vec![],
    };
    let Some(mut offer) = select(release, current, None)? else {
        return Ok(None);
    };
    if let Some(platform) = target() {
        let name = format!("GNSScope-{tag}-{platform}");
        let url = format!("{RELEASES}/download/{tag}/SHA256SUMS");
        if let Ok(mut response) = connect(|| client(12, 3).get(&url).call())
            && response.status() == 200
            && let Ok(text) = response
                .body_mut()
                .with_config()
                .limit(16384)
                .read_to_string()
        {
            offer.asset = checksum(&text, &name);
        }
    }
    Ok(Some(offer))
}

fn checksum(text: &str, name: &str) -> Option<Asset> {
    let mut items = text
        .lines()
        .filter_map(|l| l.split_once("  "))
        .filter(|(_, file)| *file == name);
    let (hex, _) = items.next()?;
    let asset = Asset {
        name: name.to_owned(),
        size: None,
        digest: Some(format!("sha256:{hex}")),
    };
    (items.next().is_none() && asset.sha256().is_some()).then_some(asset)
}

fn fetch(
    agent: &ureq::Agent,
    offer: &Offer,
    output: &mut impl Write,
    progress: impl FnMut(u8),
) -> io::Result<()> {
    let mut asset = offer.asset.clone().ok_or(io::ErrorKind::InvalidData)?;
    // Allow a slow connection to make progress, but fail promptly on a stalled CDN.
    let mut response = connect(|| agent.get(offer.download()).call()).map_err(io::Error::other)?;
    if response.status() != 200 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    asset.size = asset.size.or_else(|| response.body().content_length());
    copy_verified(response.body_mut().as_reader(), output, &asset, progress)
}

fn copy_verified(
    mut input: impl Read,
    output: &mut impl Write,
    asset: &Asset,
    mut progress: impl FnMut(u8),
) -> io::Result<()> {
    let digest = asset.sha256().ok_or(io::ErrorKind::InvalidData)?;
    let size = asset.size.ok_or(io::ErrorKind::InvalidData)?;
    let mut hash = Sha256::new();
    let mut bytes = 0;
    let mut percent = 0;
    let mut buffer = [0; 64 * 1024];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > size {
            return Err(io::ErrorKind::InvalidData.into());
        }
        output.write_all(&buffer[..n])?;
        hash.update(&buffer[..n]);
        let next = (bytes * 100 / size) as u8;
        if next != percent {
            progress(next);
            percent = next;
        }
    }
    if bytes != size
        || hash
            .finalize()
            .iter()
            .enumerate()
            .any(|(i, &byte)| u8::from_str_radix(&digest[2 * i..2 * i + 2], 16) != Ok(byte))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

// Never resolve a verifier relative to a recording or a downloaded file.
fn verifier() -> Option<PathBuf> {
    #[cfg(windows)]
    let paths = [PathBuf::from(env::var_os("ProgramFiles")?).join(r"GitHub CLI\gh.exe")];
    #[cfg(not(windows))]
    let paths = ["/opt/homebrew/bin/gh", "/usr/bin/gh", "/usr/local/bin/gh"].map(PathBuf::from);
    paths.into_iter().find(|p| p.is_file())
}

fn attest(gh: &Path, file: &Path, tag: &str) -> bool {
    let mut cmd = Command::new(gh);
    cmd.args(["attestation", "verify"])
        .arg(file)
        .args([
            "--repo",
            "Sereinme/GNSScope",
            "--signer-workflow",
            "Sereinme/GNSScope/.github/workflows/release.yml",
            "--source-ref",
        ])
        .arg(format!("refs/tags/{tag}"))
        .arg("--deny-self-hosted-runners")
        .env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x08000000);
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Err(_) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Failure {
    Verifier,
    Download,
    Authenticity,
    Install,
}

fn staging_directory(parent: &Path) -> io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".gnsscope-update-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    builder.tempdir_in(parent)
}

pub struct Download {
    agent: ureq::Agent,
    cancelled: AtomicBool,
}

impl Download {
    fn new() -> Self {
        Self {
            agent: client(900, 3),
            cancelled: AtomicBool::new(false),
        }
    }
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.agent.clone().shutdown();
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

fn prepare(
    offer: &Offer,
    download: &Download,
    progress: impl FnMut(u8),
) -> Result<Staged, Failure> {
    let gh = verifier().ok_or(Failure::Verifier)?;
    let asset = offer.asset.as_ref().ok_or(Failure::Download)?;
    let dir = staging_directory(&env::temp_dir()).map_err(|_| Failure::Download)?;
    let file = dir.path().join(&asset.name);
    let mut output = fs::File::create_new(&file).map_err(|_| Failure::Download)?;
    fetch(&download.agent, offer, &mut output, progress)
        .and_then(|_| output.sync_all())
        .map_err(|_| Failure::Download)?;
    drop(output);
    if download.cancelled() {
        return Err(Failure::Download);
    }
    if !attest(&gh, &file, &offer.tag) {
        return Err(Failure::Authenticity);
    }
    install::stage(dir, file, offer).map_err(|_| Failure::Install)
}

#[derive(Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Current,
    Failed,
    InstallFailed,
    Available(Offer),
    Downloading(Offer, u8, Arc<Download>),
    Blocked(Offer, Failure),
    Ready(Offer, Staged),
}

static ON_EXIT: Mutex<Option<Staged>> = Mutex::new(None);
const INSTALL_FAILED: &str = "GNSSCOPE_UPDATE_FAILED";

pub fn previous_install_failed() -> bool {
    env::var(INSTALL_FAILED).as_deref() == Ok("1")
}

pub fn after_quit() -> io::Result<()> {
    let Some(staged) = ON_EXIT.lock().unwrap().take() else {
        return Ok(());
    };
    let executable = env::current_exe()?;
    if let Err(error) = staged.install() {
        // A GUI launch usually has no visible stderr. Return to About with a
        // manual recovery path, without passing the old file or script arguments.
        eprintln!("Update could not be installed: {error}");
        Command::new(executable).env(INSTALL_FAILED, "1").spawn()?;
    }
    Ok(())
}

impl State {
    pub(crate) fn start_updates(&mut self) {
        if previous_install_failed() {
            self.notice = Some(
                self.ui
                    .language
                    .choose(
                        "Update failed. Open Settings → About for the official download.",
                        "更新失败。请前往设置 → 关于，使用官方下载。",
                    )
                    .into(),
            );
        } else if self.ui.auto_update && !rune::is_headless() {
            self.check_for_updates(true);
        }
    }

    pub(crate) fn can_restart(&mut self) -> bool {
        if self.busy()
            || self.paper.busy
            || self.experiments.blocks_restart()
            || self.save_dialogs != 0
            || !self.queue.is_empty()
            || self.replays.closed
            || self.loading_replay().is_some()
            || self.archive_error.is_some()
            || self.archive.is_none()
        {
            return false;
        }
        self.save_workspace();
        self.flush_deferred_workspace();
        self.archive_error.is_none()
    }

    fn update_result(&mut self, automatic: bool, result: Result<Option<Offer>, ()>) -> Status {
        if automatic && !self.ui.auto_update {
            return Status::Idle;
        }
        match result {
            Ok(Some(offer)) => {
                if automatic {
                    self.notice = Some(format!(
                        "GNSScope {} · {}",
                        offer.tag,
                        self.ui.language.choose(
                            "Update available in Settings → About",
                            "可在设置 → 关于中更新"
                        )
                    ));
                }
                if offer.can_install() && !install::supported() {
                    Status::Blocked(offer, Failure::Install)
                } else {
                    Status::Available(offer)
                }
            }
            Ok(None) => Status::Current,
            Err(_) => Status::Failed,
        }
    }

    pub fn check_for_updates(&self, automatic: bool) {
        if automatic && !self.ui.auto_update {
            return;
        }
        let (Some(owner), Some(window)) = (self.handle.clone(), self.preferences_window.clone())
        else {
            return;
        };
        window.update(|s, _| s.update = Status::Checking);
        let retry = window.clone();
        if std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let result = check(VERSION);
                owner.update(move |s, _| {
                    let status = s.update_result(automatic, result);
                    window.update(move |s, _| s.update = status);
                });
            })
            .is_err()
        {
            retry.update(|s, _| s.update = Status::Failed);
        }
    }
}

impl SettingsWindow {
    pub fn check_now(&mut self) {
        if matches!(
            self.update,
            Status::Checking | Status::Downloading(..) | Status::Ready(..)
        ) {
            return;
        }
        if let Some(owner) = &self.owner {
            self.update = Status::Checking;
            owner.update(|s, _| s.check_for_updates(false));
        }
    }

    pub fn download_update(&mut self) {
        if matches!(self.update, Status::Blocked(_, Failure::Install)) {
            return;
        }
        let (Status::Available(offer) | Status::Blocked(offer, _)) = &self.update else {
            return;
        };
        let Some(window) = self.updater.clone() else {
            return;
        };
        if !offer.can_install() {
            return;
        }
        let offer = offer.clone();
        let download = Arc::new(Download::new());
        self.update = Status::Downloading(offer.clone(), 0, download.clone());
        let retry = offer.clone();
        if std::thread::Builder::new()
            .name("update-download".into())
            .spawn(move || {
                let result = prepare(&offer, &download, |percent| {
                    window.update(move |s, _| {
                        if let Status::Downloading(_, progress, _) = &mut s.update {
                            *progress = percent;
                        }
                    })
                });
                window.update(move |s, _| {
                    s.update = if download.cancelled() {
                        Status::Available(offer)
                    } else {
                        match result {
                            Ok(staged) => Status::Ready(offer, staged),
                            Err(e) => Status::Blocked(offer, e),
                        }
                    };
                });
            })
            .is_err()
        {
            self.update = Status::Blocked(retry, Failure::Download);
        }
    }

    pub fn cancel_download(&mut self) {
        if let Status::Downloading(_, 0..=99, download) = &self.update {
            download.cancel();
        }
    }

    pub fn install_update(&mut self) {
        let (Some(owner), Some(window)) = (&self.owner, self.updater.clone()) else {
            return;
        };
        if !matches!(self.update, Status::Ready(..)) {
            return;
        }
        if self.failed {
            self.update_busy = true;
            return;
        }
        let Status::Ready(offer, staged) = std::mem::take(&mut self.update) else {
            unreachable!()
        };
        self.update = Status::Checking;
        owner.update(move |s, tx| {
            if !s.can_restart() {
                window.update(move |w, _| {
                    w.update = Status::Ready(offer, staged);
                    w.update_busy = true;
                });
                return;
            }
            s.finish_session();
            *ON_EXIT.lock().unwrap() = Some(staged);
            tx.quit();
        });
    }
}
