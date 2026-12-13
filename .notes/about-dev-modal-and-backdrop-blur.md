# Modal Backdrop Blur & Static About Developer Modal

## Backdrop Fix & Window Blur

- **Root cause**: `DialogPrimitive` attached `.sc-dialog` to both `adw::Dialog` and its inner `gtk::Box`, while `.sc-dialog` set `background-color: var(--surface)`. Because Libadwaita's full-window `dialog` node wraps `floating-sheet > dimming` and `floating-sheet > sheet`, styling `dialog.sc-dialog` opaque filled the entire window behind open modals with `#1F2121`.
- **Fix (`gui/src/theme.rs`, `gui/src/tokens.rs`)**:
  - Kept `dialog.sc-dialog` transparent (`background-color: transparent`, no border/shadow).
  - Scoped the surface card styling to `dialog.sc-dialog floating-sheet > sheet` and standalone `box.sc-dialog`, while resetting inner `sheet box.sc-dialog` to avoid duplicate borders/shadows.
  - Tuned `--scrim-bg` (`rgba(18, 21, 22, 0.22)` light, `rgba(10, 12, 14, 0.42)` dark) on `floating-sheet > dimming` and added `.sc-window-blurred { filter: blur(8px); }` without a slow CSS transition.
- **Window wiring (`gui/src/window.rs`)**: Connected `window.connect_visible_dialog_notify` to toggle `"sc-window-blurred"` on `main_layout` whenever any `adw::Dialog` is presented.

## Static & Instant About Developer Modal

- **Bundled assets & profile (`gui/assets/developer-avatar.jpg`, `gui/src/palette.rs`)**:
  - Bundled the developer avatar (`include_bytes!("../assets/developer-avatar.jpg")`) and cached its decoded `gdk::Texture` in a `thread_local!` cell after first decode, rendered in a fixed `64×64` `adw::Avatar` (`custom_image`) inside a wide `DialogSize::Lg` (`600px`) modal card (`gui/src/tokens.rs`, `gui/src/components.rs`).
  - Updated `DeveloperProfile::snapshot()` with the saved profile details (`Lalit mukesh`, `@Lalitmukesh69`, `Berlin`, `IRM`, `lm3.tech`, `X @lalit73483`) and removed all `curl` / GitHub API / `DeveloperDialogState::Loading` / `Refresh` async machinery so `present_developer_dialog` opens synchronously in memory.
- **Test coverage (`gui/src/palette.rs`, `gui/src/theme.rs`)**: Updated dialog invariants and unit tests (`normalizes_developer_links_and_static_snapshot`, `bundled_developer_avatar_decodes_cleanly`, `dialog_invariants_hold_across_all_redesigned_dialogs`, `css_parses_cleanly_in_gtk`).
