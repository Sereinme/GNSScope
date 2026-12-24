use super::*;
use crate::updates::{self, Failure, Status};

fn icon() -> El {
    static ICON: std::sync::OnceLock<rune::Pixels> = std::sync::OnceLock::new();
    let pixels = ICON.get_or_init(|| {
        let icon = rune::image::png_rgba8(include_bytes!("../../../assets/GNSScope-256.png"))
            .expect("bundled application icon");
        let p = rune::Pixels::new();
        p.set(icon.width(), icon.height(), icon.into_raw());
        p
    });
    el().size(72., 72.).pixels(pixels)
}

fn link(t: Theme, key: &'static str, title: &'static str, url: String) -> El {
    activate_control(
        button(t, key, title, false, false),
        move |s: &mut SettingsWindow, tx| {
            s.link_failed = tx.open_url(&url).is_err();
        },
    )
}

pub(super) fn view(s: &SettingsWindow, t: Theme) -> El {
    let l = s.prefs.language;
    let state = &s.update;
    let offer = match state {
        Status::Available(o)
        | Status::Downloading(o, ..)
        | Status::Blocked(o, _)
        | Status::Ready(o) => Some(o),
        _ => None,
    };
    let notes = offer.map_or_else(|| updates::RELEASES.to_owned(), |o| o.notes());
    let copy = match s.copied {
        Some(true) => "Copied",
        Some(false) => "Copy failed",
        None => "Copy version info",
    };
    let header = row().center_y().gap(GROUP_GAP).child(icon()).child(
        col()
            .min_w(0.)
            .grow(1.)
            .gap(RELATED_GAP)
            .child(literal("GNSScope", TITLE, t.ink))
            .child(literal(updates::version_info(), MONO, t.muted).key("about-version"))
            .child(
                row()
                    .gap(ITEM_GAP)
                    .flex_wrap()
                    .child(activate_control(
                        button(t, "about-copy", copy, false, false),
                        |_: &mut SettingsWindow, tx| {
                            tx.copy_then(
                                updates::build_info(),
                                |s: &mut SettingsWindow, result, _| s.copied = Some(result.is_ok()),
                            );
                        },
                    ))
                    .child(link(t, "about-notes", "Release notes", notes)),
            ),
    );
    let ready = matches!(state, Status::Ready(..));
    let downloading = matches!(state, Status::Downloading(..));
    let cancelling = matches!(state, Status::Downloading(_, _, download) if download.cancelled());
    let error = matches!(
        state,
        Status::Failed | Status::InstallFailed | Status::Blocked(..)
    );
    let message = match state {
        Status::Idle => l.choose("Check GitHub for a newer stable release.", "检查 GitHub 上是否有新的正式版。"),
        Status::Checking => l.choose("Checking for updates…", "正在检查更新…"),
        Status::Installing => l.choose("Preparing to install…", "正在准备安装…"),
        Status::Current => l.choose("No newer stable release is available.", "当前没有更新的正式版。"),
        Status::Failed => l.choose("Could not check for updates. Check your connection and try again.", "无法检查更新，请检查网络后重试。"),
        Status::InstallFailed => l.choose("Could not install the update. Try again or use the official download.", "更新安装失败，请重试或使用官方下载。"),
        Status::Available(o) if !o.can_install() => l.choose("Use the official download for this installation. Keep a copy of the current version.", "当前安装方式请使用官方下载。请保留现有版本的副本。"),
        Status::Available(_) => l.choose("GNSScope will verify the package and publisher before installation.", "安装前会校验安装包和官方发布来源。"),
        Status::Downloading(..) if cancelling => l.choose("Cancelling download…", "正在取消下载…"),
        Status::Downloading(_, 100, _) => l.choose("Verifying the package and publisher…", "正在验证安装包和发行来源…"),
        Status::Downloading(..) => l.choose("Downloading…", "正在下载…"),
        Status::Blocked(_, Failure::Proof) => l.choose("Could not retrieve the release attestation. Retry or change connection.", "无法获取官方来源证明，请重试或切换更新线路。"),
        Status::Blocked(_, Failure::Integrity) => l.choose("Package size or SHA-256 mismatch. The package was discarded.", "安装包大小或 SHA-256 不符，已丢弃安装包。"),
        Status::Blocked(_, Failure::Download) => l.choose("Download failed. Check your connection and disk space.", "下载失败，请检查网络和剩余磁盘空间。"),
        Status::Blocked(_, Failure::Authenticity) => l.choose("Could not verify the release workflow. Installation stopped.", "无法验证官方发布工作流，已停止安装。"),
        Status::Blocked(_, Failure::Install) => l.choose("Cannot update this installation in place. Use the official download.", "当前安装位置无法直接更新，请使用官方下载。"),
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
            button(t, "update-download", "Download update", true, false),
            |s: &mut SettingsWindow, _| s.download_update(),
        ));
    } else if matches!(state, Status::Downloading(_, 0..=99, _)) && !cancelling {
        controls = controls.child(activate_control(
            button(t, "update-cancel", "Cancel download", false, false),
            |s: &mut SettingsWindow, _| s.cancel_download(),
        ));
    } else if !downloading {
        controls = controls.child(activate_control(
            button(
                t,
                "update-check",
                "Check for updates",
                true,
                matches!(state, Status::Checking),
            ),
            |s: &mut SettingsWindow, _| s.check_now(),
        ));
    }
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
            .child(link(t, "update-manual", "Official download", o.download()))
            .child(activate_control(
                button(t, "update-later", "Later", false, false),
                |s: &mut SettingsWindow, tx| {
                    s.update_busy = false;
                    s.about = false;
                    tx.focus_when_shown("settings-about", true);
                },
            ));
    }
    panel(t)
        .key("settings-about-page")
        .gap(GROUP_GAP)
        .child(header)
        .child(divider(t))
        .child(label("SOFTWARE UPDATE", SECTION, t.muted))
        .child(switch(
            t,
            "pref-auto-update",
            "Automatically check for updates",
            "Check at launch. Downloads and installation require confirmation.",
            s.prefs.auto_update,
            |p| p.auto_update = !p.auto_update,
        ))
        .children(offer.map(|o| {
            col()
                .gap(ITEM_GAP)
                .child(literal(format!("GNSScope {}", o.tag), TITLE, t.ink).key("update-version"))
                .child(
                    literal(
                        if o.summary.is_empty() {
                            l.choose(
                                "See Release notes for the list of changes.",
                                "请查看发行说明，了解本次更新内容。",
                            )
                        } else {
                            &o.summary
                        },
                        UI_DETAIL,
                        t.muted,
                    )
                    .wrap(),
                )
        }))
        .child(
            literal(
                match state {
                    Status::Downloading(_, p, _) if *p < 100 && !cancelling => {
                        format!("{message} {p}%")
                    }
                    _ => message.to_owned(),
                },
                UI_BODY,
                if error { t.danger } else { t.muted },
            )
            .key("update-status")
            .role("status")
            .wrap(),
        )
        .child(controls)
        .children(
            s.link_failed
                .then(|| label("Could not open browser", UI_DETAIL, t.danger).role("status")),
        )
}
