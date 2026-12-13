# Top-Left Brand Logo & Headline Update

- **Dual-polarity top-left logo (`gui/assets/logo-topbar-light.png`, `gui/assets/logo-topbar-dark.png`)**:
  - Generated cropped `160×80` (`4×` for `40×20` / `44×22` logical `2:1`) transparent PNGs from `logo/Intertwined Logo and Tux Penguin.png` — black artwork for Light Mode and RGB-inverted white artwork for Dark Mode.
  - `theme::brand_logo_widget(22)` constrains the `gtk::Picture` to `44×22` using nested `adw::Clamp` widgets and registers a `WeakRef` updated by `reload_css(dark)` whenever the user toggles Day, Night, or System theme modes.
- **Title typography & sidebar width (`gui/src/window.rs`, `gui/src/theme.rs`, `gui/src/tokens.rs`)**:
  - Updated the sidebar header text from `"Smart Connect for Linux"` to `"Smart Connect"`.
  - Styled `.sc-brand-title` matching `.sc-settings-title` font family/weight/color at `17px` (`26px / 1.5 ≈ 17px`, `font-weight: 500`, `line-height: 22px`, `letter-spacing: -0.3px`, `color: var(--text-strong)`).
  - Widened `WIDTH_SIDEBAR` to `256px` so `"Smart Connect"` at `26px` sits beside the `44×22` logo with clean padding and zero truncation while keeping `WIDTH_SIDEBAR_COLLAPSED` at `64px`.
