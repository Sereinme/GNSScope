use crate::{Dock, State};
use serde::{Deserialize, Serialize};

const PERSONAL_LAYOUT_KEY: &str = "personal_layout";
pub(super) const COMPACT_WIDTH: f32 = 1080.;
const MIN_ANALYSIS_WIDTH: f32 = 550.;
pub(super) const RUNS_WIDTH: std::ops::RangeInclusive<f32> = 222. ..=360.;
pub(super) const CONFIG_WIDTH: std::ops::RangeInclusive<f32> = 250. ..=380.;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct SidebarLayout {
    pub runs_open: bool,
    pub configuration_open: bool,
    pub runs_width: f32,
    pub config_width: f32,
}

impl Default for SidebarLayout {
    fn default() -> Self {
        Self {
            runs_open: true,
            configuration_open: true,
            runs_width: 238.,
            config_width: 262.,
        }
    }
}

impl SidebarLayout {
    fn decode(json: &str) -> Option<Self> {
        let mut layout: Self = serde_json::from_str(json).ok()?;
        layout.runs_width = layout
            .runs_width
            .clamp(*RUNS_WIDTH.start(), *RUNS_WIDTH.end());
        layout.config_width = layout
            .config_width
            .clamp(*CONFIG_WIDTH.start(), *CONFIG_WIDTH.end());
        Some(layout)
    }
}

pub(super) struct FocusLayout {
    standard: SidebarLayout,
    dock: Dock,
}

impl State {
    pub(super) fn sidebar_layout(&self) -> SidebarLayout {
        SidebarLayout {
            runs_open: self.runs_open,
            configuration_open: self.configuration_open,
            runs_width: self.runs_width,
            config_width: self.config_width,
        }
    }

    fn apply_sidebars(&mut self, layout: SidebarLayout) {
        self.runs_open = layout.runs_open;
        self.configuration_open = layout.configuration_open;
        self.runs_width = layout.runs_width;
        self.config_width = layout.config_width;
    }

    pub(super) fn preset_sidebars(&self) -> (SidebarLayout, bool) {
        self.focus_layout.as_ref().map_or_else(
            || (self.sidebar_layout(), false),
            |focus| (focus.standard, true),
        )
    }

    pub(super) fn apply_preset_sidebars(&mut self, mut layout: SidebarLayout, focused: bool) {
        layout.runs_width = layout
            .runs_width
            .clamp(*RUNS_WIDTH.start(), *RUNS_WIDTH.end());
        layout.config_width = layout
            .config_width
            .clamp(*CONFIG_WIDTH.start(), *CONFIG_WIDTH.end());
        self.apply_sidebars(layout);
        self.focus_layout = focused.then_some(FocusLayout {
            standard: layout,
            dock: Dock::Analysis,
        });
        self.dock = Dock::Analysis;
    }

    pub(super) fn visible_sidebars(&self, compact: bool) -> (bool, bool) {
        if compact || self.focus_layout.is_some() {
            (self.dock == Dock::Runs, self.dock == Dock::Configuration)
        } else {
            (self.runs_open, self.configuration_open)
        }
    }

    pub(super) fn docked_sidebar_widths(&self, width: f32) -> (f32, f32) {
        if width < COMPACT_WIDTH {
            return (0., 0.);
        }
        let (runs, configuration) = self.visible_sidebars(false);
        let room = width - MIN_ANALYSIS_WIDTH;
        let left = if runs {
            // Keep the timeline's leading edge fixed when Configuration toggles.
            self.runs_width.min(room - *CONFIG_WIDTH.start())
        } else {
            0.
        };
        let right = if configuration {
            self.config_width.min(room - left)
        } else {
            0.
        };
        (left, right)
    }

    pub(super) fn focus_layout_action(&self) -> &'static str {
        if self.focus_layout.is_some() {
            "Exit focus layout"
        } else {
            "Enter focus layout"
        }
    }

    pub(super) fn toggle_focus_layout(&mut self) {
        self.shortcuts = false;
        if let Some(focus) = self.focus_layout.take() {
            // Run and comparison actions can open sidebars during a focus session.
            self.apply_sidebars(focus.standard);
            self.dock = focus.dock;
        } else {
            self.focus_layout = Some(FocusLayout {
                standard: self.sidebar_layout(),
                dock: self.dock,
            });
            self.dock = Dock::Analysis;
        }
    }

    fn restore_standard_layout(&mut self, layout: SidebarLayout) {
        self.focus_layout = None;
        self.apply_sidebars(layout);
        self.dock = Dock::Analysis;
        self.save_layout();
    }

    pub(super) fn reset_layout(&mut self) {
        self.restore_standard_layout(SidebarLayout::default());
    }

    pub(super) fn load_personal_layout(&mut self) {
        self.personal_layout = self
            .archive
            .as_ref()
            .and_then(|db| db.preference(PERSONAL_LAYOUT_KEY).ok().flatten())
            .and_then(|json| SidebarLayout::decode(&json));
    }

    pub(super) fn save_personal_layout(&mut self) {
        let layout = self
            .focus_layout
            .as_ref()
            .map_or_else(|| self.sidebar_layout(), |focus| focus.standard);
        let saved = (|| {
            let db = self.archive.as_ref().ok_or("Library unavailable")?;
            let json = serde_json::to_string(&layout)?;
            db.remember(PERSONAL_LAYOUT_KEY, &json)
        })();
        match saved {
            Ok(()) => {
                self.personal_layout = Some(layout);
                self.notice = Some("Personal layout saved".into());
            }
            Err(error) => {
                self.archive_error = Some(format!("Could not save personal layout · {error}"))
            }
        }
    }

    pub(super) fn restore_personal_layout(&mut self) {
        if let Some(layout) = self.personal_layout {
            self.restore_standard_layout(layout);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personal_layout_round_trips_and_clamps_panel_widths() {
        let standard = SidebarLayout {
            runs_open: false,
            runs_width: 312.,
            config_width: 293.,
            ..SidebarLayout::default()
        };
        let json = serde_json::to_string(&standard).unwrap();
        assert_eq!(SidebarLayout::decode(&json), Some(standard));
        let limits = SidebarLayout::decode(
            r#"{"runs_open":false,"configuration_open":true,"runs_width":10,"config_width":500}"#,
        )
        .unwrap();
        assert_eq!((limits.runs_width, limits.config_width), (222., 380.));
        assert_eq!(SidebarLayout::decode("{}"), None);
    }
}
