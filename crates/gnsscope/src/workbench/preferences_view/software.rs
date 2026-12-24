use super::*;
use crate::updates::{self, Failure, Route, Status};

const AUTHOR: &str = "https://github.com/Sereinme";
const REPOSITORY: &str = "https://github.com/Sereinme/GNSScope";

fn open_link(control: El, url: String) -> El {
    activate_control(
        control
            .role("link")
            .description(&url)
            .help(&url)
            .help_delay(HELP_DELAY),
        move |s: &mut SettingsWindow, tx| {
            let section = s.section;
            s.copied = None;
            s.link_failed = tx
                .open_url_then(&url, move |s: &mut SettingsWindow, result, _| {
                    if s.section == section {
                        s.link_failed = result.is_err();
                    }
                })
                .is_err();
        },
    )
}

fn link(t: Theme, key: &'static str, title: &'static str, url: String) -> El {
    open_link(
        button(t, key, title, false, false).child(Icon::External.draw(13., t.muted)),
        url,
    )
}

fn github_link(t: Theme, l: Language, author: bool, compact: bool) -> El {
    let size = if compact { 30. } else { 36. };
    let (key, glyph, title, name, url) = if author {
        (
            "about-author",
            artwork::avatar(size),
            l.choose("Author", "作者"),
            "Wenhao Li",
            AUTHOR,
        )
    } else {
        (
            "about-repository",
            artwork::github(size, t.ink),
            l.choose("GitHub repository", "GitHub 项目仓库"),
            "Sereinme/GNSScope",
            REPOSITORY,
        )
    };
    let mut detail = row()
        .center_y()
        .gap(6.)
        .child(literal(title, NAV_DETAIL, t.muted).key(format!("{key}-title")));
    if author {
        detail = detail
            .child(literal("·", NAV_DETAIL, t.quiet))
            .child(literal("@Sereinme", NAV_DETAIL, t.muted).key("about-handle"));
    }
    let control = navigation(row(), t, false)
        .key(key)
        .label(if author {
            format!("{title} · {name} · @Sereinme · GitHub")
        } else {
            format!("{title} · {name}")
        })
        .px(if compact { 10. } else { 14. })
        .h(if compact { 58. } else { 72. })
        .radius(10.)
        .center_y()
        .gap(if compact { 10. } else { 14. });
    open_link(
        icons::row_feedback(control, t, false)
            .child(glyph.key(format!("{key}-icon")).a11y_hidden())
            .child(
                col()
                    .min_w(0.)
                    .grow(1.)
                    .gap(3.)
                    .child(literal(name, TITLE, t.ink).key(format!("{key}-name")))
                    .child(detail),
            )
            .child(Icon::External.draw(18., t.muted).group_opacity(0.74, 1.)),
        url.to_owned(),
    )
}

fn copy_version(s: &SettingsWindow, t: Theme) -> El {
    let icon = if s.copied == Some(true) {
        Icon::Check
    } else {
        Icon::Copy
    };
    let mut control = icon_button(t, "about-copy", "Copy version info", icon, false, false);
    if s.copied == Some(true) {
        control = control.help(i18n::tr("Copied"));
    }
    activate_control(control, |s: &mut SettingsWindow, tx| {
        s.link_failed = false;
        tx.copy_then(
            updates::build_info(),
            |s: &mut SettingsWindow, result, tx| {
                if s.section == Section::About {
                    s.copied = Some(result.is_ok());
                    let message = if result.is_ok() {
                        "Copied"
                    } else {
                        "Copy failed"
                    };
                    tx.announce(
                        i18n::translated(s.prefs.language, message),
                        rune::LiveRegion::Polite,
                    );
                }
            },
        );
    })
}

fn identity(s: &SettingsWindow, t: Theme, small: bool, compact: bool) -> El {
    let l = s.prefs.language;
    let icon_size = if small { 48. } else { 64. };
    let wordmark = TextStyle::new(if small { 25. } else { 33. }, 645.).tracking(-0.95);
    let purpose = if small {
        l.choose("GPS analysis & replay", "GPS 信号分析与回放")
    } else {
        l.choose("GPS signal analysis & replay", "GPS 信号离线分析与回放")
    };
    col()
        .pt(if compact { 2. } else { 10. })
        .gap(if compact { 12. } else { 18. })
        .child(
            row()
                .key("settings-heading")
                .role("heading")
                .label(i18n::tr("About GNSScope"))
                .center_y()
                .gap(if small { 10. } else { 14. })
                .child(artwork::app_icon(icon_size))
                .child(
                    col()
                        .gap(2.)
                        .child(literal("GNSScope", wordmark, t.ink).key("about-name"))
                        .child(
                            literal(purpose, if small { NAV_DETAIL } else { UI_BODY }, t.muted)
                                .key("about-purpose"),
                        ),
                ),
        )
        .child(
            row()
                .center_y()
                .gap(6.)
                .child(
                    literal(updates::version_info(), NAV_DETAIL, t.muted)
                        .key("about-version")
                        .min_w(0.)
                        .wrap(),
                )
                .child(copy_version(s, t)),
        )
}

fn about_actions(s: &SettingsWindow, t: Theme, small: bool) -> El {
    let notes = if env!("CARGO_PKG_VERSION_PRE").is_empty() {
        format!("{}/tag/v{}", updates::RELEASES, env!("CARGO_PKG_VERSION"))
    } else {
        updates::RELEASES.to_owned()
    };
    col()
        .items_center()
        .gap(ITEM_GAP)
        .child(
            row()
                .center()
                .gap(if small { ITEM_GAP } else { PANEL_INSET })
                .child(icons::row_feedback(
                    link(t, "about-notes", "Release notes", notes),
                    t,
                    false,
                ))
                .child(el().size(1., 14.).fill(t.separator))
                .child(activate_control(
                    icons::row_feedback(
                        button(t, "about-updates", "Update settings", false, false),
                        t,
                        false,
                    )
                    .child(Icon::Next.draw(13., t.muted)),
                    |s: &mut SettingsWindow, tx| {
                        s.navigate(Section::Updates);
                        tx.focus_when_shown("settings-updates", tx.by_keys());
                    },
                )),
        )
        .children((s.link_failed || s.copied == Some(false)).then(|| {
            label(
                if s.link_failed {
                    "Could not open browser"
                } else {
                    "Copy failed"
                },
                UI_DETAIL,
                t.danger,
            )
            .key("about-error")
            .role("status")
            .wrap()
        }))
}

pub(super) fn about(s: &SettingsWindow, t: Theme, width: f32, compact: bool) -> El {
    // Keep the wordmark and its caption in the quiet part of the scene.
    let small = width < 516.;
    let l = s.prefs.language;
    let links = col()
        .key("about-github")
        .radius(14.)
        .fill(t.panel.mix(t.ink, if t.light { 0.044 } else { 0.008 }))
        .border(1., t.ink.alpha(if t.light { 0.10 } else { 0.08 }))
        .padding(ITEM_GAP)
        .child(github_link(t, l, true, compact))
        .child(
            row()
                .pl(if compact { 50. } else { 64. })
                .pr(14.)
                .child(divider(t)),
        )
        .child(github_link(t, l, false, compact));
    col()
        .key("settings-about-page")
        .gap(if compact { 16. } else { 28. })
        .child(identity(s, t, small, compact))
        .child(links)
        .child(about_actions(s, t, small))
}

pub(super) fn updates(s: &SettingsWindow, t: Theme, compact: bool) -> El {
    let l = s.prefs.language;
    let state = &s.update;
    let offer = match state {
        Status::Available(o)
        | Status::Downloading(o, ..)
        | Status::Blocked(o, _)
        | Status::Ready(o) => Some(o),
        _ => None,
    };
    let route = s.prefs.update_route;
    let via_proxy = route == Route::GhProxy;
    let ready = matches!(state, Status::Ready(..));
    let downloading = matches!(state, Status::Downloading(..));
    let cancelling = matches!(state, Status::Downloading(_, _, download) if download.cancelled());
    let error = matches!(
        state,
        Status::Failed | Status::InstallFailed | Status::Blocked(..)
    );
    let message = match state {
        Status::Idle => l.choose("Check for stable releases only", "仅检查正式版更新"),
        Status::Checking => l.choose("Checking for updates…", "正在检查更新…"),
        Status::Installing => l.choose("Preparing to install…", "正在准备安装…"),
        Status::Current => l.choose("No newer stable release is available.", "当前没有更新的正式版。"),
        Status::Failed => l.choose("Could not check for updates. Retry or change connection.", "无法检查更新，请重试或切换更新线路。"),
        Status::InstallFailed => l.choose("Could not install the update. Try again or use the official download.", "更新安装失败，请重试或使用官方下载。"),
        Status::Available(o) if !o.can_install() => l.choose("This installation needs a manual update. Keep a copy of the current version.", "当前安装方式需要手动更新，请保留现有版本的副本。"),
        Status::Available(_) => l.choose("GNSScope will verify the package and publisher before installation.", "安装前会校验安装包和官方发布来源。"),
        Status::Downloading(..) if cancelling => l.choose("Cancelling download…", "正在取消下载…"),
        Status::Downloading(_, 100, _) => l.choose("Verifying the package and publisher…", "正在验证安装包和发行来源…"),
        Status::Downloading(..) => l.choose("Downloading…", "正在下载…"),
        Status::Blocked(_, Failure::Proof) => l.choose("Could not retrieve the release attestation. Retry or change connection.", "无法获取官方来源证明，请重试或切换更新线路。"),
        Status::Blocked(_, Failure::RateLimit) => l.choose("GitHub limited access to the release attestation. Retry later or change connection.", "GitHub 限制了来源证明请求，请稍后重试或切换更新线路。"),
        Status::Blocked(_, Failure::Integrity) => l.choose("Package size or SHA-256 mismatch. The package was discarded.", "安装包大小或 SHA-256 不符，已丢弃安装包。"),
        Status::Blocked(_, Failure::Download) => l.choose("Download failed. Check your connection and disk space.", "下载失败，请检查网络和剩余磁盘空间。"),
        Status::Blocked(_, Failure::Authenticity) => l.choose("Could not verify the release workflow. Installation stopped.", "无法验证官方发布工作流，已停止安装。"),
        Status::Blocked(_, Failure::Install) if cfg!(target_os="macos") => l.choose("Copy GNSScope to a writable Applications folder, open that copy and retry.", "请将应用拷贝到可写的“应用程序”文件夹，打开该副本后重试。"),
        Status::Blocked(_, Failure::Install) => l.choose("The system installer is unavailable. Use the manual download.", "系统安装程序不可用，请手动下载。"),
        Status::Ready(..) if s.update_busy => l.choose("Pause replay, finish work and edits, then check that the library saved before retrying.", "请暂停回放，完成任务、导出和编辑，确认任务库保存正常后重试。"),
        Status::Ready(..) if s.pending.scheduled() => l.choose("Verified. GNSScope will install this update when you quit if no work is pending.", "验证通过。没有待处理工作时，退出应用将自动安装更新。"),
        Status::Ready(..) => l.choose("Verified. Back up the run library before quitting to install the update.", "验证通过。请先备份解算任务库，再退出并安装更新。"),
    };
    let mut controls = row().flex_wrap().gap(RELATED_GAP);
    if ready {
        controls = controls.child(activate_control(
            button(t, "update-install", "Quit and install", true, false),
            |s: &mut SettingsWindow, _| s.install_update(),
        ));
    } else if offer.is_some_and(|o| o.can_install())
        && !matches!(state, Status::Blocked(_, Failure::Install))
        && !downloading
    {
        controls = controls.child(activate_control(
            button(
                t,
                "update-download",
                if error { "Retry" } else { "Download update" },
                true,
                false,
            ),
            |s: &mut SettingsWindow, _| s.download_update(),
        ));
    } else if downloading && !cancelling {
        controls = controls.child(activate_control(
            button(t, "update-cancel", "Cancel download", false, false),
            |s: &mut SettingsWindow, _| s.cancel_download(),
        ));
    } else if !downloading && !matches!(state, Status::Installing) {
        controls = controls.child(activate_control(
            button(
                t,
                "update-check",
                if error { "Retry" } else { "Check for updates" },
                true,
                matches!(state, Status::Checking),
            ),
            |s: &mut SettingsWindow, _| s.check_now(),
        ));
    }
    let unverified = matches!(
        state,
        Status::Blocked(
            _,
            Failure::Integrity | Failure::Authenticity | Failure::Proof | Failure::RateLimit
        )
    );
    if matches!(state, Status::Failed | Status::InstallFailed) {
        controls = controls.child(link(
            t,
            "update-manual",
            "Official download",
            format!("{}/latest", updates::RELEASES),
        ));
    }
    if let Some(o) = offer
        && !downloading
    {
        controls = controls
            .child(link(
                t,
                "update-manual",
                if via_proxy && !unverified && o.download() != o.notes() {
                    "Download via gh-proxy"
                } else {
                    "Official download"
                },
                if unverified { o.notes() } else { o.download() },
            ))
            .child(activate_control(
                button(t, "update-later", "Later", false, false),
                |s: &mut SettingsWindow, tx| {
                    s.defer_update();
                    s.navigate(Section::General);
                    tx.focus_when_shown("settings-general", tx.by_keys());
                },
            ));
    }
    let status = if matches!(state, Status::Idle) {
        row()
            .flex_wrap()
            .center_y()
            .justify_between()
            .gap(RELATED_GAP)
            .child(
                col()
                    .gap(ITEM_GAP)
                    .child(
                        literal(updates::build_info(), UI_BODY, t.ink)
                            .key("update-status")
                            .wrap(),
                    )
                    .child(literal(message, BODY, t.quiet)),
            )
            .child(controls)
    } else {
        status_panel(s, t, offer, controls, message, error, cancelling)
    };
    let connection = choice(
        t,
        "update-route",
        &i18n::tr("Connection"),
        route,
        &[
            (Route::GitHub, "route-github", &i18n::tr("GitHub direct")),
            (Route::GhProxy, "route-gh-proxy", "gh-proxy"),
        ],
        |p, v| p.update_route = v,
    );
    let automatic = if cfg!(target_os = "macos") {
        l.choose("Download and verify in the background. Install and restart on quit when no work is pending.", "后台下载并验证，退出时安装并重启。有任务时推迟安装。")
    } else {
        l.choose(
            "Open the system installer on quit. Portable packages require manual installation.",
            "退出时打开系统安装程序。便携版需手动安装。",
        )
    };
    let disclosure = l.choose(
        "gh-proxy.com relays public checks, packages and attestations. GNSScope verifies the publisher locally.",
        "公开版本、安装包和来源证明由 gh-proxy.com 中转，发布者身份在本机验证。",
    );
    col()
        .key("settings-updates-page")
        .gap(if compact { RELATED_GAP } else { GROUP_GAP })
        .child(status)
        .child(divider(t))
        .child(connection)
        .children(via_proxy.then(|| {
            literal(disclosure, BODY, t.quiet)
                .key("proxy-disclosure")
                .wrap()
        }))
        .child(divider(t))
        .child(switch(
            t,
            "pref-auto-update",
            "Check at launch",
            "",
            s.prefs.auto_update,
            |p| p.auto_update = !p.auto_update,
        ))
        .child(switch(
            t,
            "pref-auto-install",
            "Download and install automatically",
            automatic,
            s.prefs.auto_install,
            |p| {
                p.auto_install = !p.auto_install;
                p.auto_update |= p.auto_install;
            },
        ))
}

fn status_panel(
    s: &SettingsWindow,
    t: Theme,
    offer: Option<&updates::Offer>,
    controls: El,
    message: &str,
    error: bool,
    cancelling: bool,
) -> El {
    let progress = match &s.update {
        Status::Downloading(_, p @ 1..=99, _) if !cancelling => Some(*p),
        _ => None,
    };
    col()
        .gap(RELATED_GAP)
        .child(
            literal(updates::build_info(), NAV_DETAIL, t.quiet)
                .key("update-build")
                .wrap(),
        )
        .children(offer.map(|o| {
            col()
                .gap(ITEM_GAP)
                .child(
                    row()
                        .center_y()
                        .gap(RELATED_GAP)
                        .flex_wrap()
                        .child(
                            literal(format!("GNSScope {}", o.tag), TITLE, t.ink)
                                .key("update-version")
                                .wrap(),
                        )
                        .child(link(t, "update-notes", "Release notes", o.notes())),
                )
                .children(
                    (!o.summary.is_empty()).then(|| literal(&o.summary, BODY, t.muted).wrap()),
                )
        }))
        .child(
            literal(
                progress.map_or_else(|| message.to_owned(), |p| format!("{message} {p}%")),
                UI_BODY,
                if error { t.danger } else { t.muted },
            )
            .key("update-status")
            .role("status")
            .wrap(),
        )
        .children(progress.map(|p| {
            row()
                .key("update-progress")
                .role("progressbar")
                .label(message)
                .range_value(p as f64, 0., 100.)
                .h(4.)
                .radius(2.)
                .fill(t.separator)
                .child(el().h_full().grow(p as f32).radius(2.).fill(t.cyan))
                .child(el().grow((100 - p) as f32))
        }))
        .child(controls)
        .children(
            s.link_failed
                .then(|| label("Could not open browser", UI_DETAIL, t.danger).role("status")),
        )
}
