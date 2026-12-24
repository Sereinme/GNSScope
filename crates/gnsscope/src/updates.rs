//! Stable releases over GitHub or a user-selected public mirror.
//! A release digest checks transport. The workflow attestation authorizes install.
use crate::{State, preferences::SettingsWindow};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

mod install;
mod provenance;
#[cfg(test)]
mod tests;
use install::Staged;

pub const RELEASES: &str = "https://github.com/Sereinme/GNSScope/releases";
const LATEST: &str = "https://api.github.com/repos/Sereinme/GNSScope/releases/latest";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const LIMIT: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, Deserialize)]
pub enum Route {
    #[default]
    GitHub,
    GhProxy,
}

impl Route {
    fn url(self, official: &str) -> String {
        match self {
            Self::GitHub => official.to_owned(),
            Self::GhProxy => format!("https://gh-proxy.com/{official}"),
        }
    }
}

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
    pub route: Route,
}

impl Offer {
    pub fn notes(&self) -> String {
        format!("{RELEASES}/tag/{}", self.tag)
    }
    pub fn download(&self) -> String {
        self.asset.as_ref().map_or_else(
            || self.notes(),
            |a| {
                self.route
                    .url(&format!("{RELEASES}/download/{}/{}", self.tag, a.name))
            },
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
        route: Route::default(),
    }))
}

fn client(seconds: u64, redirects: u32) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(redirects)
        .max_redirects_will_error(false)
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(35)))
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
        Err(
            ureq::Error::Timeout(_)
            | ureq::Error::Io(_)
            | ureq::Error::ConnectionFailed
            | ureq::Error::StatusCode(502..=504),
        ) => request(),
        result => result,
    }
}

fn check(current: &str, route: Route) -> Result<Option<Offer>, ()> {
    let url = route.url(LATEST);
    let mut response = match connect(|| client(20, 0).get(&url).call()) {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(403 | 429)) => return check_public_release(current, route),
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
    let mut offer = select(
        serde_json::from_slice(&bytes).map_err(|_| ())?,
        current,
        target(),
    )?;
    if let Some(o) = &mut offer {
        o.route = route;
        if route == Route::GhProxy {
            // Do not present third-party free text as publisher instructions.
            o.summary.clear();
        }
    }
    Ok(offer)
}

// The release permalink serves the same public file on both routes even if
// the anonymous API quota is exhausted. No HTML or redirect parsing is needed.
fn check_public_release(current: &str, route: Route) -> Result<Option<Offer>, ()> {
    let url = route.url(&format!("{RELEASES}/latest/download/SHA256SUMS"));
    let mut response = connect(|| client(30, 4).get(&url).call()).map_err(|_| ())?;
    if response.status() != 200 {
        return Err(());
    }
    let text = response
        .body_mut()
        .with_config()
        .limit(16384)
        .read_to_string()
        .map_err(|_| ())?;
    public_offer(&text, current, route, target().ok_or(())?)
}

fn public_offer(
    text: &str,
    current: &str,
    route: Route,
    platform: &str,
) -> Result<Option<Offer>, ()> {
    let suffix = format!("-{platform}");
    let mut names = text
        .lines()
        .filter_map(|line| line.split_once("  "))
        .map(|(_, name)| name)
        .filter(|name| name.starts_with("GNSScope-v") && name.ends_with(&suffix));
    let name = names.next().ok_or(())?;
    if names.next().is_some() {
        return Err(());
    }
    let tag = name
        .strip_prefix("GNSScope-")
        .and_then(|n| n.strip_suffix(&suffix))
        .ok_or(())?;
    let release = Release {
        tag_name: tag.to_owned(),
        draft: false,
        prerelease: false,
        body: None,
        assets: vec![checksum(text, name).ok_or(())?],
    };
    let Some(mut offer) = select(release, current, Some(platform))? else {
        return Ok(None);
    };
    offer.route = route;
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
    let size = asset.size.unwrap_or(LIMIT);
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
        let next = if asset.size.is_some() {
            (bytes * 100 / size) as u8
        } else {
            0
        };
        if next != percent && next < 100 {
            progress(next);
            percent = next;
        }
    }
    if bytes == 0
        || asset.size.is_some_and(|size| bytes != size)
        || hash
            .finalize()
            .iter()
            .enumerate()
            .any(|(i, &byte)| u8::from_str_radix(&digest[2 * i..2 * i + 2], 16) != Ok(byte))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    progress(100);
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Failure {
    Download,
    Integrity,
    Proof,
    RateLimit,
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
    proof: ureq::Agent,
    cancelled: AtomicBool,
}

impl Download {
    fn new() -> Self {
        Self {
            agent: client(900, 3),
            proof: client(30, 0),
            cancelled: AtomicBool::new(false),
        }
    }
    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.agent.clone().shutdown();
        self.proof.clone().shutdown();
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
    let asset = offer.asset.as_ref().ok_or(Failure::Download)?;
    let dir = staging_directory(&env::temp_dir()).map_err(|_| Failure::Download)?;
    let file = dir.path().join(&asset.name);
    let mut output = fs::File::create_new(&file).map_err(|_| Failure::Download)?;
    fetch(&download.agent, offer, &mut output, progress)
        .and_then(|_| output.sync_all())
        .map_err(|err| {
            if err.kind() == io::ErrorKind::InvalidData {
                Failure::Integrity
            } else {
                Failure::Download
            }
        })?;
    drop(output);
    if download.cancelled() {
        return Err(Failure::Download);
    }
    provenance::verify(offer, download)?;
    if download.cancelled() {
        return Err(Failure::Download);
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
    Ready(Offer),
    Installing,
}

// The two windows share one verified package. Settings can withdraw permission
// synchronously, even if a quit arrives before the next main-window callback.
#[derive(Clone, Default)]
pub(crate) struct Pending(Arc<Mutex<Option<(Staged, bool)>>>);

impl Pending {
    fn put(&self, staged: Staged, scheduled: bool) {
        *self.0.lock().unwrap() = Some((staged, scheduled));
    }
    pub(crate) fn scheduled(&self) -> bool {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|(_, scheduled)| *scheduled)
    }
    pub(crate) fn schedule(&self, value: bool) {
        if let Some((_, scheduled)) = &mut *self.0.lock().unwrap() {
            *scheduled = value;
        }
    }
    fn take(&self) -> Option<Staged> {
        self.0.lock().unwrap().take().map(|(staged, _)| staged)
    }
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
        // A GUI launch usually has no visible stderr. Return to Updates with a
        // manual recovery path, without passing the old file or script arguments.
        eprintln!("Update could not be installed: {error}");
        Command::new(executable).env(INSTALL_FAILED, "1").spawn()?;
    }
    Ok(())
}

impl State {
    pub(crate) fn start_updates(&mut self) {
        if previous_install_failed() {
            self.update_notice = Some(
                self.ui
                    .language
                    .choose(
                        "Installation failed. Open Settings → Updates to retry.",
                        "更新安装失败。请前往设置 → 更新重试。",
                    )
                    .into(),
            );
        } else if self.ui.auto_update
            && !rune::is_headless()
            && let Some(window) = &self.preferences_window
        {
            window.update(|s, _| s.begin_check(true));
        }
    }

    pub(crate) fn can_restart(&mut self) -> bool {
        if self.busy()
            || self.paper.busy
            || self.experiments.blocks_restart()
            || self.save_dialogs != 0
            || !self.queue.is_empty()
            || self.replays.closed
            || self.transport.playing
            || self.projects.editor.is_some()
            || self.research.form.is_some()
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

    fn take_scheduled_update(&mut self) -> Option<Staged> {
        if self.ui.auto_update
            && self.ui.auto_install
            && self.pending_update.scheduled()
            && self.can_restart()
        {
            self.pending_update.take()
        } else {
            None
        }
    }

    pub(crate) fn close_workbench(&mut self) {
        if self.replays.closed {
            return;
        }
        let staged = self.take_scheduled_update();
        self.finish_session();
        if let Some(staged) = staged
            && self.archive_error.is_none()
        {
            *ON_EXIT.lock().unwrap() = Some(staged);
        }
    }
}

impl SettingsWindow {
    fn notify_update(&self) {
        let Some(owner) = &self.owner else {
            return;
        };
        let l = self.prefs.language;
        let message = match &self.update {
            Status::Available(o) => format!(
                "GNSScope {} · {}",
                o.tag,
                l.choose(
                    "Update available in Settings → Updates",
                    "可在设置 → 更新中查看新版"
                )
            ),
            Status::Ready(o) if self.pending.scheduled() => format!(
                "GNSScope {} · {}",
                o.tag,
                l.choose(
                    "Will install on quit. Choose Later in Settings → Updates to defer.",
                    "退出时安装。如需推迟，请在设置 → 更新中选择稍后更新。"
                )
            ),
            Status::Ready(o) => format!(
                "GNSScope {} · {}",
                o.tag,
                l.choose(
                    "Ready to install in Settings → Updates",
                    "已准备好，请在设置 → 更新中安装"
                )
            ),
            Status::Blocked(..) | Status::Failed => l
                .choose(
                    "Update failed. Retry in Settings → Updates.",
                    "更新失败，请在设置 → 更新中重试。",
                )
                .into(),
            _ => return,
        };
        owner.update(move |s, _| s.update_notice = Some(message));
    }

    fn clear_update_notice(&self) {
        if let Some(owner) = &self.owner {
            owner.update(|s, _| s.update_notice = None);
        }
    }

    fn automatic_install(&self) -> bool {
        self.prefs.auto_update && self.prefs.auto_install && !self.failed
    }

    pub(crate) fn defer_update(&mut self) {
        self.clear_update_notice();
        self.pending.schedule(false);
        self.update_busy = false;
    }

    pub(crate) fn update_preferences_changed(&mut self, previous: crate::preferences::Preferences) {
        if self.failed
            || self.prefs.update_route != previous.update_route
            || (previous.auto_update && !self.prefs.auto_update)
            || (previous.auto_install && !self.prefs.auto_install)
        {
            self.defer_update();
            self.update_request = self.update_request.wrapping_add(1);
            self.cancel_download();
            if self.prefs.update_route != previous.update_route {
                drop(self.pending.take());
                self.update = Status::Idle;
            } else if matches!(self.update, Status::Downloading(..) | Status::Checking) {
                self.update = Status::Idle;
            }
            return;
        }
        if !previous.auto_install && self.automatic_install() && !rune::is_headless() {
            match self.update {
                Status::Ready(_) => {
                    self.pending.schedule(true);
                    self.update_busy = false;
                    self.notify_update();
                }
                Status::Available(_) => self.download_update(),
                _ => self.check_now(),
            }
        }
    }

    fn complete_check(&mut self, request: u64, automatic: bool, result: Result<Option<Offer>, ()>) {
        if request != self.update_request || !matches!(self.update, Status::Checking) {
            return;
        }
        if automatic && !self.prefs.auto_update {
            self.update = Status::Idle;
            return;
        }
        self.update = match result {
            Ok(Some(o)) if o.can_install() && !install::supported() => {
                Status::Blocked(o, Failure::Install)
            }
            Ok(Some(o)) => Status::Available(o),
            Ok(None) => Status::Current,
            Err(_) => Status::Failed,
        };
        if self.automatic_install()
            && matches!(&self.update, Status::Available(o) if o.can_install())
        {
            self.download_update();
        } else if automatic {
            self.notify_update();
        }
    }

    fn begin_check(&mut self, automatic: bool) {
        if (automatic && !self.prefs.auto_update)
            || matches!(
                self.update,
                Status::Checking | Status::Installing | Status::Downloading(..) | Status::Ready(..)
            )
        {
            return;
        }
        let Some(window) = self.updater.clone() else {
            return;
        };
        self.update_request = self.update_request.wrapping_add(1);
        let request = self.update_request;
        self.update = Status::Checking;
        self.clear_update_notice();
        self.update_busy = false;
        let route = self.prefs.update_route;
        if std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let result = check(VERSION, route);
                window.update(move |s, _| s.complete_check(request, automatic, result));
            })
            .is_err()
        {
            self.complete_check(request, automatic, Err(()));
        }
    }

    pub fn check_now(&mut self) {
        self.begin_check(false);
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
        if !offer.can_install() || offer.route != self.prefs.update_route {
            return;
        }
        self.update_request = self.update_request.wrapping_add(1);
        let request = self.update_request;
        let offer = offer.clone();
        self.clear_update_notice();
        let download = Arc::new(Download::new());
        self.update = Status::Downloading(offer.clone(), 0, download.clone());
        let retry = offer.clone();
        if std::thread::Builder::new()
            .name("update-download".into())
            .spawn(move || {
                let result = prepare(&offer, &download, |percent| {
                    window.update(move |s, _| {
                        if s.update_request == request
                            && let Status::Downloading(_, progress, _) = &mut s.update
                        {
                            *progress = percent;
                        }
                    })
                });
                window.update(move |s, _| {
                    if request != s.update_request {
                        return;
                    }
                    if download.cancelled() {
                        s.update = Status::Available(offer);
                        return;
                    }
                    s.download_complete(offer, result);
                });
            })
            .is_err()
        {
            self.update = Status::Blocked(retry, Failure::Download);
            self.notify_update();
        }
    }

    fn download_complete(&mut self, offer: Offer, result: Result<Staged, Failure>) {
        self.update = match result {
            Ok(staged) => {
                self.pending.put(staged, self.automatic_install());
                Status::Ready(offer)
            }
            Err(e) => Status::Blocked(offer, e),
        };
        self.notify_update();
    }

    pub fn cancel_download(&mut self) {
        if let Status::Downloading(_, _, download) = &self.update {
            download.cancel();
        }
    }

    pub fn install_update(&mut self) {
        let (Some(owner), Some(window)) = (self.owner.clone(), self.updater.clone()) else {
            return;
        };
        if !matches!(self.update, Status::Ready(..)) {
            return;
        }
        if self.failed {
            self.update_busy = true;
            return;
        }
        let Status::Ready(offer) = std::mem::take(&mut self.update) else {
            unreachable!()
        };
        self.update = Status::Installing;
        self.defer_update();
        owner.update(move |s, tx| {
            if !s.can_restart() {
                window.update(move |w, _| {
                    if matches!(w.update, Status::Installing) {
                        w.update = Status::Ready(offer);
                        w.update_busy = true;
                    }
                });
                return;
            }
            let Some(staged) = s.pending_update.take() else {
                return;
            };
            s.finish_session();
            if s.archive_error.is_none() {
                *ON_EXIT.lock().unwrap() = Some(staged);
            }
            tx.quit();
        });
    }
}
