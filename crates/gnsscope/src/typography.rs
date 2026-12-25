// Rune resolves named families through the platform font registry. Quote the
// hidden CoreText family so it parses as a name in the CSS family list.
#[cfg(target_os = "macos")]
const SANS: &str = "'.SF NS', 'PingFang SC', Inter";

#[cfg(target_os = "windows")]
const SANS: &str = "'Segoe UI Variable Text', 'Segoe UI Variable', 'Segoe UI', 'Microsoft YaHei UI', 'Microsoft YaHei', Inter";

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const SANS: &str = "Cantarell, 'Noto Sans', Ubuntu, 'DejaVu Sans', 'Liberation Sans', 'Noto Sans CJK SC', 'Source Han Sans SC', 'WenQuanYi Zen Hei', Inter";

#[cfg(target_os = "macos")]
const MONOSPACE: &str = "ui-monospace, Inter";

#[cfg(target_os = "windows")]
const MONOSPACE: &str =
    "Consolas, 'Cascadia Mono', ui-monospace, 'Microsoft YaHei UI', 'Microsoft YaHei', Inter";

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const MONOSPACE: &str = "'DejaVu Sans Mono', 'Liberation Mono', 'Noto Sans Mono', ui-monospace, 'Noto Sans CJK SC', 'Source Han Sans SC', 'WenQuanYi Zen Hei', Inter";

// The native embedded set contains Inter only. Keep it as the last resort even
// for numeric text when the system registry supplies no monospace face.
pub(crate) const FAMILIES: (&str, &str) = (SANS, MONOSPACE);
use rune::tok::TextStyle;

pub(super) const MONO: TextStyle = TextStyle::new(12., 450.).mono().features("'tnum' 1");
// Keep the same advance as MONO in dense columns, including long GPS times.
pub(super) const READING: TextStyle = TextStyle::new(12., 600.).mono().features("'tnum' 1");
pub(super) const KEY_READING: TextStyle = TextStyle::new(14., 630.)
    .mono()
    .features("'tnum' 1")
    .lh(17.);
pub(super) const READING_LABEL: TextStyle = TextStyle::new(11.5, 450.).lh(16.);
pub(super) const CAPTION: TextStyle = TextStyle::new(10.5, 500.).mono().tracking(0.4);
pub(super) const BODY: TextStyle = TextStyle::new(12.5, 400.);
pub(super) const TITLE: TextStyle = TextStyle::new(14., 610.).tracking(-0.15);
pub(super) const SECTION: TextStyle = TextStyle::new(11., 500.).tracking(0.25);
pub(super) const UI_BODY: TextStyle = TextStyle::new(13., 400.);
pub(super) const UI_DETAIL: TextStyle = TextStyle::new(11.5, 400.);

// Keep navigation labels on the same baseline across the sidebar and page bar.
pub(super) const NAV_LABEL: TextStyle = TextStyle::new(13., 440.).lh(16.).tracking(-0.04);
pub(super) const NAV_ACTIVE: TextStyle = TextStyle::new(13., 530.).lh(16.).tracking(-0.04);
pub(super) const NAV_DETAIL: TextStyle = TextStyle::new(12., 440.).lh(16.).features("'tnum' 1");
