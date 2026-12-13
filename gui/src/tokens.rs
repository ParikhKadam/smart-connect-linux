//! Design System Tokens for Smart Connect (Light & Dark Modes).
//!
//! All colors live in `ThemePalette` and `:root` CSS custom properties (`--bg`, `--surface`,
//! `--raised`, `--sunken`, `--active-fill`, `--border`, `--border-subtle`, `--text`,
//! `--text-strong`, `--text-muted`, `--text-faint`, `--accent`, `--accent-hover`,
//! `--accent-deep`, `--success`, `--warning`, `--error`) so Light and Dark modes share the exact
//! same component CSS rules.

use std::sync::atomic::{AtomicBool, Ordering};

use gtk::gdk::RGBA;

/// Runtime palette mirror for Cairo drawing surfaces (e.g. `crosscontrol.rs`, `theme.rs`,
/// Appearance theme previews) that paint outside CSS.
#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub bg: (f64, f64, f64, f64),
    pub surface: (f64, f64, f64, f64),
    pub raised: (f64, f64, f64, f64),
    pub sunken: (f64, f64, f64, f64),
    pub active_fill: (f64, f64, f64, f64),
    pub border: (f64, f64, f64, f64),
    pub border_subtle: (f64, f64, f64, f64),
    pub text: (f64, f64, f64, f64),
    pub text_strong: (f64, f64, f64, f64),
    pub text_muted: (f64, f64, f64, f64),
    pub text_faint: (f64, f64, f64, f64),
    pub accent: (f64, f64, f64, f64),
    pub accent_hover: (f64, f64, f64, f64),
    pub accent_deep: (f64, f64, f64, f64),
    pub accent_tint: (f64, f64, f64, f64),
    pub success: (f64, f64, f64, f64),
    pub warning: (f64, f64, f64, f64),
    pub error: (f64, f64, f64, f64),
    pub danger: (f64, f64, f64, f64),
}

const fn rgb(r: u8, g: u8, b: u8) -> (f64, f64, f64, f64) {
    (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0)
}

const fn rgba(r: u8, g: u8, b: u8, a: f64) -> (f64, f64, f64, f64) {
    (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, a)
}

// ── Light Mode Palette (Perplexity Light) ───────────────────────────────────

pub const LIGHT_THEME: ThemePalette = ThemePalette {
    bg: rgb(0xFC, 0xFC, 0xF9),
    surface: rgb(0xFF, 0xFF, 0xFF),
    raised: rgb(0xF5, 0xF5, 0xF5),
    sunken: rgb(0xF5, 0xF5, 0xF5),
    active_fill: rgb(0xE8, 0xE6, 0xE1),
    border: rgb(0xD1, 0xD1, 0xCD),
    border_subtle: rgb(0xE8, 0xE6, 0xE1),
    text: rgb(0x12, 0x15, 0x16),
    text_strong: rgb(0x12, 0x15, 0x16),
    text_muted: rgb(0x5D, 0x5F, 0x5F),
    text_faint: rgb(0x5D, 0x5F, 0x5F),
    accent: rgb(0x20, 0x80, 0x8D),
    accent_hover: rgb(0x1A, 0x68, 0x72),
    accent_deep: rgb(0x15, 0x57, 0x60),
    accent_tint: rgba(0x20, 0x80, 0x8D, 0.08),
    success: rgb(0x20, 0x80, 0x8D),
    warning: rgb(0xB7, 0x79, 0x1F),
    error: rgb(0xC8, 0x3E, 0x3B),
    danger: rgb(0xC8, 0x3E, 0x3B),
};

// ── Dark Mode Palette ───────────────────────────────────────────────────────

pub const DARK_THEME: ThemePalette = ThemePalette {
    bg: rgb(0x10, 0x0E, 0x12),
    surface: rgb(0x1F, 0x21, 0x21),
    raised: rgb(0x26, 0x28, 0x28),
    sunken: rgb(0x26, 0x28, 0x28),
    active_fill: rgb(0x26, 0x28, 0x28),
    border: rgba(0xFF, 0xFF, 0xFF, 0.08),
    border_subtle: rgba(0xFF, 0xFF, 0xFF, 0.06),
    text: rgb(0xE0, 0xE0, 0xE0),
    text_strong: rgb(0xF7, 0xF7, 0xF8),
    text_muted: rgb(0x9A, 0x9D, 0x9D),
    text_faint: rgb(0x5D, 0x5F, 0x5F),
    accent: rgb(0x32, 0xB8, 0xC6),
    accent_hover: rgb(0x92, 0xDC, 0xE2),
    accent_deep: rgb(0x1A, 0x68, 0x72),
    accent_tint: rgba(0x32, 0xB8, 0xC6, 0.14),
    success: rgb(0x27, 0xCA, 0xE0),
    warning: rgb(0xF0, 0xB4, 0x35),
    error: rgb(0xE1, 0x06, 0x00),
    danger: rgb(0xE1, 0x06, 0x00),
};

static DARK_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn set_dark_active(dark: bool) {
    DARK_ACTIVE.store(dark, Ordering::Relaxed);
}

pub fn is_dark_active() -> bool {
    DARK_ACTIVE.load(Ordering::Relaxed)
}

pub fn active_palette() -> &'static ThemePalette {
    if is_dark_active() { &DARK_THEME } else { &LIGHT_THEME }
}

pub fn rgba_accent() -> RGBA {
    let (r, g, b, a) = active_palette().accent;
    RGBA::new(r as f32, g as f32, b as f32, a as f32)
}

pub fn rgba_text() -> RGBA {
    let (r, g, b, a) = active_palette().text;
    RGBA::new(r as f32, g as f32, b as f32, a as f32)
}

pub fn rgba_text_muted() -> RGBA {
    let (r, g, b, a) = active_palette().text_muted;
    RGBA::new(r as f32, g as f32, b as f32, a as f32)
}

// ── Dialog Sizing Tokens ────────────────────────────────────────────────────

pub const DIALOG_WIDTH_SM: i32 = 440;
pub const DIALOG_WIDTH_MD: i32 = 480;
pub const DIALOG_WIDTH_LG: i32 = 600;
pub const DIALOG_PAD: i32 = 24;
pub const RADIUS_DIALOG: i32 = 16;

// ── Spacing Tokens (8px grid) ───────────────────────────────────────────────

pub const SPACE_1: i32 = 4;
pub const SPACE_2: i32 = 8;
pub const SPACE_3: i32 = 12;
pub const SPACE_4: i32 = 16;
pub const SPACE_5: i32 = 20;
pub const SPACE_6: i32 = 24;
pub const SPACE_8: i32 = 32;
pub const SPACE_10: i32 = 40;
pub const SPACE_12: i32 = 48;

pub const SPACE_1_U: u32 = 4;
pub const SPACE_2_U: u32 = 8;
pub const SPACE_3_U: u32 = 12;
pub const SPACE_4_U: u32 = 16;
pub const SPACE_5_U: u32 = 20;
pub const SPACE_6_U: u32 = 24;
pub const SPACE_8_U: u32 = 32;
pub const SPACE_10_U: u32 = 40;
pub const SPACE_12_U: u32 = 48;

// ── Radii ───────────────────────────────────────────────────────────────────

pub const RADIUS_INPUT: i32 = 12;
pub const RADIUS_CARD: i32 = 16;
pub const RADIUS_PANEL: i32 = 16;
pub const RADIUS_CONTROL: i32 = 12;
pub const RADIUS_SURFACE: i32 = 16;
pub const RADIUS_AVATAR: i32 = 16;
pub const RADIUS_PILL: i32 = 9999;

// ── Sizing Tokens ───────────────────────────────────────────────────────────

pub const HEIGHT_HEADER: i32 = 56;
pub const WIDTH_SIDEBAR: i32 = 256;
pub const WIDTH_SIDEBAR_COLLAPSED: i32 = 64;

pub const HEIGHT_NAV_ITEM: i32 = 36;
pub const HEIGHT_ROW_DEFAULT: i32 = 56;
pub const HEIGHT_ROW_HELPER: i32 = 64;

pub const HEIGHT_BTN_SM: i32 = 32;
pub const HEIGHT_BTN_MD: i32 = 36;
pub const HEIGHT_BTN_DEFAULT: i32 = 40;
pub const MIN_WIDTH_ROW_BTN: i32 = 88;

pub const ICON_TILE_SIZE: i32 = 40;
pub const ICON_SIZE_NAV: i32 = 18;
pub const ICON_SIZE_ACTION: i32 = 16;
pub const ICON_STROKE_WIDTH: f64 = 1.5;

pub const CONTENT_MAX_WIDTH: i32 = 800;
pub const CONTENT_PAD_HORIZ: i32 = 32;
pub const CONTENT_PAD_TOP: i32 = 32;
pub const CONTENT_PAD_BOTTOM: i32 = 48;

pub const WINDOW_MIN_WIDTH: i32 = 960;
pub const WINDOW_MIN_HEIGHT: i32 = 600;

// ── GTK4 CSS Token Definitions ──────────────────────────────────────────────

pub const CSS_LIGHT_COLORS: &str = r#"
:root {
  --bg: #FCFCF9;
  --surface: #FFFFFF;
  --raised: #F5F5F5;
  --sunken: #F5F5F5;
  --active-fill: #E8E6E1;
  --seg-track-bg: #F5F5F5;
  --seg-active-bg: #FFFFFF;
  --border: #D1D1CD;
  --border-subtle: #E8E6E1;
  --text: #121516;
  --text-strong: #121516;
  --text-muted: #5D5F5F;
  --text-faint: #5D5F5F;
  --accent: #20808D;
  --accent-hover: #1A6872;
  --accent-deep: #155760;
  --accent-active: #155760;
  --accent-fg: #FFFFFF;
  --accent-tint: rgba(32, 128, 141, 0.08);
  --accent-border: rgba(32, 128, 141, 0.45);
  --success: #20808D;
  --success-tint: rgba(32, 128, 141, 0.10);
  --warning: #B7791F;
  --error: #C83E3B;
  --danger: #C83E3B;
  --danger-bg: rgba(200, 62, 59, 0.09);
  --danger-bg-hover: rgba(200, 62, 59, 0.16);
  --danger-fg: #C83E3B;
  --shadow-popover: 0 6px 20px rgba(18, 21, 22, 0.08), 0 1px 4px rgba(18, 21, 22, 0.05);
  --scrim-bg: rgba(18, 21, 22, 0.22);
  --shade-color: rgba(18, 21, 22, 0.06);
}
"#;

pub const CSS_DARK_COLORS: &str = r#"
:root {
  --bg: #100E12;
  --surface: #1F2121;
  --raised: #262828;
  --sunken: #262828;
  --active-fill: #262828;
  --seg-track-bg: #100E12;
  --seg-active-bg: #262828;
  --border: rgba(255, 255, 255, 0.08);
  --border-subtle: rgba(255, 255, 255, 0.06);
  --text: #E0E0E0;
  --text-strong: #F7F7F8;
  --text-muted: #9A9D9D;
  --text-faint: #5D5F5F;
  --accent: #32B8C6;
  --accent-hover: #92DCE2;
  --accent-deep: #1A6872;
  --accent-active: #1A6872;
  --accent-fg: #100E12;
  --accent-tint: rgba(50, 184, 198, 0.14);
  --accent-border: rgba(50, 184, 198, 0.45);
  --success: #27CAE0;
  --success-tint: rgba(39, 202, 224, 0.14);
  --warning: #F0B435;
  --error: #E10600;
  --danger: #E10600;
  --danger-bg: rgba(225, 6, 0, 0.16);
  --danger-bg-hover: rgba(225, 6, 0, 0.28);
  --danger-fg: #F7F7F8;
  --shadow-popover: 0 10px 28px rgba(0, 0, 0, 0.50), 0 2px 6px rgba(0, 0, 0, 0.35);
  --scrim-bg: rgba(10, 12, 14, 0.42);
  --shade-color: rgba(0, 0, 0, 0.32);
}
"#;

pub const CSS_SHARED_TOKENS: &str = r#"
:root {
  /* Typography Scale (12 / 14 / 16px UI + <=28px page title) */
  --font-sans: "Inter", "Adwaita Sans", "Noto Sans", "Liberation Sans", sans-serif;
  --text-sm: 12px;
  --text-md: 14px;
  --text-lg: 16px;
  --text-title: 26px;

  /* Sizing & Spacing (8px grid) */
  --header-height: 56px;
  --sidebar-width: 256px;
  --sidebar-collapsed-width: 64px;
  --nav-item-height: 36px;
  --content-max-width: 800px;

  /* Shape Radii */
  --radius-pill: 9999px;
  --radius-input: 12px;
  --radius-card: 16px;
  --radius-panel: 16px;

  /* Motion */
  --motion-hover: 120ms;
  --motion-panel: 180ms;

  /* Libadwaita / GTK4 System Token Mappings */
  --window-bg-color: var(--bg);
  --window-fg-color: var(--text);
  --view-bg-color: var(--bg);
  --view-fg-color: var(--text);
  --headerbar-bg-color: var(--bg);
  --headerbar-fg-color: var(--text);
  --headerbar-border-color: var(--border-subtle);
  --headerbar-backdrop-color: var(--bg);
  --sidebar-bg-color: var(--bg);
  --sidebar-fg-color: var(--text);
  --sidebar-backdrop-color: var(--bg);
  --sidebar-border-color: var(--border);
  --card-bg-color: var(--surface);
  --card-fg-color: var(--text);
  --dialog-bg-color: var(--surface);
  --dialog-fg-color: var(--text);
  --popover-bg-color: var(--surface);
  --popover-fg-color: var(--text);
  --border-color: var(--border);
  --accent-bg-color: var(--accent);
  --accent-fg-color: var(--accent-fg);
  --accent-color: var(--accent);
  --destructive-bg-color: var(--danger);
  --destructive-fg-color: var(--danger-fg);
  --destructive-color: var(--danger);
}
"#;

pub fn css_tokens(dark: bool) -> String {
    let colors = if dark { CSS_DARK_COLORS } else { CSS_LIGHT_COLORS };
    format!("{colors}\n{CSS_SHARED_TOKENS}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel_luminance((r, g, b, _): (f64, f64, f64, f64)) -> f64 {
        let adj = |c: f64| if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * adj(r) + 0.7152 * adj(g) + 0.0722 * adj(b)
    }

    fn contrast(c1: (f64, f64, f64, f64), c2: (f64, f64, f64, f64)) -> f64 {
        let l1 = rel_luminance(c1);
        let l2 = rel_luminance(c2);
        let lighter = l1.max(l2);
        let darker = l1.min(l2);
        (lighter + 0.05) / (darker + 0.05)
    }

    #[test]
    fn verify_contrast_ratios() {
        // Light mode checks
        let l = &LIGHT_THEME;
        assert!(contrast(l.text, l.bg) >= 15.0);
        assert!(contrast(l.text, l.surface) >= 17.0);
        assert!(contrast(l.text_muted, l.bg) >= 6.0);
        assert!(contrast(l.text_muted, l.surface) >= 6.0);
        assert!(contrast(l.text_muted, l.sunken) >= 5.5);
        assert!(contrast(l.text_muted, l.active_fill) >= 4.5);
        assert!(contrast(l.surface, l.accent) >= 4.5);
        assert!(contrast(l.surface, l.accent_hover) >= 6.0);
        assert!(contrast(l.accent, l.bg) >= 4.5);
        assert!(contrast(l.accent, l.surface) >= 4.5);

        // Dark mode checks
        let d = &DARK_THEME;
        assert!(contrast(d.text, d.bg) >= 13.0);
        assert!(contrast(d.text_strong, d.surface) >= 14.0);
        assert!(contrast(d.text_muted, d.bg) >= 6.0);
        assert!(contrast(d.text_muted, d.surface) >= 5.5);
        assert!(contrast(d.text_muted, d.raised) >= 4.5);
        // Dark accent (#32B8C6) uses near-black --bg (#100E12) as button fg
        assert!(contrast(d.bg, d.accent) >= 7.0);
        assert!(contrast(d.bg, d.accent_hover) >= 11.0);
        // Accent links/icons on dark bg & surface
        assert!(contrast(d.accent, d.bg) >= 7.0);
        assert!(contrast(d.accent, d.surface) >= 6.0);
    }
}
