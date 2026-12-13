# GTK app: Integrated Settings page and Dark Mode theme

## What
Replaced the legacy `adw::PreferencesDialog`, Keyboard Shortcuts modal, and About modal in `smartconnect-gui` with a full integrated **Settings** view inside the main window (`General`, `Appearance`, `Service & diagnostics`, `Shortcuts`, `About`), plus a live **Dark Mode** palette alongside the existing Perplexity-inspired Light Mode:

- **Dark Mode tokens & live theme switching ([`gui/src/tokens.rs`](../gui/src/tokens.rs), [`gui/src/theme.rs`](../gui/src/theme.rs), [`gui/src/prefs.rs`](../gui/src/prefs.rs)):**
  - Added `DARK_THEME` and `CSS_DARK_COLORS` (`--bg: #100E12`, `--surface: #1F2121`, `--sunken: #262828`, `--border: rgba(255,255,255,.08)`, `--text: #E0E0E0`, `--text-strong: #F7F7F8`, `--text-muted: #9A9D9D`, `--text-faint: #5D5F5F`, `--accent: #32B8C6`, `--accent-hover: #92DCE2`, `--accent-deep: #1A6872`, `--success: #27CAE0`, `--warning: #F0B435`, `--error: #E10600`) with dark primary-button foreground `--accent-fg: #100E12`.
  - Added `AppearancePrefs` (`theme`: `"day" | "night" | "system"`, `sidebar_compact`: `bool`) to `Prefs`, loaded on startup in `gui/src/main.rs` via `theme::init_theme(...)` and switched live via `theme::set_theme_mode(...)`.
  - Added `StyleManager::connect_dark_notify` updates in `theme.rs` (`System` mode) and `crosscontrol.rs` (arrangement canvas redraw).
- **Integrated Settings page ([`gui/src/settings.rs`](../gui/src/settings.rs), [`gui/src/window.rs`](../gui/src/window.rs), [`gui/src/components.rs`](../gui/src/components.rs), [`gui/src/apps.rs`](../gui/src/apps.rs)):**
  - Left Settings navigation sidebar (`←` back button + `General`, `Appearance`, `Service & diagnostics`, `Shortcuts`, `About`), plus `Expanded | Compact` (`64px`) sidebar mode unified across the Workspace and Settings sidebars, the top-left sidebar toggle button (`Ctrl+B` / `Ctrl+\` / `F9`), and the `< 1000sp` breakpoint so collapsing switches into the compact icon rail (centered `18px` glyphs inside `40×40` `12px`-radius rounded-square buttons) and toggling back restores the `240px` expanded sidebar cleanly without ever hiding the Settings categories.
  - Aligned `icon_tile()` and `surface_row()` leading badges flush-left (`hexpand = false` on `icon_tile`) across the *Phone* **Continuity** surface and replaced the tall *Recent* list on *Apps* with a 3-column clickable tile grid (`.sc-recent-tile`, app icon + name).
  - `General`: startup (`Start at login`, `Keep running in background`) and updates (`Automatically check for updates`, `Software update` -> `Check now`).
  - `Appearance`: `Night mode` switch synced with `Day` / `Night` / `System` Cairo preview cards, plus `Sidebar` segmented control (`Expanded` / `Compact`).
  - `Service & diagnostics`: live `smartconnectd` status + pill (`Running` / `Connected` / `Starting`) or `Start` action, `App icon cache` (`Clear`), and `Configuration folder` (`Open`).
  - `Shortcuts`: `Navigation` and `Quick actions` keycap groups (including `Ctrl+B` bound to `win.toggle-sidebar`).
  - `About`: version check row, `Source code` link (`https://github.com/Lalitmukesh69/smartconnect-Linux`), and `Lalit mukesh` developer dialog trigger.
  - Replaced the modal Command Palette dialog with an inline interactive HeaderBar search input (`quick_entry`) and an anchored `gtk::Overlay` dropdown (`InlineCommandPalette` positioned dynamically via `get-child-position` to match `quick_box` width and seam edge-to-edge, supporting clicking in place, `Ctrl+K`, `Up`/`Down`/`Enter`, `Esc`, and click-outside dismissal) without shifting focus to a separate dialog; kept header bar free of any extra theme toggle beside the `...` menu. `Esc` or navigation tabs return cleanly from Settings to the workspace.

## How
- [`gui/src/settings.rs`](../gui/src/settings.rs): Implemented `SettingsView`, Cairo preview theme cards, segmented control, live diagnostics sync, and Settings GTK unit test (`settings_tabs_and_compact_toggle`).
- [`gui/src/window.rs`](../gui/src/window.rs): Swapped workspace and Settings sidebars/content via `sidebar_stack` and `content_stack`, added `SidebarNav::set_compact`, updated Command Palette and header bar, and removed modal Preferences/Shortcuts/About builders.
- [`gui/src/theme.rs`](../gui/src/theme.rs): Added `run_gtk_test` single-thread GTK dispatcher for unit tests (`css_parses_cleanly_in_gtk`, `dialog_invariants_hold_across_all_redesigned_dialogs`, `settings_tabs_and_compact_toggle`) and new Settings/Dark Mode styles & icons.

## Why
- Consolidates settings, appearance switching, live daemon diagnostics, shortcuts, and about details into a clean in-window view consistent with the token-driven Light and Dark design system without disrupting background daemon polling.
