//! Interface preferences are independent of receiver settings and immutable run snapshots.
use crate::{Archive, State, i18n, workbench};
use rune::{App, AppHandle, AppSpec, ColorScheme, Key, Tx, WindowOptions, WindowSpec};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    #[serde(rename = "zh-Hans")]
    Chinese,
}

impl Language {
    pub fn choose(self, english: &'static str, chinese: &'static str) -> &'static str {
        match self {
            Self::English => english,
            Self::Chinese => chinese,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Scheme {
    System,
    #[default]
    Dark,
    Light,
}
impl Scheme {
    pub fn native(self) -> ColorScheme {
        match self {
            Self::System => ColorScheme::System,
            Self::Dark => ColorScheme::Dark,
            Self::Light => ColorScheme::Light,
        }
    }
    pub fn is_light(self, system_dark: bool) -> bool {
        match self {
            Self::System => !system_dark,
            Self::Dark => false,
            Self::Light => true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Palette {
    #[default]
    Graphite,
    ClassicBlue,
}

impl Palette {
    pub fn accent_hex(self, accent: Accent, light: bool) -> &'static str {
        match (self, accent, light) {
            (Self::Graphite, Accent::Teal, true) => "#006b5e",
            (Self::Graphite, Accent::Teal, false) => "#69d9c2",
            _ => accent.hex(light),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Accent {
    #[default]
    Teal,
    Blue,
    Violet,
    Green,
    Rose,
}
impl Accent {
    pub fn hex(self, light: bool) -> &'static str {
        let (night, day) = match self {
            Self::Teal => ("#54d4db", "#00737d"),
            Self::Blue => ("#7cb4ff", "#2364ba"),
            Self::Violet => ("#bca3ff", "#6e46bc"),
            Self::Green => ("#78d9aa", "#13734c"),
            Self::Rose => ("#f6a3c8", "#ad386f"),
        };
        if light { day } else { night }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Preferences {
    pub language: Language,
    pub scheme: Scheme,
    pub palette: Palette,
    pub accent: Accent,
    pub startup_animation: bool,
    pub timeline_events: bool,
    pub restore_run: bool,
    pub auto_update: bool,
    pub update_route: crate::updates::Route,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Language::English,
            scheme: Scheme::Dark,
            palette: Palette::Graphite,
            accent: Accent::Teal,
            startup_animation: true,
            timeline_events: true,
            restore_run: true,
            auto_update: false,
            update_route: Default::default(),
        }
    }
}
impl Preferences {
    const KEY: &'static str = "interface";
    fn decode(current: Option<&str>, layout: Option<&str>) -> Self {
        if let Some(p) = current.and_then(|raw| serde_json::from_str(raw).ok()) {
            return p;
        }
        // Older builds stored the light/dark flag in the layout tuple.
        let old_light = layout
            .and_then(|raw| serde_json::from_str::<(bool, bool, bool, f32, f32)>(raw).ok())
            .is_some_and(|(_, _, light, _, _)| light);
        Self {
            scheme: if old_light {
                Scheme::Light
            } else {
                Scheme::Dark
            },
            ..Default::default()
        }
    }
    pub fn load(db: Option<&Archive>) -> Self {
        let get = |name| db.and_then(|db| db.preference(name).ok().flatten());
        Self::decode(get(Self::KEY).as_deref(), get("layout").as_deref())
    }
    fn save(self, db: Option<&Archive>) -> Result<(), String> {
        let db = db.ok_or_else(|| "Library unavailable".to_owned())?;
        let json = serde_json::to_string(&self).map_err(|e| e.to_string())?;
        db.remember(Self::KEY, &json).map_err(|e| e.to_string())
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Section {
    #[default]
    General,
    Appearance,
    Updates,
    About,
}

pub struct SettingsWindow {
    pub prefs: Preferences,
    pub failed: bool,
    archive: Option<Archive>,
    pub(crate) owner: Option<AppHandle<State>>,
    pub(crate) updater: Option<AppHandle<Self>>,
    pub update: crate::updates::Status,
    pub(crate) pending: crate::updates::Pending,
    pub(crate) update_request: u64,
    pub(crate) launch_update: bool,
    pub update_busy: bool,
    pub section: Section,
    pub copied: Option<bool>,
    pub link_failed: bool,
}
impl SettingsWindow {
    pub(crate) fn new() -> Self {
        Self {
            prefs: Preferences::default(),
            archive: None,
            owner: None,
            failed: false,
            updater: None,
            pending: Default::default(),
            update_request: 0,
            launch_update: false,
            update: if crate::updates::previous_install_failed() {
                crate::updates::Status::InstallFailed
            } else {
                crate::updates::Status::Idle
            },
            update_busy: false,
            section: if crate::updates::previous_install_failed() {
                Section::Updates
            } else {
                Section::General
            },
            copied: None,
            link_failed: false,
        }
    }
    pub fn navigate(&mut self, section: Section) {
        self.section = section;
        self.copied = None;
        self.link_failed = false;
    }
    fn sync(&mut self, prefs: Preferences, failed: bool, tx: &mut Tx) {
        let previous = self.prefs;
        self.failed = failed;
        self.prefs = prefs;
        self.update_preferences_changed(previous);
        // The settings frame can redraw before the workbench processes its update.
        if previous.language != prefs.language {
            i18n::install_native(prefs.language);
        }
        tx.set_color_scheme(prefs.scheme.native());
        tx.set_title(prefs.language.choose("Settings", "设置"));
    }
    pub fn change(&mut self, tx: &mut Tx, edit: impl FnOnce(&mut Preferences)) {
        let mut next = self.prefs;
        edit(&mut next);
        if next == self.prefs && !self.failed {
            return;
        }
        let failed = next.save(self.archive.as_ref()).is_err();
        self.sync(next, failed, tx);
        if let Some(owner) = &self.owner {
            owner.update(move |s, tx| {
                let language_changed = s.ui.language != next.language;
                s.ui = next;
                tx.set_color_scheme(next.scheme.native());
                if language_changed {
                    tx.set_title(
                        next.language
                            .choose("GNSScope · Signal Workbench", "GNSScope · 信号工作台"),
                    );
                    #[cfg(target_os = "macos")]
                    s.localize_menus();
                }
            });
        }
    }
}

// Rune 75cb4df only searches visible windows for scripted waits. A capture
// targeting Settings starts without the workbench that normally opens it.
fn settings_capture(args: &rune::tooling::Args) -> bool {
    args.headless() && args.window.as_deref() == Some("settings")
}

pub fn attach(
    app: &mut App<State>,
    prefs: Preferences,
    archive: Option<Archive>,
    pending: crate::updates::Pending,
) -> AppHandle<SettingsWindow> {
    let owner = app.handle();
    let mut spec = AppSpec::new(
        prefs.language.choose("Settings", "设置"),
        (744., 488.),
        SettingsWindow::new,
        workbench::preferences_view::view,
    );
    spec.min_size = Some((490., 400.));
    if cfg!(any(target_os = "windows", target_os = "linux")) {
        spec.families = crate::typography::FAMILIES;
    }
    spec.on_key = Some(|_, e, tx| match e.key {
        Key::Escape | Key::Command('w') => {
            tx.close_window();
            true
        }
        _ => false,
    });
    let child = App::new(spec).color_scheme(prefs.scheme.native());
    let updater = child.handle();
    let child = child.init(move || SettingsWindow {
        prefs,
        archive,
        owner: Some(owner),
        updater: Some(updater),
        pending,
        ..SettingsWindow::new()
    });
    let child = WindowSpec::from_app("settings", child).options(WindowOptions {
        visible: settings_capture(&rune::tooling::Args::parse()),
        ..Default::default()
    });
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let child = child.titlebar(workbench::TITLEBAR);
    app.window(child).0
}

#[cfg(target_os = "macos")]
pub fn menu_item(language: Language) -> rune::MenuItem<State> {
    rune::MenuItem::new(
        language.choose("Settings…", "设置…"),
        |s: &mut State, _| s.open_preferences(),
    )
    .id("settings")
    .key_equivalent("cmd+comma".parse().expect("valid settings shortcut"))
}

impl State {
    pub fn open_preferences(&mut self) {
        self.launch = None;
        self.shortcuts = false;
        if let Some(window) = &self.preferences_window {
            window.open();
        }
    }
    #[cfg(target_os = "macos")]
    fn localize_menus(&self) {
        if let Some(handle) = &self.handle
            && let Err(e) = handle.set_menu([menu_item(self.ui.language)])
        {
            eprintln!("Could not update Settings menu: {e}");
        }
    }
    pub fn toggle_theme(&mut self, currently_light: bool) {
        self.ui.scheme = if currently_light {
            Scheme::Dark
        } else {
            Scheme::Light
        };
        let prefs = self.ui;
        let error = prefs.save(self.archive.as_ref()).err();
        let failed = error.is_some();
        if let Some(e) = error {
            self.archive_error = Some(format!("Could not save settings · {e}"));
        }
        if let Some(main) = &self.handle {
            main.set_color_scheme(prefs.scheme.native());
        }
        if let Some(window) = &self.preferences_window {
            window.update(move |state, tx| {
                state.sync(prefs, failed, tx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_headless_settings_target_starts_with_settings_visible() {
        let mut args = rune::tooling::Args::default();
        assert!(!settings_capture(&args));
        args.window = Some("settings".into());
        assert!(!settings_capture(&args));
        args.script = Some("actions.json".into());
        assert!(settings_capture(&args));
        args.native = true;
        assert!(!settings_capture(&args));
        args.native = false;
        args.window = Some("main".into());
        assert!(!settings_capture(&args));
        args.window = None;
        assert!(!settings_capture(&args));
    }

    #[test]
    fn legacy_light_theme_is_preserved_until_overridden() {
        let layout = Some("[true,false,true,238,262]");
        assert_eq!(Preferences::decode(None, layout).scheme, Scheme::Light);
        assert_eq!(
            Preferences::decode(Some("{\"scheme\":\"Dark\"}"), layout).scheme,
            Scheme::Dark
        );
        assert_eq!(
            Preferences::decode(Some("broken"), layout).scheme,
            Scheme::Light
        );
    }
    #[test]
    fn system_theme_and_stored_preferences() {
        let ui = Preferences {
            language: Language::Chinese,
            scheme: Scheme::System,
            palette: Palette::ClassicBlue,
            accent: Accent::Violet,
            startup_animation: false,
            timeline_events: false,
            restore_run: false,
            auto_update: true,
            update_route: crate::updates::Route::GhProxy,
        };
        assert!(ui.scheme.is_light(false));
        assert!(!ui.scheme.is_light(true));
        let saved = serde_json::to_string(&ui).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&saved).unwrap()["palette"],
            "ClassicBlue"
        );
        assert_eq!(Preferences::decode(Some(&saved), None), ui);
        assert_eq!(
            Preferences::decode(Some("{}"), None),
            Preferences::default()
        );
    }

    #[test]
    fn older_interface_settings_keep_their_choices_and_default_to_graphite() {
        let ui = Preferences::decode(
            Some(
                r#"{"language":"zh-Hans","scheme":"Light","accent":"Blue","startup_animation":false,"timeline_events":false,"restore_run":false}"#,
            ),
            None,
        );
        assert_eq!(
            ui,
            Preferences {
                language: Language::Chinese,
                scheme: Scheme::Light,
                accent: Accent::Blue,
                startup_animation: false,
                timeline_events: false,
                restore_run: false,
                ..Preferences::default()
            }
        );
        assert_eq!(ui.palette, Palette::Graphite);
    }

    #[test]
    fn settings_keyboard_navigation_and_update_consent_survive_restart() {
        use rune::{Env, KeyEvent, Runtime};
        let dir = tempfile::tempdir().unwrap();
        let db = Archive::at(dir.path().join("test.sqlite3")).unwrap();
        for initial in [false, true] {
            let state = SettingsWindow {
                prefs: Preferences::load(Some(&db)),
                archive: Some(db.clone()),
                ..SettingsWindow::new()
            };
            assert_eq!(state.prefs.auto_update, initial);
            let mut rt = Runtime::new(
                state,
                workbench::preferences_view::view,
                (490., 400.),
                Env::new(true, 2.),
            );
            rt.set_full_keyboard_access(true);
            rt.frame(0.);
            for (control, key, section) in [
                ("settings-general", Key::Down, Section::Appearance),
                ("settings-appearance", Key::Down, Section::Updates),
                ("pref-auto-update", Key::Text(" ".into()), Section::Updates),
                ("settings-about", Key::Enter, Section::About),
                ("settings-about", Key::Home, Section::General),
            ] {
                rt.update(move |_, tx| tx.focus(control, true));
                rt.frame(0.2);
                assert_eq!(rt.presented_focus_key(), Some(control));
                let event = KeyEvent {
                    key,
                    mods: Default::default(),
                };
                rt.key(event.clone());
                rt.key_up(event);
                rt.frame(0.2);
                assert_eq!(rt.state.section, section);
                if section == Section::About {
                    for item in [
                        "about-copy",
                        "about-author",
                        "about-repository",
                        "about-notes",
                        "about-updates",
                    ] {
                        assert!(
                            rt.elements()
                                .iter()
                                .any(|e| e.key.as_deref() == Some(item) && e.focusable)
                        );
                    }
                }
            }
            assert!(!rt.state.failed);
            assert_eq!(Preferences::load(Some(&db)).auto_update, !initial);
        }
    }

    #[test]
    fn about_activates_exactly_one_link_and_copies_version_only_on_request() {
        use rune::{Env, KeyEvent, Runtime};
        fn activate(rt: &mut Runtime<SettingsWindow>, key: &'static str, press: Key) {
            rt.update(move |_, tx| tx.focus(key, true));
            rt.frame(0.2);
            assert_eq!(rt.presented_focus_key(), Some(key));
            let event = KeyEvent {
                key: press,
                mods: Default::default(),
            };
            rt.key(event.clone());
            rt.key_up(event);
            for _ in 0..4 {
                rt.frame(0.1);
            }
        }

        for language in [Language::English, Language::Chinese] {
            let mut settings = SettingsWindow::new();
            settings.prefs.language = language;
            settings.navigate(Section::About);
            let mut rt = Runtime::new(
                settings,
                workbench::preferences_view::view,
                (490., 400.),
                Env::new(true, 2.),
            );
            let clipboard = rune::clipboard::memory();
            rt.use_clipboard(&clipboard);
            rt.set_full_keyboard_access(true);
            rt.frame(0.);
            rt.frame(0.2);
            assert!(rt.take_url_requests().is_empty());
            assert_eq!(clipboard.revision(), 0);
            let notes = if env!("CARGO_PKG_VERSION_PRE").is_empty() {
                format!(
                    "{}/tag/v{}",
                    crate::updates::RELEASES,
                    env!("CARGO_PKG_VERSION")
                )
            } else {
                crate::updates::RELEASES.to_string()
            };
            rt.update(|s, _| s.link_failed = true);
            rt.frame(0.2);
            assert!(rt.find("about-error").is_some());
            for (key, press, url) in [
                ("about-author", Key::Enter, "https://github.com/Sereinme"),
                (
                    "about-repository",
                    Key::Text(" ".into()),
                    "https://github.com/Sereinme/GNSScope",
                ),
                ("about-notes", Key::Enter, notes.as_str()),
            ] {
                activate(&mut rt, key, press);
                assert_eq!(rt.take_url_requests(), [url]);
                assert!(!rt.state.link_failed);
                assert_eq!(rt.state.section, Section::About);
            }
            rt.update(|s, _| s.link_failed = true);
            clipboard.fail_writes(Some("unavailable"));
            activate(&mut rt, "about-copy", Key::Enter);
            assert_eq!(rt.state.copied, Some(false));
            assert!(!rt.state.link_failed);
            assert!(rt.find("about-error").is_some());
            clipboard.fail_writes(None);
            activate(&mut rt, "about-copy", Key::Text(" ".into()));
            assert_eq!(rt.state.copied, Some(true));
            assert!(rt.find("about-error").is_none());
            let controls = rt.elements();
            let copy = controls
                .iter()
                .find(|e| e.key.as_deref() == Some("about-copy"))
                .unwrap();
            assert_eq!(
                copy.label.as_deref(),
                Some(language.choose("Copy version info", "复制版本信息"))
            );
            assert_eq!(
                clipboard.text().unwrap().as_str(),
                crate::updates::build_info()
            );
            assert_eq!(clipboard.revision(), 1);
            activate(&mut rt, "about-updates", Key::Enter);
            assert_eq!(rt.state.section, Section::Updates);
            assert_eq!(rt.presented_focus_key(), Some("settings-updates"));
            assert!(rt.take_url_requests().is_empty());
            assert!(!rt.state.update_busy);
        }
    }

    #[test]
    fn about_icons_press_their_link_and_respect_reduced_motion() {
        use rune::{Env, Runtime};

        for reduced in [false, true] {
            let mut rt = Runtime::new(
                SettingsWindow {
                    section: Section::About,
                    ..SettingsWindow::new()
                },
                workbench::preferences_view::view,
                (490., 400.),
                Env::new(true, 2.),
            );
            rt.set_system_reduced_motion(reduced);
            rt.frame(0.);
            rt.frame(0.2);
            for (key, url) in [
                ("about-author", "https://github.com/Sereinme"),
                ("about-repository", "https://github.com/Sereinme/GNSScope"),
            ] {
                let (x, y) = rt.find(&format!("{key}-icon")).unwrap();
                let feedback = |rt: &Runtime<SettingsWindow>| {
                    let item = rt
                        .elements()
                        .into_iter()
                        .find(|e| e.key.as_deref() == Some(key))
                        .unwrap();
                    (item.scale, item.press)
                };
                rt.pointer_down(x, y);
                rt.frame(0.1);
                let (scale, press) = feedback(&rt);
                assert_eq!(press, 1.);
                assert_eq!(scale < 1., !reduced);
                assert!(rt.take_url_requests().is_empty());
                rt.pointer_up(x, y);
                rt.frame(0.);
                rt.frame(0.2);
                assert_eq!(feedback(&rt), (1., 0.));
                assert_eq!(rt.take_url_requests(), [url]);
            }
        }
    }

    #[test]
    fn settings_can_retry_an_unsaved_choice_without_reentering_it() {
        use rune::{Env, Runtime};
        let dir = tempfile::tempdir().unwrap();
        let db = Archive::at(dir.path().join("retry.sqlite3")).unwrap();
        let mut rt = Runtime::new(
            SettingsWindow::new(),
            workbench::preferences_view::view,
            (490., 400.),
            Env::new(true, 2.),
        );
        rt.frame(0.);
        rt.update(|s, tx| s.change(tx, |p| p.language = Language::Chinese));
        rt.frame(0.2);
        assert!(rt.state.failed);
        assert_eq!(Preferences::load(Some(&db)).language, Language::English);
        rt.state.archive = Some(db.clone());
        let (x, y) = rt.find("settings-retry").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.2);
        assert!(!rt.state.failed && rt.find("settings-retry").is_none());
        assert_eq!(Preferences::load(Some(&db)).language, Language::Chinese);
    }

    #[test]
    fn legacy_install_flag_does_not_override_the_launch_check_or_route() {
        let ui = Preferences::decode(Some(r#"{"auto_update":true}"#), None);
        assert!(ui.auto_update);
        assert_eq!(ui.update_route, crate::updates::Route::GitHub);
        for enabled in [false, true] {
            for install in [false, true] {
                let json = serde_json::json!({"auto_update":enabled,"auto_install":install,"update_route":"GhProxy"});
                let ui = Preferences::decode(Some(&json.to_string()), None);
                assert_eq!(ui.auto_update, enabled);
                assert_eq!(ui.update_route, crate::updates::Route::GhProxy);
                assert!(
                    serde_json::to_value(ui)
                        .unwrap()
                        .get("auto_install")
                        .is_none()
                );
            }
        }
    }

    #[test]
    fn palette_choices_fit_the_minimum_settings_window_in_both_languages() {
        use rune::{ChromeInsets, Env, Runtime};

        for (language, title) in [
            (Language::English, "Classic blue"),
            (Language::Chinese, "经典蓝"),
        ] {
            let state = SettingsWindow {
                section: Section::Appearance,
                prefs: Preferences {
                    language,
                    scheme: Scheme::System,
                    ..Preferences::default()
                },
                ..SettingsWindow::new()
            };
            let mut rt = Runtime::new(
                state,
                workbench::preferences_view::view,
                (490., 400.),
                Env::new(true, 2.),
            );
            let mut chrome = ChromeInsets::default();
            chrome.leading = 76.;
            chrome.height = workbench::TITLEBAR_HEIGHT;
            chrome.top = 20.;
            rt.set_chrome_insets(chrome);
            rt.frame(0.);
            let before = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("settings-window"))
                .unwrap()
                .fill;
            let bar = rt.presented("settings-titlebar").unwrap().0;
            assert_eq!(bar[1], chrome.top);
            let choices = rt.elements();
            for key in ["palette-graphite", "palette-classic-blue"] {
                let radio = choices
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key))
                    .unwrap();
                assert_eq!(radio.role, "radio");
                assert!(
                    radio.focusable && radio.visible[2..] == radio.rect[2..],
                    "{key}: {radio:?}"
                );
                if key == "palette-classic-blue" {
                    assert_eq!(radio.label.as_deref(), Some(title));
                }
            }

            let (x, y) = rt.find("palette-classic-blue").unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.2);
            assert_eq!(rt.state.prefs.palette, Palette::ClassicBlue);
            assert_eq!(rt.state.prefs.scheme, Scheme::System);
            rt.set_system_dark(false);
            rt.frame(0.2);
            let after = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("settings-window"))
                .unwrap()
                .fill;
            assert_ne!(after, before);
            assert_eq!(rt.state.prefs.palette, Palette::ClassicBlue);
        }
    }
}
