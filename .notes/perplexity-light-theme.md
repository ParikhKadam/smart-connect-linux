# GTK app: Perplexity Light Mode token-driven theme

## What
Added a Perplexity-inspired light theme to `smartconnect-gui` without changing any layout, features, or behavior, backed entirely by semantic CSS custom properties and Rust palette tokens so a dark theme can be added later without modifying component styles:

- **Palette & semantic tokens ([`gui/src/tokens.rs`](../gui/src/tokens.rs)):**
  - Warm off-white canvas (`--bg: #FCFCF9`) for pages, sidebar, and header bar.
  - Pure white (`--surface: #FFFFFF`) for cards, inputs, popovers, and dialogs; `#F5F5F5` (`--sunken`) for hover and sunken fills; `#E8E6E1` (`--active-fill`) for active nav items and selected segments.
  - Primary text `#121516` (`--text`) and secondary/muted text & monochrome icons `#5D5F5F` (`--text-muted`).
  - Flat `1px` `#D1D1CD` (`--border`) outer borders and `#E8E6E1` (`--border-subtle`) inner dividers instead of drop shadows, keeping a subtle shadow (`--shadow-popover`) only on floating popovers, menus, and dialogs.
  - Sparing True Turquoise accent (`--accent: #20808D`, `--accent-hover: #1A6872`) restricted to primary buttons, active/selected states, links, `2px` focus rings (`outline-offset: 2px`), and live-status indicators.
  - Added `ThemePalette` (`LIGHT_THEME`, `active_palette()`) for Cairo drawing surfaces (`crosscontrol.rs`, `brand_mark()` in `theme.rs`).
- **Component CSS, shapes, typography, spacing & motion ([`gui/src/theme.rs`](../gui/src/theme.rs), [`gui/src/window.rs`](../gui/src/window.rs), [`gui/src/components.rs`](../gui/src/components.rs), [`gui/src/palette.rs`](../gui/src/palette.rs), [`gui/src/display.rs`](../gui/src/display.rs), [`gui/src/updater.rs`](../gui/src/updater.rs), [`gui/src/crosscontrol.rs`](../gui/src/crosscontrol.rs)):**
  - Switched `AdwStyleManager` to `adw::ColorScheme::ForceLight` and refactored `CSS_COMPONENTS` to consume CSS variables only (zero hardcoded hex colors in component rules).
  - Enforced `Inter` (`"Inter", "Adwaita Sans", "Noto Sans", "Liberation Sans", sans-serif`) with weights `400` and `500` only, `12px`/`14px`/`16px` UI scale, `26px` page title (`<= 28px`) with negative letter-spacing, sentence-case labels (removed `.to_uppercase()` / `<b>` / `"ESC"`), and `font-feature-settings: "tnum" 1` for tabular stats.
  - Pill radii (`9999px`) on buttons, chips/keycaps/badges, search bars, switches, and `toggle-group` segmented controls; `12px` on text inputs; `16px` on cards, panels, popovers, and dialogs.
  - Monochrome `ModernIcon` strokes kept at `1.5px` and `16–20px` sizes.
  - Spacing on an 8px grid: `240px` sidebar, `36px` nav items (`HEIGHT_NAV_ITEM`), `56px` top bar, and `800px` max content width (`CONTENT_MAX_WIDTH`).
  - Minimal motion: `120ms` color/background transitions on hover, `180ms` panel/menu transitions without bounce, and `@media (prefers-reduced-motion: reduce)` disabling transitions and animations across all root/dialog/popover elements.

## How
- [`gui/src/tokens.rs`](../gui/src/tokens.rs): Defined `ThemePalette`, `LIGHT_THEME`, `active_palette()`, updated `CSS_TOKENS`, `HEIGHT_NAV_ITEM = 36`, `CONTENT_MAX_WIDTH = 800`, `CONTENT_PAD_HORIZ = 32`, and updated `verify_contrast_ratios`.
- [`gui/src/theme.rs`](../gui/src/theme.rs): Split `:root` tokens (`tokens::CSS_TOKENS`) from `CSS_COMPONENTS`, switched `apply_theme()` to `ForceLight` + `Inter`, added GTK4 CSS parser validation (`css_parses_cleanly_in_gtk`) and token-only checks (`css_contains_no_unsupported_web_properties`).
- [`gui/src/crosscontrol.rs`](../gui/src/crosscontrol.rs): Updated Cairo arrangement canvas to read `tokens::active_palette()` colors and `"Inter"` font.

## Why
- Separating semantic tokens (`--bg`, `--surface`, `--sunken`, `--active-fill`, `--border`, `--border-subtle`, `--text`, `--text-muted`, `--accent`, `--accent-hover`) from component selectors allows adding a dark theme later by swapping `:root` / class token overrides and `active_palette()` without touching component code.
