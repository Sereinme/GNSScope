use super::*;

const ABC: &str = "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn connection_retries_once_and_cancelled_package_is_discarded() {
    let attempts = std::cell::Cell::new(0);
    let attempt = |error| {
        attempts.set(attempts.get() + 1);
        Err::<(), _>(error)
    };
    assert!(connect(|| attempt(ureq::Error::ConnectionFailed)).is_err());
    assert_eq!(attempts.get(), 2);
    assert!(connect(|| attempt(ureq::Error::StatusCode(403))).is_err());
    assert_eq!(attempts.get(), 3);
    let root = tempfile::tempdir().unwrap();
    let dir = staging_directory(root.path()).unwrap();
    let download = Download::new();
    let mut out = fs::File::create_new(dir.path().join("package")).unwrap();
    out.write_all(b"partial").unwrap();
    download.cancel();
    assert!(download.cancelled());
    let offer = select(release("v0.8.1"), "0.8.0", Some("macos-arm64.dmg"))
        .unwrap()
        .unwrap();
    assert!(fetch(&download.agent, &offer, &mut out, |_| unreachable!()).is_err());
    assert_eq!(out.metadata().unwrap().len(), 7);
    drop(out);
    drop(dir);
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn manual_retry_and_opt_out_during_startup_check() {
    let mut s = SettingsWindow::new();
    let newer = || select(release("v0.8.1"), "0.8.1-dev.1", None);
    let complete = |s: &mut SettingsWindow, automatic, result| {
        s.update = Status::Checking;
        s.launch_update = automatic;
        s.complete_check(s.update_request, result);
        std::mem::take(&mut s.update)
    };
    assert!(matches!(complete(&mut s, false, Err(())), Status::Failed));
    assert!(matches!(complete(&mut s, false, Ok(None)), Status::Current));
    assert!(matches!(
        complete(&mut s, false, newer()),
        Status::Available(_)
    ));
    assert!(matches!(complete(&mut s, true, newer()), Status::Idle));
    s.prefs.auto_update = true;
    assert!(matches!(complete(&mut s, true, Err(())), Status::Failed));
    assert!(matches!(
        complete(&mut s, true, newer()),
        Status::Available(_)
    ));
    s.update = Status::Checking;
    let previous = s.prefs;
    s.prefs.update_route = Route::GhProxy;
    s.update_preferences_changed(previous);
    assert!(matches!(s.update, Status::Idle));
    s.update = Status::Checking;
    s.complete_check(0, newer());
    assert!(matches!(s.update, Status::Checking));
    s.complete_check(1, Ok(None));
    assert!(matches!(s.update, Status::Current));
}

#[test]
fn check_starts_in_app_download_on_either_route_without_install_preferences() {
    for route in [Route::GitHub, Route::GhProxy] {
        let mut offer = select(release("v1.0.0"), "0.8.4", Some("macos-arm64.dmg"))
            .unwrap()
            .unwrap();
        offer.route = route;
        for (launch, enabled) in [(false, false), (false, true), (true, true), (true, false)] {
            let mut s = SettingsWindow::new();
            s.prefs.update_route = route;
            s.launch_update = launch;
            s.prefs.auto_update = enabled;
            s.update = Status::Checking;
            assert_eq!(
                s.accept_check(0, Ok(Some(offer.clone())), true),
                !launch || enabled
            );
            assert!(!s.accept_check(0, Ok(Some(offer.clone())), true));
            s.update = Status::Checking;
            assert!(!s.accept_check(0, Ok(Some(offer.clone())), false));
            s.update = Status::Checking;
            s.failed = true;
            assert!(!s.accept_check(0, Ok(Some(offer.clone())), true));
        }
    }
}

#[test]
fn changing_route_revoking_consent_or_failing_to_save_cancels_in_flight_downloads() {
    let offer = select(release("v1.0.0"), "0.8.2", Some("macos-arm64.dmg"))
        .unwrap()
        .unwrap();
    for reason in ["route", "checks", "manual", "save"] {
        let mut s = SettingsWindow::new();
        s.prefs.auto_update = true;
        s.launch_update = reason != "manual";
        let previous = s.prefs;
        let download = Arc::new(Download::new());
        s.update = Status::Downloading(offer.clone(), 74, download.clone());
        let id = s.update_request;
        match reason {
            "route" => s.prefs.update_route = Route::GhProxy,
            "checks" | "manual" => s.prefs.auto_update = false,
            _ => s.failed = true,
        }
        s.update_preferences_changed(previous);
        if reason == "manual" {
            assert!(!download.cancelled() && matches!(s.update, Status::Downloading(..)));
            assert_eq!(id, s.update_request);
            continue;
        }
        assert!(
            download.cancelled() && matches!(s.update, Status::Idle),
            "{reason}"
        );
        assert_ne!(id, s.update_request);
        assert!(!s.pending.scheduled());
    }
}

#[test]
fn restart_waits_for_work_and_a_healthy_library() {
    let mut state = State::default();
    assert!(!state.can_restart());
    let directory = tempfile::tempdir().unwrap();
    state.archive = Some(crate::Archive::at(directory.path().join("test.sqlite3")).unwrap());
    state.status = crate::Status::Running;
    assert!(!state.can_restart());
    state.status = crate::Status::Complete;
    state
        .queue
        .push_back((crate::Source::Zero, Default::default()));
    assert!(!state.can_restart());
    state.queue.clear();
    state.save_dialogs = 1;
    assert!(!state.can_restart());
    state.save_dialogs = 0;
    state.paper.busy = true;
    assert!(!state.can_restart());
    state.paper.busy = false;
    state.transport.playing = true;
    assert!(!state.can_restart());
    state.transport.playing = false;
    state.archive_error = Some("Write failed".into());
    assert!(!state.can_restart());
    state.archive_error = None;
    assert!(state.can_restart());
    state.finish_session();
    assert!(!state.can_restart());
}

fn release(tag: &str) -> Release {
    Release {
        tag_name: tag.into(),
        draft: false,
        prerelease: false,
        body: Some("# Changes\n\nNew release".into()),
        assets: vec![Asset {
            name: format!("GNSScope-{tag}-macos-arm64.dmg"),
            size: Some(3),
            digest: Some(ABC.into()),
        }],
    }
}

#[test]
fn updates_exposes_only_the_actions_available_at_each_step() {
    use crate::preferences::{Language, Section};
    use rune::{Env, Runtime};

    let offer = select(release("v1.0.0"), "0.8.0", Some("macos-arm64.dmg"))
        .unwrap()
        .unwrap();
    for language in [Language::English, Language::Chinese] {
        let mut window = SettingsWindow::new();
        window.section = Section::Updates;
        window.prefs.language = language;
        let mut rt = Runtime::new(
            window,
            crate::workbench::preferences_view::view,
            (548., 608.),
            Env::new(true, 2.),
        );
        let download = Arc::new(Download::new());
        for (state, actions) in [
            (Status::Current, "check"),
            (Status::Failed, "check manual"),
            (Status::Available(offer.clone()), "download later"),
            (
                Status::Available(select(release("v1.0.0"), "0.8.0", None).unwrap().unwrap()),
                "check manual later",
            ),
            (
                Status::Downloading(offer.clone(), 51, download.clone()),
                "cancel",
            ),
            (
                Status::Downloading(offer.clone(), 100, Arc::new(Download::new())),
                "cancel",
            ),
            (Status::Ready(offer.clone()), "install later"),
            (Status::Installing, ""),
            (
                Status::Blocked(offer.clone(), Failure::RateLimit),
                "download manual later",
            ),
            (
                Status::Blocked(offer.clone(), Failure::Authenticity),
                "download manual later",
            ),
            (
                Status::Blocked(offer.clone(), Failure::Install),
                "check manual later",
            ),
        ] {
            rt.update(move |s, _| s.update = state);
            rt.frame(0.2);
            assert!(rt.find("pref-auto-update").is_some());
            assert!(rt.find("pref-auto-install").is_none());
            assert_eq!(
                rt.find("update-progress").is_some(),
                matches!(rt.state.update, Status::Downloading(_, 51, _))
            );
            for name in ["check", "download", "install", "cancel", "manual", "later"] {
                let key = format!("update-{name}");
                assert_eq!(
                    rt.find(&key).is_some(),
                    actions.split_whitespace().any(|a| a == name),
                    "{key} in {actions}"
                );
            }
            if actions == "cancel" {
                let (x, y) = rt.find("update-cancel").unwrap();
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(0.2);
                assert!(matches!(&rt.state.update,Status::Downloading(_,_,d) if d.cancelled()));
                assert!(rt.find("update-cancel").is_none());
            }
        }
        let (x, y) = rt.find("update-later").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.2);
        assert_eq!(rt.state.section, Section::General);
        assert!(matches!(rt.state.update, Status::Blocked(..)));
    }
}

#[test]
fn stable_channel_filters_and_strict_official_paths() {
    let platform = suffix("macos", "aarch64", true);
    for old in ["v0.8.0", "v0.8.2-dev.1", "v0.8.1", "v0.8.2+local"] {
        assert!(select(release(old), "0.8.1", platform).unwrap().is_none());
    }
    for tag in ["0.9.0", "v0.9.0/other", "v1.0", "v1.2.3?redirect=1"] {
        assert!(select(release(tag), VERSION, platform).is_err());
    }
    for (draft, prerelease) in [(true, false), (false, true)] {
        let r = Release {
            draft,
            prerelease,
            ..release("v0.9.0")
        };
        assert!(select(r, VERSION, platform).unwrap().is_none());
    }
    let o = select(release("v0.8.10"), "0.8.9", platform)
        .unwrap()
        .unwrap();
    assert_eq!(
        o.download(),
        format!("{RELEASES}/download/v0.8.10/GNSScope-v0.8.10-macos-arm64.dmg")
    );
    assert_eq!(o.summary, "Changes New release");
    assert!(o.can_install());
    let mut duplicate = release("v1.0.0");
    duplicate.assets.push(duplicate.assets[0].clone());
    for r in [
        duplicate,
        Release {
            assets: vec![],
            ..release("v1.0.0")
        },
    ] {
        let o = select(r, VERSION, platform).unwrap().unwrap();
        assert_eq!(o.download(), o.notes());
        assert!(!o.can_install());
    }
}

#[test]
fn six_packages_and_unsupported_platforms() {
    for (os, arch, installed, suffix_name) in [
        ("macos", "aarch64", true, "macos-arm64.dmg"),
        ("macos", "x86_64", true, "macos-x86_64.dmg"),
        ("windows", "x86_64", true, "windows-x86_64-setup.exe"),
        ("windows", "x86_64", false, "windows-x86_64-portable.zip"),
        ("linux", "x86_64", true, "linux-x86_64.deb"),
        ("linux", "x86_64", false, "linux-x86_64.tar.gz"),
    ] {
        assert_eq!(suffix(os, arch, installed), Some(suffix_name));
        let mut r = release("v1.0.0");
        r.assets[0].name = format!("GNSScope-v1.0.0-{suffix_name}");
        let offer = select(r, VERSION, Some(suffix_name)).unwrap().unwrap();
        assert_eq!(offer.can_install(), installed);
    }
    assert_eq!(suffix("linux", "aarch64", true), None);
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn installer_rechecks_staged_bytes_and_discards_a_changed_file() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let suffix = suffix(env::consts::OS, "x86_64", true).unwrap();
    let mut fixture = release("v1.0.0");
    let name = format!("GNSScope-v1.0.0-{suffix}");
    fixture.assets[0].name = name.clone();
    // The release permalink supplies a digest without a size.
    fixture.assets[0].size = None;
    let offer = select(fixture, "0.8.0", Some(suffix)).unwrap().unwrap();
    let directory = staging_directory(root.path())?;
    let file = directory.path().join(name);
    fs::write(&file, b"abc")?;
    let staged = install::stage(directory, file.clone(), &offer);
    if install::supported() {
        let staged = staged?;
        fs::write(&file, b"abd")?;
        assert_eq!(
            staged.install().unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    } else {
        assert!(matches!(staged, Err(e) if e.kind() == io::ErrorKind::Unsupported));
    }
    assert_eq!(fs::read_dir(root.path())?.count(), 0);
    Ok(())
}

#[test]
fn rejects_partial_oversized_and_corrupt_downloads() {
    let mut asset = release("v1.0.0").assets.remove(0);
    let mut out = vec![];
    copy_verified(&b"abc"[..], &mut out, &asset, |p| assert_eq!(p, 100)).unwrap();
    assert_eq!(out, b"abc");
    for wrong in ["ab", "abd", "abcd"] {
        assert!(copy_verified(wrong.as_bytes(), &mut io::sink(), &asset, |_| {}).is_err());
    }
    asset.size = Some(LIMIT + 1);
    assert!(asset.sha256().is_none());
    asset.size = Some(3);
    for invalid in [
        None,
        Some("sha256:".to_owned()),
        Some(ABC.replace('a', "!")),
    ] {
        asset.digest = invalid;
        assert!(asset.sha256().is_none());
    }
}

#[test]
#[ignore = "public GitHub release metadata and package download, no installer"]
fn live_release_metadata_and_integrity() {
    live_download(Route::GitHub);
}

#[test]
#[ignore = "public gh-proxy release metadata, package and attestation, no installer"]
fn live_release_via_gh_proxy() {
    live_download(Route::GhProxy);
}

// Hosted runners share an anonymous API quota. Only the live test's dedicated
// proof client may use the job token, for one exact GitHub API endpoint.
fn ci_proof_client(digest: &str, token: &str) -> ureq::Agent {
    use ureq::http::{HeaderValue, Request, header::AUTHORIZATION};
    use ureq::middleware::MiddlewareNext;

    let endpoint =
        format!("https://api.github.com/repos/Sereinme/GNSScope/attestations/sha256:{digest}");
    let mut auth = HeaderValue::from_str(&format!("Bearer {token}")).unwrap();
    auth.set_sensitive(true);
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent("GNSScope-update")
        .middleware(
            move |mut req: Request<ureq::SendBody>, next: MiddlewareNext| {
                assert_eq!(req.uri(), endpoint.as_str());
                req.headers_mut().insert(AUTHORIZATION, auth.clone());
                next.handle(req)
            },
        )
        .build()
        .new_agent()
}

fn live_download(route: Route) {
    let offer = check("0.0.0", route).unwrap().unwrap();
    let asset = offer.asset.as_ref().unwrap();
    let mut download = Download::new();
    assert_eq!(offer.route, route);
    println!("Checking {route:?} {}", asset.name);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(&asset.name);
    let mut output = fs::File::create_new(&path).unwrap();
    fetch(&download.agent, &offer, &mut output, |p| {
        if p.is_multiple_of(10) {
            println!("Downloaded {p}%")
        }
    })
    .unwrap();
    drop(output);
    if route == Route::GitHub
        && let Ok(token) = env::var("GNSSCOPE_TEST_ATTESTATIONS_TOKEN")
    {
        assert!(!token.is_empty());
        download.proof = ci_proof_client(asset.sha256().unwrap(), &token);
        println!("Using read-only CI access for GitHub attestation lookup");
    }
    provenance::verify(&offer, &download).unwrap();
    println!(
        "{route:?} verified {} {}",
        asset.name,
        asset.sha256().unwrap()
    );
    #[cfg(target_os = "macos")]
    install::unpack(
        &path,
        &dir.path().join("mnt"),
        &dir.path().join("GNSScope.app"),
        &offer.tag,
    )
    .unwrap();
}

#[test]
#[ignore = "public GitHub stable permalink and SHA256SUMS, no installer"]
fn live_release_checksum_fallback() {
    for route in [Route::GitHub, Route::GhProxy] {
        let offer = check_public_release("0.0.0", route).unwrap().unwrap();
        assert_eq!(offer.route, route);
        let asset = offer.asset.unwrap();
        println!("{route:?} {} {}", asset.name, asset.sha256().unwrap());
    }
}

#[test]
fn checksum_fallback_requires_one_exact_asset_name() {
    let line = format!("{}  expected.dmg\n", &ABC[7..]);
    assert!(checksum(&line, "expected.dmg").is_some());
    assert!(checksum(&line.repeat(2), "expected.dmg").is_none());
    assert!(checksum(&line, "other.dmg").is_none());
    assert!(checksum("invalid  expected.dmg", "expected.dmg").is_none());
}

#[test]
fn proxy_keeps_the_official_name_and_rejects_ambiguous_releases() {
    let line = format!("{}  GNSScope-v0.8.2-macos-arm64.dmg\n", &ABC[7..]);
    let via = |text: &str| public_offer(text, "0.8.1", Route::GhProxy, "macos-arm64.dmg");
    let offer = via(&line).unwrap().unwrap();
    assert_eq!(
        offer.download(),
        format!("https://gh-proxy.com/{RELEASES}/download/v0.8.2/GNSScope-v0.8.2-macos-arm64.dmg")
    );
    assert_eq!(offer.notes(), format!("{RELEASES}/tag/v0.8.2"));
    assert_eq!(Route::default().url(LATEST), LATEST);
    assert!(via(&line.repeat(2)).is_err());
    assert!(via(&line.replace("0.8.2", "0.8.2/other")).is_err());
    assert!(
        via(&line.replace("0.8.2", "0.8.3-dev.1"))
            .unwrap()
            .is_none()
    );
    let asset = offer.asset.unwrap();
    copy_verified(&b"abc"[..], &mut io::sink(), &asset, |p| assert_eq!(p, 100)).unwrap();
    assert!(copy_verified(&b"abcd"[..], &mut io::sink(), &asset, |_| {}).is_err());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "mounted official DMG in a disposable directory, no launch or application replacement"]
fn unpack_verified_fixture() {
    let dmg = PathBuf::from(env::var_os("GNSSCOPE_TEST_DMG").unwrap());
    let temp = staging_directory(&env::temp_dir()).unwrap();
    let target = temp.path().join("GNSScope.app");
    install::unpack(&dmg, &temp.path().join("mount"), &target, "v0.8.0").unwrap();
}
