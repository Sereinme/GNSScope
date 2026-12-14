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
    pub accent: Accent,
    pub startup_animation: bool,
    pub timeline_events: bool,
    pub restore_run: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Language::English,
            scheme: Scheme::Dark,
            accent: Accent::Teal,
            startup_animation: true,
            timeline_events: true,
            restore_run: true,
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

pub struct SettingsWindow {
    pub prefs: Preferences,
    pub failed: bool,
    archive: Option<Archive>,
    owner: Option<AppHandle<State>>,
}
impl SettingsWindow {
    fn new() -> Self {
        Self {
            prefs: Preferences::default(),
            archive: None,
            owner: None,
            failed: false,
        }
    }
    fn sync(&mut self, prefs: Preferences, tx: &mut Tx) {
        self.prefs = prefs;
        tx.set_color_scheme(prefs.scheme.native());
        tx.set_title(prefs.language.choose("Settings", "设置"));
    }
    pub fn change(&mut self, tx: &mut Tx, edit: impl FnOnce(&mut Preferences)) {
        let mut next = self.prefs;
        edit(&mut next);
        if next == self.prefs && !self.failed {
            return;
        }
        self.failed = next.save(self.archive.as_ref()).is_err();
        self.sync(next, tx);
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
                    s.localize_menus();
                }
            });
        }
    }
}

pub fn attach(
    app: &mut App<State>,
    prefs: Preferences,
    archive: Option<Archive>,
) -> AppHandle<SettingsWindow> {
    let owner = app.handle();
    let mut spec = AppSpec::new(
        prefs.language.choose("Settings", "设置"),
        (548., 608.),
        SettingsWindow::new,
        workbench::preferences_view::view,
    );
    spec.min_size = Some((490., 400.));
    spec.on_key = Some(|_, e, tx| match e.key {
        Key::Escape | Key::Command('w') => {
            tx.close_window();
            true
        }
        _ => false,
    });
    let child = App::new(spec)
        .color_scheme(prefs.scheme.native())
        .init(move || SettingsWindow {
            prefs,
            archive,
            owner: Some(owner),
            failed: false,
        });
    let child = WindowSpec::from_app("settings", child).options(WindowOptions {
        visible: false,
        ..Default::default()
    });
    #[cfg(target_os = "macos")]
    let child = child.titlebar(rune::Titlebar::new(workbench::TITLEBAR_HEIGHT));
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
    pub fn localize_menus(&self) {
        i18n::install_native(self.ui.language);
        #[cfg(target_os = "macos")]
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
                state.failed = failed;
                state.sync(prefs, tx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            accent: Accent::Violet,
            startup_animation: false,
            timeline_events: false,
            restore_run: false,
        };
        assert!(ui.scheme.is_light(false));
        assert!(!ui.scheme.is_light(true));
        assert_eq!(
            Preferences::decode(Some(&serde_json::to_string(&ui).unwrap()), None),
            ui
        );
        assert_eq!(
            Preferences::decode(Some("{}"), None),
            Preferences::default()
        );
    }
}
