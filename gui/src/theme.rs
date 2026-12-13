//! Perplexity Light Mode design system (token-driven GTK4 CSS, Inter typography, and 1.5px stroke Cairo icons).

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{cairo, gdk};

/// Component CSS rules consuming semantic tokens (`var(--bg)`, `var(--surface)`, `var(--sunken)`,
/// `var(--active-fill)`, `var(--border)`, `var(--border-subtle)`, `var(--text)`, `var(--text-muted)`,
/// `var(--accent)`, `var(--accent-hover)`). No theme-specific hex literals live in component rules,
/// so a dark theme can be added later by swapping `:root` / class token overrides.
pub const CSS_COMPONENTS: &str = r#"
window.sc-root,
.sc-canvas,
.sc-dialog,
popover,
dialog,
toast {
  font-family: var(--font-sans);
}

window.sc-root .monospace,
.sc-dialog .monospace,
.sc-dialog-path-val {
  font-family: monospace;
  font-feature-settings: "tnum" 1;
}

window.sc-root,
.sc-canvas,
window.sc-root leaflet,
window.sc-root navigation-view,
window.sc-root toolbarview {
  background-color: var(--bg);
  background-image: none;
  color: var(--text);
}

/* Enforce weights 400 and 500 only (override Adwaita bold defaults) */
window.sc-root .heading,
window.sc-root .title-1,
window.sc-root .title-2,
window.sc-root .title-3,
window.sc-root .title-4,
window.sc-root preferencesgroup > box > label,
window.sc-root preferencesgroup list.boxed-list > row .title,
.sc-dialog .heading,
.sc-dialog .title-4,
.sc-dialog preferencesgroup > box > label,
.sc-dialog preferencesgroup list.boxed-list > row .title {
  font-weight: 500;
  color: var(--text-strong);
}

window.sc-root .dim-label,
.sc-dialog .dim-label {
  color: var(--text-muted);
  opacity: 1;
}

window.sc-root .caption,
.sc-dialog .caption {
  font-size: var(--text-sm);
}

window.sc-root .error,
.sc-dialog .error {
  color: var(--danger);
}

.sc-primary {
  color: var(--text-strong);
}

.sc-secondary,
.sc-muted {
  color: var(--text-muted);
}

.sc-highlight {
  color: var(--accent);
}

.sc-danger-text {
  color: var(--danger);
}

.sc-dimmed {
  opacity: 0.65;
}

.sc-mono {
  font-feature-settings: "tnum" 1;
}

.tabular-nums {
  font-feature-settings: "tnum" 1;
}

.sc-overline {
  font-size: var(--text-sm);
  font-weight: 500;
  color: var(--text-muted);
}

/* ── Top Header Bar (56px) & Sidebar (240px) ──────────────────────────────── */

window.sc-root headerbar.sc-header {
  background-color: var(--bg);
  background-image: none;
  border-bottom: 1px solid var(--border-subtle);
  box-shadow: none;
  min-height: 56px;
  padding-left: 16px;
  padding-right: 16px;
  color: var(--text);
}

window.sc-root headerbar.sc-header.sc-header-scrolled {
  border-bottom: 1px solid var(--border);
}

window.sc-root headerbar.sc-header windowcontrols button {
  min-width: 28px;
  min-height: 28px;
  margin: 0 4px;
  padding: 0;
  border-radius: var(--radius-pill);
  background-color: transparent;
  background-image: none;
  color: var(--text-muted);
  transition: background-color 120ms ease, color 120ms ease;
}

window.sc-root headerbar.sc-header windowcontrols button:hover {
  background-color: var(--sunken);
  color: var(--text);
}

.sc-sidebar {
  background-color: var(--bg);
  background-image: none;
  border-right: 1px solid var(--border);
  min-width: 256px;
  transition: min-width 180ms ease, width 180ms ease;
}

.sc-sidebar.collapsed {
  min-width: 64px;
}

.sc-sidebar.collapsed .sc-sidebar-header {
  padding-left: 10px;
  padding-right: 10px;
}

.sc-sidebar.collapsed .sc-sidebar-footer {
  padding: 12px;
}

.sc-sidebar.collapsed menubutton.sc-device-switcher > button {
  padding: 6px;
  min-height: 48px;
}

.sc-settings-title {
  font-size: var(--text-title);
  font-weight: 500;
  line-height: 32px;
  letter-spacing: -0.5px;
  color: var(--text-strong);
}

.sc-sidebar-header {
  background-color: var(--bg);
  background-image: none;
  border-bottom: 1px solid var(--border-subtle);
  min-height: 56px;
  padding-left: 16px;
  padding-right: 12px;
}

.sc-sidebar-footer {
  background-color: var(--bg);
  background-image: none;
  border-top: 1px solid var(--border-subtle);
  padding: 16px;
}

/* ── Sidebar Navigation Items (36px pill, active-fill token) ────────────────── */

window.sc-root button.sc-nav-item {
  background-color: transparent;
  background-image: none;
  border: 1px solid transparent;
  border-radius: var(--radius-pill);
  padding: 0 12px;
  min-height: 36px;
  color: var(--text-muted);
  box-shadow: none;
  transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
}

window.sc-root button.sc-nav-item:hover {
  background-color: var(--sunken);
  color: var(--text);
}

window.sc-root button.sc-nav-item .sc-nav-title {
  font-size: var(--text-md);
  font-weight: 400;
  color: var(--text-muted);
  transition: color 120ms ease;
}

window.sc-root button.sc-nav-item:hover .sc-nav-title {
  color: var(--text);
}

window.sc-root button.sc-nav-item .sc-vec-icon {
  color: var(--text-muted);
  transition: color 120ms ease;
}

window.sc-root button.sc-nav-item:hover .sc-vec-icon {
  color: var(--text);
}

window.sc-root button.sc-nav-item.active,
window.sc-root button.sc-nav-item.active:hover {
  background-color: var(--active-fill);
  border-color: transparent;
  color: var(--text);
  box-shadow: none;
}

window.sc-root button.sc-nav-item.active .sc-nav-title {
  font-weight: 500;
  color: var(--text-strong);
}

window.sc-root button.sc-nav-item.active .sc-vec-icon {
  color: var(--accent);
}

window.sc-root .sc-sidebar.collapsed button.sc-nav-item,
window.sc-root .sc-sidebar.collapsed button.sc-nav-item:hover,
window.sc-root .sc-sidebar.collapsed button.sc-nav-item.active,
window.sc-root .sc-sidebar.collapsed button.sc-nav-item.active:hover {
  padding: 0;
  min-width: 40px;
  min-height: 40px;
  border-radius: var(--radius-input);
}

window.sc-root button.sc-nav-item .sc-nav-count {
  font-feature-settings: "tnum" 1;
  font-size: var(--text-sm);
  font-weight: 500;
  color: var(--text-muted);
  background-color: var(--sunken);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-pill);
  padding: 1px 8px;
}

window.sc-root button.sc-nav-item.active .sc-nav-count {
  background-color: var(--surface);
  border-color: var(--border);
  color: var(--text);
}

window.sc-root button.sc-nav-item .sc-nav-shortcut {
  font-feature-settings: "tnum" 1;
  font-size: var(--text-sm);
  color: var(--text-muted);
  opacity: 0;
  transition: opacity 120ms ease;
}

window.sc-root button.sc-nav-item:hover .sc-nav-shortcut,
window.sc-root button.sc-nav-item:focus-visible .sc-nav-shortcut {
  opacity: 1;
}

.sc-nav-divider {
  min-height: 1px;
  background-color: var(--border-subtle);
  margin: 8px 12px;
}

/* ── Device Switcher ──────────────────────────────────────────────────────── */

window.sc-root button.sc-device-row,
window.sc-root menubutton.sc-device-switcher > button {
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-input);
  padding: 8px;
  min-height: 56px;
  color: var(--text);
  box-shadow: none;
  transition: background-color 120ms ease, border-color 120ms ease;
}

window.sc-root button.sc-device-row:hover,
window.sc-root menubutton.sc-device-switcher > button:hover {
  background-color: var(--sunken);
}

.sc-device-name {
  font-size: var(--text-md);
  font-weight: 500;
  color: var(--text);
}

.sc-device-status {
  font-size: var(--text-sm);
  font-weight: 400;
  color: var(--text-muted);
  font-feature-settings: "tnum" 1;
}

/* ── Buttons (All fully rounded pills, 120ms transitions, weights 400/500) ─ */

window.sc-root button.sc-btn-primary,
window.sc-root button.suggested-action,
.sc-dialog button.sc-btn-primary,
.sc-dialog button.suggested-action {
  background-color: var(--accent);
  background-image: none;
  color: var(--accent-fg);
  border: 1px solid var(--accent);
  border-radius: var(--radius-pill);
  font-weight: 500;
  font-size: var(--text-md);
  padding: 0 16px;
  min-height: 40px;
  box-shadow: none;
  transition: background-color 120ms ease, border-color 120ms ease;
}

window.sc-root button.sc-btn-primary label,
window.sc-root button.suggested-action label,
window.sc-root button.sc-btn-primary .sc-vec-icon,
window.sc-root button.suggested-action .sc-vec-icon,
window.sc-root button.sc-btn-primary image,
window.sc-root button.suggested-action image,
.sc-dialog button.sc-btn-primary label,
.sc-dialog button.suggested-action label,
.sc-dialog button.sc-btn-primary .sc-vec-icon,
.sc-dialog button.suggested-action .sc-vec-icon {
  color: var(--accent-fg);
}

window.sc-root button.sc-btn-primary:hover,
window.sc-root button.suggested-action:hover,
.sc-dialog button.sc-btn-primary:hover,
.sc-dialog button.suggested-action:hover {
  background-color: var(--accent-hover);
  border-color: var(--accent-hover);
  color: var(--accent-fg);
}

window.sc-root button.sc-btn-primary:active,
window.sc-root button.suggested-action:active,
.sc-dialog button.sc-btn-primary:active,
.sc-dialog button.suggested-action:active {
  background-color: var(--accent-active);
  border-color: var(--accent-active);
  color: var(--accent-fg);
}

window.sc-root button.sc-btn-primary:disabled,
window.sc-root button.suggested-action:disabled,
.sc-dialog button.sc-btn-primary:disabled,
.sc-dialog button.suggested-action:disabled {
  opacity: 0.45;
  background-color: var(--accent);
  border-color: var(--accent);
  color: var(--accent-fg);
}

window.sc-root button.sc-btn-secondary,
.sc-dialog button.sc-btn-secondary,
.sc-card button:not(.suggested-action):not(.destructive-action) {
  background-color: var(--surface);
  background-image: none;
  color: var(--text);
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  font-weight: 500;
  font-size: var(--text-md);
  padding: 0 16px;
  min-height: 40px;
  box-shadow: none;
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

window.sc-root button.sc-btn-secondary:hover,
.sc-dialog button.sc-btn-secondary:hover,
.sc-card button:not(.suggested-action):not(.destructive-action):hover {
  background-color: var(--sunken);
  border-color: var(--border);
  color: var(--text);
}

window.sc-root button.sc-btn-secondary:active,
.sc-dialog button.sc-btn-secondary:active {
  background-color: var(--active-fill);
}

window.sc-root button.sc-btn-secondary:disabled,
.sc-dialog button.sc-btn-secondary:disabled {
  opacity: 0.45;
}

window.sc-root button.sc-btn-row-action,
.sc-dialog button.sc-btn-row-action {
  min-width: 88px;
  min-height: 36px;
  font-size: var(--text-md);
  padding: 0 16px;
  border-radius: var(--radius-pill);
}

window.sc-root button.sc-btn-ghost,
.sc-dialog button.sc-btn-ghost,
window.sc-root button.flat:not(.sc-dialog-dev-handle):not(.sc-pop-item):not(.sc-seg-btn):not(.sc-theme-card):not(.sc-btn-surface-row),
.sc-dialog button.flat:not(.sc-dialog-dev-handle):not(.sc-pop-item):not(.sc-seg-btn):not(.sc-theme-card):not(.sc-btn-surface-row) {
  background-color: transparent;
  background-image: none;
  color: var(--text-muted);
  border: 1px solid transparent;
  border-radius: var(--radius-pill);
  font-weight: 500;
  font-size: var(--text-md);
  padding: 0 12px;
  min-height: 36px;
  box-shadow: none;
  transition: background-color 120ms ease, color 120ms ease;
}

window.sc-root button.sc-btn-ghost:hover,
.sc-dialog button.sc-btn-ghost:hover,
window.sc-root button.flat:not(.sc-dialog-dev-handle):not(.sc-pop-item):not(.sc-seg-btn):not(.sc-theme-card):not(.sc-btn-surface-row):hover,
.sc-dialog button.flat:not(.sc-dialog-dev-handle):not(.sc-pop-item):not(.sc-seg-btn):not(.sc-theme-card):not(.sc-btn-surface-row):hover {
  background-color: var(--sunken);
  color: var(--text-strong);
}

window.sc-root button.sc-btn-icon,
window.sc-root menubutton.sc-btn-icon > button,
window.sc-root button.flat.circular,
.sc-dialog button.sc-btn-icon {
  background-color: transparent;
  background-image: none;
  color: var(--text-muted);
  border: 1px solid transparent;
  border-radius: var(--radius-pill);
  padding: 0;
  min-width: 36px;
  min-height: 36px;
  box-shadow: none;
  transition: background-color 120ms ease, color 120ms ease;
}

window.sc-root button.sc-btn-icon:hover,
window.sc-root menubutton.sc-btn-icon > button:hover,
window.sc-root button.flat.circular:hover,
.sc-dialog button.sc-btn-icon:hover {
  background-color: var(--sunken);
  color: var(--text);
}

window.sc-root button.sc-btn-danger,
window.sc-root button.destructive-action,
.sc-dialog button.sc-btn-danger,
.sc-dialog button.destructive-action {
  background-color: var(--danger-bg);
  background-image: none;
  color: var(--danger-fg);
  border: 1px solid var(--danger);
  border-radius: var(--radius-pill);
  font-weight: 500;
  font-size: var(--text-md);
  padding: 0 16px;
  min-height: 40px;
  box-shadow: none;
  transition: background-color 120ms ease;
}

window.sc-root button.sc-btn-danger label,
window.sc-root button.destructive-action label,
.sc-dialog button.sc-btn-danger label,
.sc-dialog button.destructive-action label {
  color: var(--danger-fg);
}

window.sc-root button.sc-btn-danger:hover,
window.sc-root button.destructive-action:hover,
.sc-dialog button.sc-btn-danger:hover,
.sc-dialog button.destructive-action:hover {
  background-color: var(--danger-bg-hover);
}

button.sc-btn-control {
  min-height: 36px;
  border-radius: var(--radius-pill);
  padding: 0 16px;
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  color: var(--text-muted);
  box-shadow: none;
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

button.sc-btn-control:hover {
  background-color: var(--sunken);
  border-color: var(--border);
  color: var(--text);
}

button.sc-btn-control:active {
  background-color: var(--active-fill);
  border-color: var(--accent);
}

button.sc-btn-control .sc-btn-label {
  font-size: var(--text-md);
  font-weight: 400;
  color: var(--text-muted);
  transition: color 120ms ease;
}

button.sc-btn-control:hover .sc-btn-label {
  color: var(--text);
}

/* ── Links ────────────────────────────────────────────────────────────────── */

window.sc-root linkbutton,
.sc-dialog linkbutton,
button.sc-link {
  color: var(--accent);
  font-weight: 500;
  border-radius: var(--radius-pill);
  transition: color 120ms ease, background-color 120ms ease;
}

window.sc-root linkbutton:hover,
.sc-dialog linkbutton:hover,
button.sc-link:hover {
  color: var(--accent-hover);
  background-color: var(--sunken);
}

/* ── Monochrome Icons (16-20px, 1.5px stroke, secondary gray default) ─────── */

.sc-vec-icon {
  color: var(--text-muted);
}

window.sc-root image,
.sc-dialog image,
popover image {
  color: var(--text-muted);
}

.sc-icon-muted {
  color: var(--text-muted);
}

.sc-icon-highlight {
  color: var(--accent);
}

/* ── Cards, Surfaces & Inner Dividers (16px radius, 1px border tokens) ─────── */

.sc-surface,
.sc-bento,
.sc-stat-tile,
.sc-card {
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-card);
  box-shadow: none;
}

.sc-card {
  padding: 16px;
}

.sc-stat-tile {
  padding: 12px 16px;
}

flowbox.sc-surface,
listbox.sc-surface {
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-card);
  box-shadow: none;
  padding: 0;
}

flowbox.sc-surface > flowboxchild,
listbox.sc-list-flush > row {
  padding: 0;
  margin: 0;
  border-bottom: 1px solid var(--border-subtle);
  background-color: transparent;
  transition: background-color 120ms ease;
}

flowbox.sc-surface > flowboxchild:last-child,
listbox.sc-list-flush > row:last-child {
  border-bottom: none;
}

flowbox.sc-surface > flowboxchild:hover {
  background-color: var(--sunken);
}

box.sc-hairline,
separator {
  min-height: 1px;
  background-color: var(--border-subtle);
}

progressbar.sc-storage-bar trough {
  min-height: 4px;
  background-color: var(--active-fill);
  border-radius: var(--radius-pill);
}

progressbar.sc-storage-bar progress {
  background-color: var(--accent);
  border-radius: var(--radius-pill);
}

.sc-pref-group list.boxed-list,
window.sc-root preferencesgroup list.boxed-list,
.sc-dialog preferencesgroup list.boxed-list,
preferencesdialog list.boxed-list {
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-card);
  box-shadow: none;
}

.sc-pref-group list.boxed-list > row,
window.sc-root preferencesgroup list.boxed-list > row,
.sc-dialog preferencesgroup list.boxed-list > row,
preferencesdialog list.boxed-list > row {
  min-height: 56px;
  padding: 12px 16px;
  border-bottom: 1px solid var(--border-subtle);
  background-color: transparent;
  background-image: none;
  color: var(--text);
}

.sc-pref-group list.boxed-list > row:last-child,
window.sc-root preferencesgroup list.boxed-list > row:last-child,
.sc-dialog preferencesgroup list.boxed-list > row:last-child,
preferencesdialog list.boxed-list > row:last-child {
  border-bottom: none;
}

.sc-pref-group list.boxed-list > row .subtitle,
preferencesdialog list.boxed-list > row .subtitle {
  color: var(--text-muted);
  font-size: var(--text-sm);
}

.sc-row {
  min-height: 56px;
  padding: 12px 16px;
  border-bottom: 1px solid var(--border-subtle);
  background-color: transparent;
}

.sc-surface > *:last-child .sc-row,
.sc-surface > .sc-row:last-child,
.sc-surface.sc-row {
  border-bottom: none;
}

.sc-notif {
  padding: 16px;
}

.sc-row-interactive {
  transition: background-color 120ms ease;
}

.sc-row-interactive:hover {
  background-color: var(--sunken);
}

button.sc-btn-surface-row {
  background-color: transparent;
  background-image: none;
  border: none;
  border-radius: 0;
  padding: 0;
  box-shadow: none;
}

button.sc-btn-surface-row:hover .sc-row {
  background-color: var(--sunken);
}

/* ── Typography Scale (Inter, weights 400/500, 12/14/16px UI, <=28px title) ── */

.sc-page-title {
  font-size: var(--text-title);
  font-weight: 500;
  line-height: 32px;
  letter-spacing: -0.5px;
  color: var(--text-strong);
}

.sc-view-title {
  font-size: var(--text-lg);
  font-weight: 500;
  line-height: 24px;
  letter-spacing: -0.2px;
  color: var(--text-strong);
}

.sc-page-desc {
  font-size: var(--text-md);
  font-weight: 400;
  line-height: 20px;
  color: var(--text-muted);
}

.sc-section-title {
  font-size: var(--text-lg);
  font-weight: 500;
  line-height: 24px;
  color: var(--text-strong);
}

.sc-section-desc {
  font-size: var(--text-sm);
  font-weight: 400;
  line-height: 18px;
  color: var(--text-muted);
}

.sc-row-label,
.sc-row-title {
  font-size: var(--text-md);
  font-weight: 500;
  line-height: 20px;
  color: var(--text-strong);
}

.sc-row-helper,
.sc-meta-text,
.sc-stat-caption {
  font-size: var(--text-sm);
  font-weight: 400;
  line-height: 18px;
  color: var(--text-muted);
  font-feature-settings: "tnum" 1;
}

.sc-stat-label {
  font-size: var(--text-sm);
  font-weight: 500;
  color: var(--text-muted);
}

.sc-stat-value {
  font-feature-settings: "tnum" 1;
  font-size: var(--text-lg);
  font-weight: 500;
  line-height: 24px;
  color: var(--text-strong);
}

/* ── Settings Page: Theme Preview Cards, Segmented Control & Status Pill ───── */

.sc-seg-control {
  background-color: var(--seg-track-bg);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  padding: 3px;
}

window.sc-root .sc-seg-control button.toggle.sc-seg-btn,
.sc-seg-control button.toggle.sc-seg-btn {
  background-color: transparent;
  background-image: none;
  border: 1px solid transparent;
  border-radius: var(--radius-pill);
  color: var(--text-muted);
  font-size: var(--text-sm);
  font-weight: 500;
  min-height: 28px;
  min-width: 76px;
  padding: 0 14px;
  margin: 0;
  box-shadow: none;
  transition: background-color 120ms ease, color 120ms ease, border-color 120ms ease;
}

window.sc-root .sc-seg-control button.toggle.sc-seg-btn:hover,
.sc-seg-control button.toggle.sc-seg-btn:hover {
  background-color: transparent;
  color: var(--text-strong);
}

window.sc-root .sc-seg-control button.toggle.sc-seg-btn:checked,
.sc-seg-control button.toggle.sc-seg-btn:checked,
window.sc-root .sc-seg-control button.toggle.sc-seg-btn:checked:hover {
  background-color: var(--seg-active-bg);
  background-image: none;
  border-color: var(--border);
  color: var(--text-strong);
}

window.sc-root button.toggle.sc-theme-card,
button.toggle.sc-theme-card {
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-card);
  padding: 12px;
  box-shadow: none;
  transition: background-color 120ms ease, border-color 120ms ease;
}

window.sc-root button.toggle.sc-theme-card:hover,
button.toggle.sc-theme-card:hover {
  background-color: var(--raised);
}

window.sc-root button.toggle.sc-theme-card:checked,
button.toggle.sc-theme-card:checked {
  background-color: var(--surface);
  border: 1.5px solid var(--accent);
}

.sc-theme-card-label {
  font-size: var(--text-md);
  font-weight: 500;
  color: var(--text-strong);
}

window.sc-root button.toggle.sc-theme-card .sc-theme-card-check,
button.toggle.sc-theme-card .sc-theme-card-check {
  color: var(--accent);
}

.sc-status-pill-running {
  background-color: var(--success-tint);
  border: 1px solid var(--accent-border);
  border-radius: var(--radius-pill);
  padding: 4px 12px;
  color: var(--text-strong);
  font-size: var(--text-sm);
  font-weight: 500;
}

.sc-status-pill-stopped {
  background-color: var(--sunken);
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  padding: 4px 12px;
  color: var(--text-muted);
  font-size: var(--text-sm);
  font-weight: 500;
}

.sc-status-pill-dot {
  min-width: 8px;
  min-height: 8px;
  border-radius: var(--radius-pill);
  background-color: var(--success);
}

.sc-status-pill-dot-off {
  min-width: 8px;
  min-height: 8px;
  border-radius: var(--radius-pill);
  background-color: var(--text-faint);
}

/* ── Toggles & Segmented Controls (Pill shape, active-fill segment) ─────────── */

switch.sc-toggle,
window.sc-root switch,
.sc-dialog switch,
preferencesdialog switch {
  background-color: var(--active-fill);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  min-width: 40px;
  min-height: 24px;
  box-shadow: none;
  transition: background-color 120ms ease, border-color 120ms ease;
}

switch.sc-toggle > slider,
window.sc-root switch > slider,
.sc-dialog switch > slider,
preferencesdialog switch > slider {
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  min-width: 18px;
  min-height: 18px;
  margin: 2px;
  box-shadow: none;
  transition: all 120ms ease;
}

switch.sc-toggle:checked,
window.sc-root switch:checked,
.sc-dialog switch:checked,
preferencesdialog switch:checked {
  background-color: var(--accent);
  border-color: var(--accent);
}

switch.sc-toggle:checked > slider,
window.sc-root switch:checked > slider,
.sc-dialog switch:checked > slider,
preferencesdialog switch:checked > slider {
  background-color: var(--accent-fg);
  border-color: transparent;
}

window.sc-root toggle-group {
  background-color: var(--sunken);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  padding: 2px;
  box-shadow: none;
}

window.sc-root toggle-group > toggle {
  background-color: transparent;
  background-image: none;
  border: none;
  border-radius: var(--radius-pill);
  color: var(--text-muted);
  font-size: var(--text-md);
  font-weight: 400;
  min-height: 32px;
  padding: 0 14px;
  box-shadow: none;
  transition: background-color 120ms ease, color 120ms ease;
}

window.sc-root toggle-group > toggle:hover {
  background-color: var(--sunken);
  color: var(--text);
}

window.sc-root toggle-group > toggle:checked {
  background-color: var(--active-fill);
  color: var(--text);
  font-weight: 500;
}

/* ── Option Cards (16px radius, 1px border, teal selected border) ─────────── */

checkbutton.sc-option-card,
button.sc-option-card {
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-card);
  padding: 16px;
  box-shadow: none;
  transition: background-color 120ms ease, border-color 120ms ease;
}

checkbutton.sc-option-card:hover,
button.sc-option-card:hover {
  background-color: var(--sunken);
}

checkbutton.sc-option-card:checked,
button.sc-option-card:checked {
  background-color: var(--accent-tint);
  border: 1.5px solid var(--accent);
}

checkbutton.sc-option-card .sc-card-title,
button.sc-option-card .sc-card-title {
  font-size: var(--text-md);
  font-weight: 500;
  color: var(--text);
}

checkbutton.sc-option-card .sc-card-desc,
button.sc-option-card .sc-card-desc {
  font-size: var(--text-sm);
  font-weight: 400;
  color: var(--text-muted);
}

checkbutton.sc-option-card .sc-card-icon,
button.sc-option-card .sc-card-icon {
  color: var(--text-muted);
}

checkbutton.sc-option-card:checked .sc-card-icon,
button.sc-option-card:checked .sc-card-icon {
  color: var(--accent);
}

checkbutton.sc-option-card:disabled,
button.sc-option-card:disabled {
  opacity: 0.50;
}

/* ── Notice Banner & Live Status Indicators ───────────────────────────────── */

.sc-notice {
  background-color: var(--accent-tint);
  background-image: none;
  border: 1px solid var(--accent-border);
  border-radius: var(--radius-card);
  padding: 12px 16px;
  color: var(--text);
}

.sc-notice-text {
  font-size: var(--text-sm);
  font-weight: 400;
  line-height: 18px;
  color: var(--text);
}

.sc-dot-connected,
.sc-dot-online {
  background-color: var(--accent);
  border-radius: var(--radius-pill);
  box-shadow: none;
}

.sc-dot-connecting {
  background-color: var(--accent);
  opacity: 0.55;
  border-radius: var(--radius-pill);
  box-shadow: none;
}

.sc-dot-disconnected,
.sc-dot-offline {
  background-color: transparent;
  border: 1.5px solid var(--border);
  border-radius: var(--radius-pill);
  box-shadow: none;
}

.sc-dot-error {
  background-color: var(--danger);
  border-radius: var(--radius-pill);
  box-shadow: none;
}

.sc-status-label {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.sc-stat-col {
  padding: 16px;
  border-right: 1px solid var(--border-subtle);
}

.sc-stat-strip > *:last-child .sc-stat-col,
.sc-stat-strip > .sc-stat-col:last-child {
  border-right: none;
}

.sc-indicator-fill,
.sc-seg-on {
  background-color: var(--accent);
  border-radius: var(--radius-pill);
}

.sc-indicator-empty,
.sc-seg-off {
  background-color: var(--active-fill);
  border-radius: var(--radius-pill);
}

.sc-icon-tile,
.sc-icon-box,
.sc-icon-box-sm {
  min-width: 40px;
  min-height: 40px;
  border-radius: var(--radius-input);
  background-color: var(--sunken);
  border: 1px solid var(--border-subtle);
  color: var(--text-muted);
}

/* ── Chips, Badges, Keycaps (Pill shape) ──────────────────────────────────── */

.sc-kbd,
.sc-tag,
.sc-badge,
.sc-version-pill {
  font-feature-settings: "tnum" 1;
  font-size: var(--text-sm);
  font-weight: 500;
  padding: 2px 10px;
  border-radius: var(--radius-pill);
  background-color: var(--sunken);
  border: 1px solid var(--border);
  color: var(--text-muted);
}

.sc-tag-active,
.sc-version-pill.accent {
  background-color: var(--active-fill);
  border-color: var(--accent-border);
  color: var(--accent);
}

/* ── Inputs (12px radius, surface token) & Search Bars (Pill shape) ────────── */

entry.sc-input,
.sc-input,
window.sc-root entry:not(.sc-header-search-entry),
.sc-dialog entry:not(.sc-header-search-entry) {
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-input);
  color: var(--text);
  padding: 0 12px;
  min-height: 40px;
  font-size: var(--text-md);
  box-shadow: none;
  transition: border-color 120ms ease;
}

entry.sc-input:focus-within,
.sc-input:focus-within,
window.sc-root entry:not(.sc-header-search-entry):focus-within,
.sc-dialog entry:not(.sc-header-search-entry):focus-within {
  border-color: var(--accent);
}

window.sc-root searchentry,
.sc-dialog searchentry {
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  color: var(--text);
  padding: 0 12px;
  min-height: 36px;
  font-size: var(--text-md);
  box-shadow: none;
  transition: border-color 120ms ease;
}

window.sc-root searchentry:focus-within,
.sc-dialog searchentry:focus-within {
  border-color: var(--accent);
}

window.sc-root entry placeholder,
window.sc-root searchentry placeholder,
.sc-dialog entry placeholder {
  color: var(--text-faint);
}

window.sc-root .sc-header-search {
  min-height: 36px;
  border-radius: var(--radius-pill);
  background-color: var(--surface);
  border: 1px solid var(--border);
  padding: 0 8px 0 12px;
  box-shadow: none;
  transition: border-color 120ms ease, background-color 120ms ease;
}

window.sc-root .sc-header-search:hover {
  background-color: var(--sunken);
}

window.sc-root .sc-header-search:focus-within {
  background-color: var(--surface);
  border-color: var(--accent);
}

window.sc-root .sc-header-search.search-open {
  border-radius: 16px 16px 0 0;
  background-color: var(--surface);
  border-color: var(--accent);
  border-bottom-color: transparent;
}

window.sc-root entry.sc-header-search-entry,
window.sc-root entry.sc-header-search-entry:focus,
window.sc-root entry.sc-header-search-entry:focus-within,
window.sc-root entry.sc-header-search-entry > text,
window.sc-root entry.sc-header-search-entry > text:focus {
  color: var(--text);
  font-size: var(--text-md);
  font-weight: 400;
  background-color: transparent;
  background-image: none;
  box-shadow: none;
  border: none;
  outline: none;
  min-height: 0;
  padding: 0;
}

window.sc-root button.sc-header-search-clear {
  background-color: transparent;
  background-image: none;
  border: none;
  border-radius: var(--radius-pill);
  color: var(--text-muted);
  min-width: 24px;
  min-height: 24px;
  padding: 0;
  box-shadow: none;
  transition: background-color 120ms ease, color 120ms ease;
}

window.sc-root button.sc-header-search-clear:hover {
  background-color: var(--sunken);
  color: var(--text);
}

.sc-skeleton {
  background-color: var(--sunken);
  border-radius: var(--radius-input);
}

.sc-empty-state {
  padding: 16px;
  color: var(--text-muted);
}

.sc-empty-label {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

/* ── Floating Popovers & Menus (Surface token, 1px border, faint shadow) ──── */

popover > contents {
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-panel);
  box-shadow: var(--shadow-popover);
  color: var(--text);
  padding: 8px;
  transition: opacity 180ms ease;
}

popover button.sc-menu-item,
popover button.sc-pop-item,
popover modelbutton {
  background-color: transparent;
  background-image: none;
  border: none;
  border-radius: var(--radius-pill);
  color: var(--text);
  font-size: var(--text-md);
  font-weight: 400;
  padding: 8px 12px;
  min-height: 36px;
  transition: background-color 120ms ease, color 120ms ease;
}

popover button.sc-menu-item:hover,
popover button.sc-pop-item:hover,
popover modelbutton:hover {
  background-color: var(--sunken);
}

popover button.sc-pop-active {
  background-color: var(--active-fill);
  background-image: none;
  border: none;
  border-radius: var(--radius-pill);
  color: var(--text);
  font-size: var(--text-md);
  font-weight: 500;
  padding: 8px 12px;
  min-height: 36px;
}

popover button.sc-pop-active:hover {
  background-color: var(--active-fill);
}

/* ── Phone Frame & QR ─────────────────────────────────────────────────────── */

.sc-phone-frame {
  min-width: 76px;
  min-height: 156px;
  border-radius: var(--radius-card);
  border: 1px solid var(--border);
  background-color: var(--sunken);
  box-shadow: none;
}

.sc-phone-frame .wallpaper {
  border-radius: 15px;
  min-width: 74px;
  min-height: 154px;
}

.sc-phone-speaker {
  background-color: var(--border);
  border-radius: var(--radius-pill);
}

.sc-phone-home-bar {
  background-color: var(--text-muted);
  opacity: 0.45;
  border-radius: var(--radius-pill);
}

.qr {
  background-color: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-input);
  padding: 8px;
}

/* ── Command Palette Dropdown & Apps Grid ─────────────────────────────────── */

window.sc-root .sc-command-dropdown {
  background-color: var(--surface);
  background-image: none;
  border-top: none;
  border-right: 1px solid var(--accent);
  border-bottom: 1px solid var(--accent);
  border-left: 1px solid var(--accent);
  border-radius: 0 0 16px 16px;
  box-shadow: var(--shadow-popover);
  padding: 0;
}

window.sc-root .sc-command-dropdown scrolledwindow {
  background-color: transparent;
  background-image: none;
  border: none;
  margin: 0;
  padding: 0;
}

window.sc-root .sc-command-dropdown list.sc-cmd-list {
  background-color: transparent;
  background-image: none;
  border: none;
  margin: 0;
  padding: 0;
}

window.sc-root .sc-command-dropdown list.sc-cmd-list > row.sc-cmd-list-row,
window.sc-root .sc-command-dropdown list.sc-cmd-list > row.sc-cmd-list-row:hover,
window.sc-root .sc-command-dropdown list.sc-cmd-list > row.sc-cmd-list-row:active,
window.sc-root .sc-command-dropdown list.sc-cmd-list > row.sc-cmd-list-row:selected,
window.sc-root .sc-command-dropdown list.sc-cmd-list > row.sc-cmd-list-row:selected:hover,
window.sc-root .sc-command-dropdown list.sc-cmd-list > row.sc-cmd-list-row:focus-visible {
  background-color: transparent;
  background-image: none;
  border: none;
  outline: none;
  box-shadow: none;
  border-radius: var(--radius-input);
  padding: 0;
  margin: 0 0 4px 0;
}

window.sc-root .sc-command-dropdown list.sc-cmd-list > row.sc-cmd-list-row:last-child {
  margin-bottom: 0;
}

window.sc-root .sc-command-dropdown .sc-cmd-row {
  min-height: 44px;
  padding: 8px 12px;
  border-radius: var(--radius-input);
  margin: 0;
  border: 1px solid transparent;
  background-color: transparent;
  transition: background-color 120ms ease, border-color 120ms ease;
}

window.sc-root .sc-command-dropdown .sc-cmd-row:hover {
  background-color: var(--sunken);
}

window.sc-root .sc-command-dropdown list.sc-cmd-list > row.sc-cmd-list-row:selected .sc-cmd-row,
window.sc-root .sc-command-dropdown list.sc-cmd-list > row.sc-cmd-list-row:selected:hover .sc-cmd-row {
  background-color: var(--active-fill);
  border: 1px solid var(--border);
}

.sc-cmd-title {
  font-size: var(--text-md);
  font-weight: 500;
  color: var(--text);
}

window.sc-root .sc-command-dropdown list.sc-cmd-list > row.sc-cmd-list-row:selected .sc-cmd-title {
  color: var(--text-strong);
}

.sc-apps-grid {
  background-color: transparent;
  padding: 4px;
}

.sc-app-tile {
  min-width: 112px;
  min-height: 118px;
  padding: 12px 8px;
  border-radius: var(--radius-card);
  background-color: var(--surface);
  border: 1px solid var(--border);
  box-shadow: none;
  transition: background-color 120ms ease, border-color 120ms ease;
}

.sc-app-tile:hover {
  background-color: var(--sunken);
  border-color: var(--border);
}

.sc-app-tile:active {
  background-color: var(--active-fill);
  border-color: var(--accent);
}

.sc-app-tile-icon-box {
  min-width: 52px;
  min-height: 52px;
  border-radius: var(--radius-input);
  background-color: var(--sunken);
  border: 1px solid var(--border-subtle);
}

.sc-app-tile-name {
  font-size: var(--text-sm);
  font-weight: 500;
  color: var(--text);
}

window.sc-root button.sc-recent-tile {
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-input);
  padding: 10px 12px;
  min-height: 56px;
  box-shadow: none;
  transition: background-color 120ms ease, border-color 120ms ease;
}

window.sc-root button.sc-recent-tile:hover {
  background-color: var(--sunken);
  border-color: var(--border);
}

window.sc-root button.sc-recent-tile:active {
  background-color: var(--active-fill);
  border-color: var(--accent);
}

.sc-brand-logo {
  border-radius: 0;
}

.sc-brand-title {
  font-size: 17px;
  font-weight: 500;
  line-height: 22px;
  letter-spacing: -0.3px;
  color: var(--text-strong);
}

/* ── Dialogs & Panels (16px radius, surface token, faint shadow) ────────────── */

dialog-host > dialog.sc-dialog,
dialog.sc-dialog {
  background-color: transparent;
  background-image: none;
  border: none;
  border-radius: 0;
  box-shadow: none;
  padding: 0;
}

dialog floating-sheet > dimming,
dialog.sc-dialog floating-sheet > dimming,
.dim-overlay,
.sc-dialog-scrim,
window.sc-root > .dim-overlay,
adw-window > .dim-overlay {
  background-color: var(--scrim-bg);
}

dialog-host > dialog.sc-dialog floating-sheet > sheet,
dialog.sc-dialog floating-sheet > sheet,
box.sc-dialog {
  background-color: var(--surface);
  background-image: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-panel);
  box-shadow: var(--shadow-popover);
  outline: none;
  color: var(--text);
  padding: 0;
}

dialog.sc-dialog floating-sheet > sheet box.sc-dialog {
  background-color: transparent;
  background-image: none;
  border: none;
  border-radius: 0;
  box-shadow: none;
}

.sc-window-blurred {
  filter: blur(8px);
}

.sc-dialog-header {
  padding: 24px 24px 0 24px;
}

.sc-dialog-title {
  font-size: var(--text-lg);
  line-height: 24px;
  font-weight: 500;
  color: var(--text);
}

.sc-dialog-desc {
  font-size: var(--text-sm);
  line-height: 18px;
  color: var(--text-muted);
}

.sc-dialog-close-btn {
  min-width: 32px;
  min-height: 32px;
  padding: 0;
  border-radius: var(--radius-pill);
  background-color: transparent;
  color: var(--text-muted);
  border: 1px solid transparent;
  transition: background-color 120ms ease, color 120ms ease;
}

.sc-dialog-close-btn:hover {
  background-color: var(--sunken);
  color: var(--text);
}

.sc-dialog-hairline {
  min-height: 1px;
  background-color: var(--border-subtle);
  transition: opacity 120ms ease;
}

.sc-dialog-body {
  padding: 16px 24px 0 24px;
}

.sc-dialog-footer {
  padding: 24px;
}

.sc-dialog-footer button {
  min-height: 36px;
  min-width: 88px;
  font-size: var(--text-md);
  font-weight: 500;
  border-radius: var(--radius-pill);
  padding: 0 16px;
}

.sc-dialog-footer-caption {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.sc-dialog-status-tile {
  min-width: 48px;
  min-height: 48px;
  border-radius: var(--radius-pill);
  background-color: var(--accent-tint);
  border: 1px solid var(--accent-border);
  color: var(--accent);
}

.sc-dialog-status-tile .sc-vec-icon {
  color: var(--accent);
}

.sc-dialog-status-tile.danger {
  background-color: var(--danger-bg);
  border: 1px solid var(--danger);
  color: var(--danger);
}

.sc-dialog-status-tile.danger .sc-vec-icon {
  color: var(--danger);
}

.sc-dialog-headline {
  font-size: var(--text-lg);
  line-height: 24px;
  font-weight: 500;
  color: var(--text);
}

.sc-dialog-sub {
  font-size: var(--text-md);
  line-height: 20px;
  color: var(--text-muted);
}

.sc-dialog-surface {
  background-color: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-card);
  box-shadow: none;
}

.sc-dialog-row {
  min-height: 44px;
  padding: 0 16px;
  border-bottom: 1px solid var(--border-subtle);
}

.sc-dialog-row:last-child {
  border-bottom: none;
}

.sc-dialog-row-stacked {
  padding: 12px 16px;
  border-bottom: 1px solid var(--border-subtle);
}

.sc-dialog-row-stacked:last-child {
  border-bottom: none;
}

.sc-dialog-row-label {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.sc-dialog-row-value {
  font-size: var(--text-md);
  font-weight: 500;
  color: var(--text);
  font-feature-settings: "tnum" 1;
}

.sc-dialog-path-val {
  font-size: var(--text-sm);
  color: var(--text);
}

.sc-dialog-progress trough {
  background-color: var(--active-fill);
  border-radius: var(--radius-pill);
  min-height: 4px;
}

.sc-dialog-progress progress {
  background-color: var(--accent);
  border-radius: var(--radius-pill);
  min-height: 4px;
}

.sc-dialog-notes-box {
  background-color: var(--sunken);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-input);
  padding: 12px;
}

.sc-dialog-notes-text {
  font-size: var(--text-sm);
  line-height: 18px;
  color: var(--text);
}

/* ── About Developer Modal ────────────────────────────────────────────────── */

.sc-dev-card {
  background-color: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-card);
  padding: 24px 20px 20px 20px;
  box-shadow: none;
}

.sc-dev-avatar,
.sc-dialog-avatar {
  border-radius: var(--radius-pill);
  border: 1px solid var(--border);
  min-width: 64px;
  min-height: 64px;
  background-color: var(--sunken);
  box-shadow: none;
}

.sc-dev-avatar-img,
.sc-dialog-avatar-img {
  border-radius: var(--radius-pill);
}

.sc-dialog-dev-name,
.sc-dev-name {
  font-size: var(--text-lg);
  line-height: 24px;
  font-weight: 500;
  color: var(--text);
}

.sc-dialog-dev-handle {
  font-size: var(--text-sm);
  font-weight: 500;
  color: var(--accent);
  border-radius: var(--radius-pill);
  transition: color 120ms ease, background-color 120ms ease;
}

.sc-dialog-dev-handle:hover {
  color: var(--accent-hover);
  background-color: var(--sunken);
}

.sc-dialog-dev-meta,
.sc-dev-meta {
  font-size: var(--text-sm);
  color: var(--text-muted);
}

.sc-dialog-bio,
.sc-dev-bio {
  font-size: var(--text-md);
  line-height: 22px;
  color: var(--text);
}

.sc-dialog-link-btn,
.sc-dev-pill {
  min-height: 36px;
  padding: 0 16px;
  font-size: var(--text-sm);
  font-weight: 500;
  border-radius: var(--radius-pill);
  background-color: var(--surface);
  border: 1px solid var(--border);
  color: var(--text);
  box-shadow: none;
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.sc-dialog-link-btn:hover,
.sc-dev-pill:hover {
  background-color: var(--sunken);
  border-color: var(--accent);
  color: var(--accent-hover);
}

.sc-dev-pill-label {
  font-size: var(--text-sm);
  font-weight: 500;
  color: var(--text);
}

/* ── Focus Ring (2px teal outline with 2px offset; placed after button rules) ─ */

window.sc-root button:focus-visible,
window.sc-root menubutton > button:focus-visible,
window.sc-root entry:focus-visible,
window.sc-root searchentry:focus-visible,
window.sc-root switch:focus-visible,
window.sc-root checkbutton:focus-visible,
window.sc-root button.toggle:focus-visible,
window.sc-root toggle-group > toggle:focus-visible,
button.toggle.sc-seg-btn:focus-visible,
button.toggle.sc-theme-card:focus-visible,
.sc-dialog button:focus-visible,
.sc-dialog entry:focus-visible,
.sc-dialog switch:focus-visible,
.sc-dialog checkbutton:focus-visible,
popover button:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

/* ── Reduced Motion Support ───────────────────────────────────────────────── */

@media (prefers-reduced-motion: reduce) {
  window.sc-root *,
  .sc-sidebar,
  .sc-dialog,
  .sc-dialog *,
  .dim-overlay,
  .sc-dialog-scrim,
  popover,
  popover * {
    transition: none;
    animation: none;
  }
}
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Day,
    Night,
    System,
}

impl ThemeMode {
    pub fn from_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "night" | "dark" => Self::Night,
            "system" | "auto" => Self::System,
            _ => Self::Day,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Night => "night",
            Self::System => "system",
        }
    }
}

/// Full GTK4 stylesheet combining `:root` theme tokens for `dark` with component rules.
pub fn stylesheet_for(dark: bool) -> String {
    format!("{}\n{}", crate::tokens::css_tokens(dark), CSS_COMPONENTS)
}

/// Active GTK4 stylesheet for the current theme polarity (used by tests).
#[cfg(test)]
pub fn stylesheet() -> String {
    stylesheet_for(crate::tokens::is_dark_active())
}

fn inter_font_setting(current: Option<&str>) -> String {
    let size = current
        .and_then(|s| s.split_whitespace().last())
        .and_then(|tok| tok.parse::<f64>().ok())
        .filter(|&n| (8.0..=24.0).contains(&n))
        .unwrap_or(11.0);
    if size.fract().abs() < f64::EPSILON {
        format!("Inter {}", size as u32)
    } else {
        format!("Inter {size:.1}")
    }
}

thread_local! {
    static PROVIDER: std::cell::RefCell<Option<gtk::CssProvider>> = const { std::cell::RefCell::new(None) };
    static ACTIVE_MODE: Cell<ThemeMode> = const { Cell::new(ThemeMode::Day) };
    static WATCHING_SYSTEM: Cell<bool> = const { Cell::new(false) };
    static BRAND_TEXTURES: std::cell::RefCell<[Option<gdk::Texture>; 2]> = const { std::cell::RefCell::new([None, None]) };
    static BRAND_LOGOS: std::cell::RefCell<Vec<gtk::glib::WeakRef<gtk::Picture>>> = const { std::cell::RefCell::new(Vec::new()) };
    static ICON_SURFACES: std::cell::RefCell<HashMap<(IconKind, i32, i32, i32, i32, u32), cairo::ImageSurface>> =
        std::cell::RefCell::new(HashMap::new());
}

fn resolved_is_dark(mode: ThemeMode) -> bool {
    let mgr = adw::StyleManager::default();
    match mode {
        ThemeMode::Day => {
            mgr.set_color_scheme(adw::ColorScheme::ForceLight);
            false
        }
        ThemeMode::Night => {
            mgr.set_color_scheme(adw::ColorScheme::ForceDark);
            true
        }
        ThemeMode::System => {
            mgr.set_color_scheme(adw::ColorScheme::Default);
            mgr.is_dark()
        }
    }
}

fn reload_css(dark: bool) {
    crate::tokens::set_dark_active(dark);
    PROVIDER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let provider = slot.get_or_insert_with(|| {
            let p = gtk::CssProvider::new();
            if let Some(display) = gdk::Display::default() {
                // Priority above GTK_STYLE_PROVIDER_PRIORITY_USER (800) so custom desktop themes
                // in ~/.config/gtk-4.0/gtk.css cannot override our token-driven light/dark theme.
                gtk::style_context_add_provider_for_display(&display, &p, gtk::STYLE_PROVIDER_PRIORITY_USER + 50);
            }
            p
        });
        provider.load_from_string(&stylesheet_for(dark));
    });
    refresh_brand_logos(dark);
}

/// Initializes theme system at startup for `mode` and follows system dark-mode changes when in `System`.
pub fn init_theme(mode: ThemeMode) {
    if let Some(settings) = gtk::Settings::default() {
        let current = settings.gtk_font_name();
        let font = inter_font_setting(current.as_deref());
        settings.set_gtk_font_name(Some(&font));
    }
    if !WATCHING_SYSTEM.with(|w| w.replace(true)) {
        adw::StyleManager::default().connect_dark_notify(|mgr| {
            if ACTIVE_MODE.with(|m| m.get()) == ThemeMode::System {
                reload_css(mgr.is_dark());
            }
        });
    }
    set_theme_mode(mode);
}

/// Switches theme polarity live without restarting the application.
pub fn set_theme_mode(mode: ThemeMode) {
    ACTIVE_MODE.with(|m| m.set(mode));
    let dark = resolved_is_dark(mode);
    reload_css(dark);
}

#[cfg(test)]
pub fn apply_theme() {
    init_theme(ThemeMode::Day);
}

/// Formats `path` cleanly for UI display, collapsing a leading `$HOME` into `~`.
pub fn format_display_path(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from).filter(|h| !h.as_os_str().is_empty()) {
        if let Ok(rel) = path.strip_prefix(&home) {
            return if rel.as_os_str().is_empty() {
                "~".to_owned()
            } else {
                format!("~/{}", rel.display())
            };
        }
    }
    path.display().to_string()
}

/// Sentence-case overline label (`Paired endpoint`, etc.).
pub fn overline(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .css_classes(["sc-overline"])
        .build()
}

/// Modern geometric vector icon kinds inspired by Apple SF Symbols / Lucide stroke linework.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IconKind {
    Smartphone,
    AppsGrid,
    Monitor,
    Camera,
    Folder,
    Bell,
    Battery { pct: Option<u8>, charging: bool },
    Wifi { bars: u8, on: bool },
    Cellular { bars: u8 },
    Bluetooth { on: bool },
    Mouse,
    HardDrive,
    Edit,
    Search,
    Activity,
    ChevronRight,
    ChevronDown,
    MoreDots,
    MenuSidebar,
    Check,
    Close,
    Plus,
    Settings,
    WifiOff,
    Refresh,
    User,
    ExternalLink,
    #[allow(dead_code)] // Constructed in Apps Launchpad (Phase 2).
    ListRows,
    #[allow(dead_code)]
    Sparkles,
    Copy,
    MapPin,
    Building,
    Globe,
    ArrowDown,
    ArrowLeft,
    Sliders,
    Sun,
    Keyboard,
    Info,
    Github,
    XLogo,
}

/// A sharp, resolution-independent modern stroke icon that dynamically follows CSS `color`.
#[derive(Clone)]
pub struct ModernIcon {
    area: gtk::DrawingArea,
    kind: Rc<Cell<IconKind>>,
}

impl ModernIcon {
    pub fn new(kind: IconKind, size: i32) -> Self {
        let state = Rc::new(Cell::new(kind));
        let area = gtk::DrawingArea::builder()
            .content_width(size)
            .content_height(size)
            .width_request(size)
            .height_request(size)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .hexpand(false)
            .vexpand(false)
            .css_classes(["sc-vec-icon"])
            .build();
        let state_ref = state.clone();
        area.set_draw_func(move |w_ref, cr, w, h| {
            if w <= 0 || h <= 0 {
                return;
            }
            let color = w_ref.color();
            let kind = state_ref.get();
            let rgba = (
                f64::from(color.red()),
                f64::from(color.green()),
                f64::from(color.blue()),
                f64::from(color.alpha()),
            );
            let (sx, sy) = cr.target().device_scale();
            let sx = if sx.is_finite() && sx > 0.0 { sx } else { 1.0 };
            let sy = if sy.is_finite() && sy > 0.0 { sy } else { 1.0 };
            let rgba_u32 = (((rgba.0.clamp(0.0, 1.0) * 255.0).round() as u32) << 24)
                | (((rgba.1.clamp(0.0, 1.0) * 255.0).round() as u32) << 16)
                | (((rgba.2.clamp(0.0, 1.0) * 255.0).round() as u32) << 8)
                | ((rgba.3.clamp(0.0, 1.0) * 255.0).round() as u32);
            let key = (
                kind,
                w,
                h,
                (sx * 100.0).round() as i32,
                (sy * 100.0).round() as i32,
                rgba_u32,
            );
            let cached = ICON_SURFACES.with(|cache| {
                let mut map = cache.borrow_mut();
                if let Some(s) = map.get(&key) {
                    return Some(s.clone());
                }
                let pw = (f64::from(w) * sx).ceil().max(1.0) as i32;
                let ph = (f64::from(h) * sy).ceil().max(1.0) as i32;
                let surf = cairo::ImageSurface::create(cairo::Format::ARgb32, pw, ph).ok()?;
                surf.set_device_scale(sx, sy);
                let off = cairo::Context::new(&surf).ok()?;
                off.scale(f64::from(w) / 24.0, f64::from(h) / 24.0);
                off.set_line_cap(cairo::LineCap::Round);
                off.set_line_join(cairo::LineJoin::Round);
                draw_icon(&off, kind, rgba);
                drop(off);
                surf.flush();
                if map.len() >= 512 {
                    map.clear();
                }
                map.insert(key, surf.clone());
                Some(surf)
            });
            cr.save().ok();
            if let Some(surf) = cached {
                if cr.set_source_surface(&surf, 0.0, 0.0).is_ok() {
                    let _ = cr.paint();
                    cr.restore().ok();
                    return;
                }
            }
            cr.scale(f64::from(w) / 24.0, f64::from(h) / 24.0);
            cr.set_line_cap(cairo::LineCap::Round);
            cr.set_line_join(cairo::LineJoin::Round);
            draw_icon(cr, kind, rgba);
            cr.restore().ok();
        });
        Self { area, kind: state }
    }

    pub fn widget(&self) -> &gtk::DrawingArea {
        &self.area
    }

    pub fn set_kind(&self, kind: IconKind) {
        if self.kind.get() != kind {
            self.kind.set(kind);
            self.area.queue_draw();
        }
    }

    pub fn add_css_class(&self, cls: &str) {
        self.area.add_css_class(cls);
    }

    pub fn queue_draw(&self) {
        self.area.queue_draw();
    }
}

fn rounded_rect(cr: &cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -std::f64::consts::FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
    cr.close_path();
}

fn draw_icon(cr: &cairo::Context, kind: IconKind, rgba: (f64, f64, f64, f64)) {
    let (r, g, b, a) = rgba;
    cr.set_source_rgba(r, g, b, a);
    cr.set_line_width(crate::tokens::ICON_STROKE_WIDTH);

    match kind {
        IconKind::Smartphone => {
            rounded_rect(cr, 6.2, 2.5, 11.6, 19.0, 2.3);
            let _ = cr.stroke();
            cr.move_to(10.4, 5.2);
            cr.line_to(13.6, 5.2);
            let _ = cr.stroke();
            cr.move_to(9.8, 18.6);
            cr.line_to(14.2, 18.6);
            let _ = cr.stroke();
        }
        IconKind::AppsGrid => {
            for (x, y) in [(3.5, 3.5), (13.2, 3.5), (3.5, 13.2), (13.2, 13.2)] {
                rounded_rect(cr, x, y, 7.3, 7.3, 1.8);
                let _ = cr.stroke();
            }
        }
        IconKind::Monitor => {
            rounded_rect(cr, 2.5, 3.5, 19.0, 13.0, 2.2);
            let _ = cr.stroke();
            cr.move_to(12.0, 16.5);
            cr.line_to(12.0, 20.5);
            let _ = cr.stroke();
            cr.move_to(8.0, 20.5);
            cr.line_to(16.0, 20.5);
            let _ = cr.stroke();
        }
        IconKind::Camera => {
            rounded_rect(cr, 2.5, 6.2, 19.0, 13.6, 2.4);
            let _ = cr.stroke();
            cr.move_to(7.8, 6.2);
            cr.line_to(9.5, 3.8);
            cr.line_to(14.5, 3.8);
            cr.line_to(16.2, 6.2);
            let _ = cr.stroke();
            cr.arc(12.0, 13.0, 3.5, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
            cr.arc(17.8, 9.2, 0.85, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
        }
        IconKind::Folder => {
            cr.move_to(2.8, 6.8);
            cr.curve_to(2.8, 5.4, 3.6, 4.5, 5.0, 4.5);
            cr.line_to(9.0, 4.5);
            cr.line_to(11.0, 7.0);
            cr.line_to(19.0, 7.0);
            cr.curve_to(20.4, 7.0, 21.2, 7.9, 21.2, 9.2);
            cr.line_to(21.2, 17.5);
            cr.curve_to(21.2, 18.8, 20.3, 19.6, 19.0, 19.6);
            cr.line_to(5.0, 19.6);
            cr.curve_to(3.6, 19.6, 2.8, 18.8, 2.8, 17.5);
            cr.close_path();
            let _ = cr.stroke();
        }
        IconKind::Bell => {
            cr.move_to(18.0, 14.5);
            cr.curve_to(18.0, 9.5, 16.2, 4.0, 12.0, 4.0);
            cr.curve_to(7.8, 4.0, 6.0, 9.5, 6.0, 14.5);
            cr.curve_to(6.0, 16.3, 4.5, 17.2, 3.8, 17.6);
            cr.line_to(20.2, 17.6);
            cr.curve_to(19.5, 17.2, 18.0, 16.3, 18.0, 14.5);
            let _ = cr.stroke();
            cr.arc(12.0, 18.2, 2.2, 0.2, std::f64::consts::PI - 0.2);
            let _ = cr.stroke();
        }
        IconKind::Battery { pct, charging } => {
            rounded_rect(cr, 2.0, 6.5, 17.2, 11.0, 2.4);
            let _ = cr.stroke();
            cr.move_to(21.5, 10.2);
            cr.line_to(21.5, 13.8);
            let _ = cr.stroke();
            if charging {
                cr.move_to(11.6, 8.3);
                cr.line_to(8.8, 12.2);
                cr.line_to(11.4, 12.2);
                cr.line_to(9.8, 15.7);
                cr.line_to(12.6, 11.8);
                cr.line_to(10.0, 11.8);
                cr.close_path();
                let _ = cr.fill();
            } else if let Some(p) = pct {
                let frac = f64::from(p.min(100)) / 100.0;
                let fill_w = (12.6 * frac).max(1.8);
                rounded_rect(cr, 4.3, 8.8, fill_w, 6.4, 1.0);
                let _ = cr.fill();
            }
        }
        IconKind::Wifi { bars, on } => {
            let active_a = if on { a } else { a * 0.35 };
            let dim_a = a * 0.25;
            cr.set_source_rgba(r, g, b, if on && bars >= 4 { active_a } else { dim_a });
            cr.arc(12.0, 19.2, 12.5, -2.35, -0.79);
            let _ = cr.stroke();
            cr.set_source_rgba(r, g, b, if on && bars >= 3 { active_a } else { dim_a });
            cr.arc(12.0, 19.2, 8.8, -2.32, -0.82);
            let _ = cr.stroke();
            cr.set_source_rgba(r, g, b, if on && bars >= 1 { active_a } else { dim_a });
            cr.arc(12.0, 19.2, 5.1, -2.26, -0.88);
            let _ = cr.stroke();
            cr.set_source_rgba(r, g, b, active_a);
            cr.arc(12.0, 19.2, 1.35, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
        }
        IconKind::Cellular { bars } => {
            cr.set_line_width(crate::tokens::ICON_STROKE_WIDTH);
            let heights = [(5.0, 15.8), (9.6, 12.5), (14.2, 9.0), (18.8, 5.2)];
            for (idx, (x, top)) in heights.into_iter().enumerate() {
                cr.set_source_rgba(r, g, b, if (idx as u8) < bars { a } else { a * 0.26 });
                cr.move_to(x, 19.5);
                cr.line_to(x, top);
                let _ = cr.stroke();
            }
        }
        IconKind::Bluetooth { on } => {
            cr.set_source_rgba(r, g, b, if on { a } else { a * 0.40 });
            cr.move_to(7.0, 7.5);
            cr.line_to(17.0, 16.5);
            cr.line_to(12.0, 21.0);
            cr.line_to(12.0, 3.0);
            cr.line_to(17.0, 7.5);
            cr.line_to(7.0, 16.5);
            let _ = cr.stroke();
            if !on {
                cr.move_to(4.0, 4.0);
                cr.line_to(20.0, 20.0);
                let _ = cr.stroke();
            }
        }
        IconKind::Mouse => {
            rounded_rect(cr, 6.5, 2.8, 11.0, 18.4, 5.5);
            let _ = cr.stroke();
            cr.move_to(12.0, 7.2);
            cr.line_to(12.0, 10.6);
            let _ = cr.stroke();
        }
        IconKind::HardDrive => {
            rounded_rect(cr, 2.8, 4.5, 18.4, 15.0, 2.8);
            let _ = cr.stroke();
            cr.move_to(3.0, 14.0);
            cr.line_to(21.0, 14.0);
            let _ = cr.stroke();
            cr.arc(17.2, 16.8, 0.9, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            cr.arc(13.8, 16.8, 0.9, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
        }
        IconKind::Edit => {
            // Crisp SquarePen vector
            cr.move_to(12.2, 4.2);
            cr.line_to(5.2, 4.2);
            cr.curve_to(4.1, 4.2, 3.5, 4.8, 3.5, 6.0);
            cr.line_to(3.5, 18.8);
            cr.curve_to(3.5, 19.9, 4.1, 20.5, 5.2, 20.5);
            cr.line_to(18.0, 20.5);
            cr.curve_to(19.1, 20.5, 19.8, 19.9, 19.8, 18.8);
            cr.line_to(19.8, 11.8);
            let _ = cr.stroke();
            cr.move_to(18.5, 3.8);
            cr.line_to(20.2, 5.5);
            cr.line_to(11.4, 14.3);
            cr.line_to(9.2, 14.8);
            cr.line_to(9.7, 12.6);
            cr.close_path();
            let _ = cr.stroke();
        }
        IconKind::Search => {
            cr.arc(10.8, 10.8, 6.4, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
            cr.move_to(15.5, 15.5);
            cr.line_to(20.2, 20.2);
            let _ = cr.stroke();
        }
        IconKind::Activity => {
            cr.move_to(2.4, 12.0);
            cr.line_to(6.2, 12.0);
            cr.line_to(9.2, 4.5);
            cr.line_to(14.8, 19.5);
            cr.line_to(17.8, 12.0);
            cr.line_to(21.6, 12.0);
            let _ = cr.stroke();
        }
        IconKind::ChevronRight => {
            cr.move_to(9.2, 5.5);
            cr.line_to(15.6, 12.0);
            cr.line_to(9.2, 18.5);
            let _ = cr.stroke();
        }
        IconKind::ChevronDown => {
            cr.move_to(6.0, 9.2);
            cr.line_to(12.0, 15.2);
            cr.line_to(18.0, 9.2);
            let _ = cr.stroke();
        }
        IconKind::MoreDots => {
            for x in [6.0, 12.0, 18.0] {
                cr.arc(x, 12.0, 1.35, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
            }
        }
        IconKind::MenuSidebar => {
            rounded_rect(cr, 3.0, 4.0, 18.0, 16.0, 2.4);
            let _ = cr.stroke();
            cr.move_to(9.5, 4.2);
            cr.line_to(9.5, 19.8);
            let _ = cr.stroke();
        }
        IconKind::Check => {
            cr.move_to(5.5, 12.0);
            cr.line_to(10.0, 16.5);
            cr.line_to(18.5, 7.5);
            let _ = cr.stroke();
        }
        IconKind::Close => {
            cr.move_to(6.0, 6.0);
            cr.line_to(18.0, 18.0);
            let _ = cr.stroke();
            cr.move_to(18.0, 6.0);
            cr.line_to(6.0, 18.0);
            let _ = cr.stroke();
        }
        IconKind::Plus => {
            cr.move_to(12.0, 5.0);
            cr.line_to(12.0, 19.0);
            let _ = cr.stroke();
            cr.move_to(5.0, 12.0);
            cr.line_to(19.0, 12.0);
            let _ = cr.stroke();
        }
        IconKind::Settings => {
            cr.arc(12.0, 12.0, 3.0, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
            cr.arc(12.0, 12.0, 7.2, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
            for i in 0..4 {
                let ang = f64::from(i) * std::f64::consts::FRAC_PI_4;
                let (s, c) = ang.sin_cos();
                cr.move_to(12.0 + c * 7.2, 12.0 + s * 7.2);
                cr.line_to(12.0 + c * 9.6, 12.0 + s * 9.6);
                let _ = cr.stroke();
                cr.move_to(12.0 - c * 7.2, 12.0 - s * 7.2);
                cr.line_to(12.0 - c * 9.6, 12.0 - s * 9.6);
                let _ = cr.stroke();
            }
        }
        IconKind::WifiOff => {
            cr.set_source_rgba(r, g, b, a * 0.45);
            cr.arc(12.0, 19.2, 11.5, -2.35, -0.79);
            let _ = cr.stroke();
            cr.arc(12.0, 19.2, 6.8, -2.30, -0.84);
            let _ = cr.stroke();
            cr.set_source_rgba(r, g, b, a);
            cr.move_to(3.8, 3.8);
            cr.line_to(20.2, 20.2);
            let _ = cr.stroke();
        }
        IconKind::Refresh => {
            cr.arc(12.0, 12.0, 7.5, -0.4, 4.7);
            let _ = cr.stroke();
            cr.move_to(15.2, 4.2);
            cr.line_to(19.2, 4.5);
            cr.line_to(18.6, 8.6);
            let _ = cr.stroke();
        }
        IconKind::User => {
            cr.arc(12.0, 7.6, 3.6, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
            cr.move_to(4.6, 19.6);
            cr.curve_to(4.6, 15.2, 8.0, 13.4, 12.0, 13.4);
            cr.curve_to(16.0, 13.4, 19.4, 15.2, 19.4, 19.6);
            let _ = cr.stroke();
        }
        IconKind::ExternalLink => {
            cr.move_to(14.5, 4.2);
            cr.line_to(19.8, 4.2);
            cr.line_to(19.8, 9.5);
            let _ = cr.stroke();
            cr.move_to(10.5, 13.5);
            cr.line_to(19.6, 4.4);
            let _ = cr.stroke();
            cr.move_to(11.0, 5.2);
            cr.line_to(5.8, 5.2);
            cr.curve_to(4.7, 5.2, 4.2, 5.7, 4.2, 6.8);
            cr.line_to(4.2, 18.2);
            cr.curve_to(4.2, 19.3, 4.7, 19.8, 5.8, 19.8);
            cr.line_to(17.2, 19.8);
            cr.curve_to(18.3, 19.8, 18.8, 19.3, 18.8, 18.2);
            cr.line_to(18.8, 13.0);
            let _ = cr.stroke();
        }
        IconKind::ListRows => {
            for y in [6.5, 12.0, 17.5] {
                cr.arc(4.2, y, 1.1, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
                cr.move_to(8.0, y);
                cr.line_to(20.5, y);
                let _ = cr.stroke();
            }
        }
        IconKind::Sparkles => {
            cr.move_to(12.0, 3.0);
            cr.curve_to(12.4, 9.4, 14.6, 11.6, 21.0, 12.0);
            cr.curve_to(14.6, 12.4, 12.4, 14.6, 12.0, 21.0);
            cr.curve_to(11.6, 14.6, 9.4, 12.4, 3.0, 12.0);
            cr.curve_to(9.4, 11.6, 11.6, 9.4, 12.0, 3.0);
            let _ = cr.stroke();
        }
        IconKind::Copy => {
            rounded_rect(cr, 8.0, 8.0, 11.5, 12.0, 2.0);
            let _ = cr.stroke();
            cr.move_to(5.0, 16.0);
            cr.line_to(5.0, 5.0);
            cr.line_to(16.0, 5.0);
            let _ = cr.stroke();
        }
        IconKind::MapPin => {
            cr.arc(12.0, 8.5, 4.5, -std::f64::consts::PI, 0.0);
            cr.curve_to(16.5, 12.5, 12.0, 20.0, 12.0, 20.0);
            cr.curve_to(12.0, 20.0, 7.5, 12.5, 7.5, 8.5);
            let _ = cr.stroke();
            cr.arc(12.0, 8.5, 1.8, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
        }
        IconKind::Building => {
            rounded_rect(cr, 5.0, 4.0, 14.0, 16.5, 1.5);
            let _ = cr.stroke();
            for y in [7.5, 11.0] {
                for x in [8.0, 13.0] {
                    cr.rectangle(x, y, 3.0, 2.0);
                    let _ = cr.stroke();
                }
            }
            cr.move_to(10.0, 20.5);
            cr.line_to(10.0, 16.5);
            cr.line_to(14.0, 16.5);
            cr.line_to(14.0, 20.5);
            let _ = cr.stroke();
        }
        IconKind::Globe => {
            cr.arc(12.0, 12.0, 8.0, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
            cr.move_to(4.0, 12.0);
            cr.line_to(20.0, 12.0);
            let _ = cr.stroke();
            let _ = cr.save();
            cr.translate(12.0, 12.0);
            cr.scale(0.5, 1.0);
            cr.arc(0.0, 0.0, 8.0, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
            let _ = cr.restore();
        }
        IconKind::ArrowDown => {
            cr.move_to(12.0, 5.0);
            cr.line_to(12.0, 19.0);
            let _ = cr.stroke();
            cr.move_to(6.0, 13.0);
            cr.line_to(12.0, 19.0);
            cr.line_to(18.0, 13.0);
            let _ = cr.stroke();
        }
        IconKind::ArrowLeft => {
            cr.move_to(19.0, 12.0);
            cr.line_to(5.0, 12.0);
            let _ = cr.stroke();
            cr.move_to(11.0, 6.0);
            cr.line_to(5.0, 12.0);
            cr.line_to(11.0, 18.0);
            let _ = cr.stroke();
        }
        IconKind::Sliders => {
            for (y, kx) in [(6.0, 9.0), (12.0, 15.0), (18.0, 10.0)] {
                cr.move_to(4.0, y);
                cr.line_to(kx - 2.0, y);
                let _ = cr.stroke();
                cr.move_to(kx + 2.0, y);
                cr.line_to(20.0, y);
                let _ = cr.stroke();
                cr.move_to(kx, y - 2.0);
                cr.line_to(kx, y + 2.0);
                let _ = cr.stroke();
            }
        }
        IconKind::Sun => {
            cr.arc(12.0, 12.0, 4.0, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
            for i in 0..8 {
                let ang = f64::from(i) * std::f64::consts::FRAC_PI_4;
                let (s, c) = ang.sin_cos();
                cr.move_to(12.0 + c * 6.8, 12.0 + s * 6.8);
                cr.line_to(12.0 + c * 9.2, 12.0 + s * 9.2);
                let _ = cr.stroke();
            }
        }
        IconKind::Keyboard => {
            rounded_rect(cr, 3.0, 5.5, 18.0, 13.0, 2.2);
            let _ = cr.stroke();
            for x in [6.5, 10.0, 13.5, 17.0] {
                cr.arc(x, 9.5, 0.75, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
            }
            for x in [6.5, 10.0, 13.5, 17.0] {
                cr.arc(x, 12.5, 0.75, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
            }
            cr.move_to(8.0, 15.5);
            cr.line_to(16.0, 15.5);
            let _ = cr.stroke();
        }
        IconKind::Info => {
            cr.arc(12.0, 12.0, 8.5, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
            cr.arc(12.0, 8.2, 0.9, 0.0, std::f64::consts::TAU);
            let _ = cr.fill();
            cr.move_to(12.0, 11.5);
            cr.line_to(12.0, 16.5);
            let _ = cr.stroke();
        }
        IconKind::Github => {
            cr.arc(12.0, 12.0, 8.0, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
            cr.move_to(8.5, 9.5);
            cr.line_to(6.5, 12.0);
            cr.line_to(8.5, 14.5);
            let _ = cr.stroke();
            cr.move_to(15.5, 9.5);
            cr.line_to(17.5, 12.0);
            cr.line_to(15.5, 14.5);
            let _ = cr.stroke();
            cr.move_to(13.0, 8.5);
            cr.line_to(11.0, 15.5);
            let _ = cr.stroke();
        }
        IconKind::XLogo => {
            cr.move_to(6.0, 6.0);
            cr.line_to(18.0, 18.0);
            let _ = cr.stroke();
            cr.move_to(18.0, 6.0);
            cr.line_to(6.0, 18.0);
            let _ = cr.stroke();
        }
    }
}

const APP_LOGO_TOPBAR_LIGHT: &[u8] = include_bytes!("../assets/logo-topbar-light.png");
const APP_LOGO_TOPBAR_DARK: &[u8] = include_bytes!("../assets/logo-topbar-dark.png");

fn brand_logo_texture(dark: bool) -> Option<gdk::Texture> {
    BRAND_TEXTURES.with(|cache| {
        let idx = usize::from(dark);
        let mut arr = cache.borrow_mut();
        if let Some(tex) = &arr[idx] {
            return Some(tex.clone());
        }
        let raw = if dark { APP_LOGO_TOPBAR_DARK } else { APP_LOGO_TOPBAR_LIGHT };
        let bytes = gtk::glib::Bytes::from_static(raw);
        let tex = gdk::Texture::from_bytes(&bytes).ok()?;
        arr[idx] = Some(tex.clone());
        Some(tex)
    })
}

fn refresh_brand_logos(dark: bool) {
    let tex = brand_logo_texture(dark);
    BRAND_LOGOS.with(|slot| {
        slot.borrow_mut().retain(|weak| {
            if let Some(pic) = weak.upgrade() {
                pic.set_paintable(tex.as_ref());
                true
            } else {
                false
            }
        });
    });
}

/// Top-left brand logo rendered with light/inverted dark assets and constrained cleanly to `2:1` dimensions.
pub fn brand_logo_widget(height: i32) -> gtk::Widget {
    let h = height.max(16);
    let w = h * 2;
    let pic = gtk::Picture::builder()
        .can_shrink(true)
        .content_fit(gtk::ContentFit::Contain)
        .css_classes(["sc-brand-logo"])
        .build();
    if let Some(tex) = brand_logo_texture(crate::tokens::is_dark_active()) {
        pic.set_paintable(Some(&tex));
    }
    BRAND_LOGOS.with(|slot| slot.borrow_mut().push(pic.downgrade()));

    let clamp_h = adw::Clamp::builder()
        .orientation(gtk::Orientation::Horizontal)
        .maximum_size(w)
        .tightening_threshold(w)
        .child(&pic)
        .build();
    let clamp_v = adw::Clamp::builder()
        .orientation(gtk::Orientation::Vertical)
        .maximum_size(h)
        .tightening_threshold(h)
        .hexpand(false)
        .vexpand(false)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .child(&clamp_h)
        .build();
    clamp_v.upcast()
}

/// 20×20 crisp Apple Pro monochrome stacked-layer brand badge.
#[allow(dead_code)]
pub fn brand_mark() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder()
        .content_width(20)
        .content_height(20)
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Center)
        .build();
    area.set_draw_func(|_, cr, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        let r = 6.0_f64;
        cr.new_sub_path();
        cr.arc(w - r, r, r, -std::f64::consts::FRAC_PI_2, 0.0);
        cr.arc(w - r, h - r, r, 0.0, std::f64::consts::FRAC_PI_2);
        cr.arc(r, h - r, r, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
        cr.arc(r, r, r, std::f64::consts::PI, 1.5 * std::f64::consts::PI);
        cr.close_path();
        // Accent background from active theme palette
        let (ar, ag, ab, _) = crate::tokens::active_palette().accent;
        cr.set_source_rgb(ar, ag, ab);
        let _ = cr.fill();

        // Three minimalist stacked layers inside in white
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.set_line_width(crate::tokens::ICON_STROKE_WIDTH);
        cr.set_line_cap(cairo::LineCap::Round);
        cr.set_line_join(cairo::LineJoin::Round);

        let cx = w / 2.0;
        let cy = h / 2.0;
        cr.move_to(cx, cy - 5.0);
        cr.line_to(cx + 5.0, cy - 2.2);
        cr.line_to(cx, cy + 0.6);
        cr.line_to(cx - 5.0, cy - 2.2);
        cr.close_path();
        let _ = cr.stroke();

        cr.move_to(cx - 5.0, cy + 0.8);
        cr.line_to(cx, cy + 3.4);
        cr.line_to(cx + 5.0, cy + 0.8);
        let _ = cr.stroke();

        cr.move_to(cx - 5.0, cy + 3.4);
        cr.line_to(cx, cy + 5.8);
        cr.line_to(cx + 5.0, cy + 3.4);
        let _ = cr.stroke();
    });
    area
}

/// Circular status dot styled via `.sc-dot-online` / `.sc-dot-offline`.
pub fn status_dot(size: i32, with_ring: bool) -> gtk::Box {
    let mut classes = vec!["sc-dot-offline"];
    if with_ring {
        classes.push("sc-dot-ring");
    }
    gtk::Box::builder()
        .width_request(size)
        .height_request(size)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .css_classes(classes)
        .build()
}

pub fn set_dot_online(dot: &gtk::Box, online: bool) {
    if online {
        dot.remove_css_class("sc-dot-offline");
        dot.add_css_class("sc-dot-online");
    } else {
        dot.remove_css_class("sc-dot-online");
        dot.add_css_class("sc-dot-offline");
    }
}

/// Runs a GTK/Libadwaita unit test on a single persistent GTK main thread so parallel `cargo test`
/// workers never violate gtk4-rs's single-thread initialization check.
#[cfg(test)]
pub(crate) fn run_gtk_test(f: impl FnOnce() + Send + 'static) {
    use std::sync::{mpsc, Mutex, OnceLock};
    type Job = Box<dyn FnOnce() + Send>;
    static SENDER: OnceLock<Mutex<mpsc::Sender<(Job, mpsc::Sender<std::thread::Result<()>>)>>> = OnceLock::new();
    let tx = SENDER.get_or_init(|| {
        let (job_tx, job_rx) = mpsc::channel::<(Job, mpsc::Sender<std::thread::Result<()>>)>();
        std::thread::spawn(move || {
            let ready = adw::init().is_ok();
            while let Ok((job, done_tx)) = job_rx.recv() {
                if !ready {
                    let _ = done_tx.send(Ok(()));
                    continue;
                }
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                let _ = done_tx.send(res);
            }
        });
        Mutex::new(job_tx)
    });
    let (done_tx, done_rx) = mpsc::channel();
    tx.lock().expect("gtk test mutex").send((Box::new(f), done_tx)).expect("gtk test worker");
    if let Err(payload) = done_rx.recv().expect("gtk test result") {
        std::panic::resume_unwind(payload);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_contains_no_unsupported_web_properties() {
        let css = stylesheet();
        // GTK4 CSS rejects CSS flex `gap`.
        assert!(!css.contains("\n  gap:"));
        assert!(css.contains("Inter"));
        assert!(!css.contains("JetBrains Mono"));
        assert!(!CSS_COMPONENTS.contains("font-weight: 600"));
        assert!(!CSS_COMPONENTS.contains("font-weight: 700"));
        assert!(!CSS_COMPONENTS.contains("font-weight: bold"));
        // GTK4 ToggleButton uses CSS element `button.toggle`, never `togglebutton`.
        assert!(!CSS_COMPONENTS.contains("togglebutton"));
        for token in [
            "--bg:",
            "--surface:",
            "--sunken:",
            "--border:",
            "--text:",
            "--text-muted:",
            "--accent:",
            "--accent-hover:",
        ] {
            assert!(css.contains(token), "missing token {token}");
        }
        // Component stylesheet must rely exclusively on CSS variables (no theme hex literals).
        assert!(!CSS_COMPONENTS.contains('#'));
    }

    #[test]
    fn css_parses_cleanly_in_gtk() {
        super::run_gtk_test(|| {
            for dark in [false, true] {
                let provider = gtk::CssProvider::new();
                let errors = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
                let errs = errors.clone();
                provider.connect_parsing_error(move |_, section, error| {
                    errs.borrow_mut().push(format!("dark={dark} line {}: {}", section.start_location().lines() + 1, error));
                });
                provider.load_from_string(&stylesheet_for(dark));
                let list = errors.borrow();
                assert!(list.is_empty(), "GTK4 CSS parsing errors (dark={dark}): {list:?}");
            }
        });
    }

    #[test]
    fn inter_font_setting_preserves_size() {
        assert_eq!(inter_font_setting(Some("Adwaita Sans 11")), "Inter 11");
        assert_eq!(inter_font_setting(Some("Helvetica 10.5")), "Inter 10.5");
        assert_eq!(inter_font_setting(None), "Inter 11");
    }

    #[test]
    fn format_display_path_collapses_home() {
        let p = Path::new("/tmp/smartconnect-test");
        assert_eq!(format_display_path(p), "/tmp/smartconnect-test");
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from).filter(|h| !h.as_os_str().is_empty()) {
            assert_eq!(format_display_path(&home), "~");
            assert_eq!(format_display_path(&home.join("Phone")), "~/Phone");
        }
    }



    #[test]
    fn dialog_invariants_hold_across_all_redesigned_dialogs() {
        super::run_gtk_test(|| {
        use crate::components::DialogSize;
        use crate::updater::{build_update_dialog_for_state, UpdateDialogState, InstallTarget, ReleaseInfo};
        use crate::palette::{build_developer_dialog, DeveloperProfile};
        use std::rc::Rc;
        use gtk::prelude::*;

        let dummy_cb = Rc::new(|| {});

        // 1. Verify Software Update Dialog across all states
        let states = vec![
            UpdateDialogState::Checking,
            UpdateDialogState::UpToDate { checked_caption: "Checked just now".into() },
            UpdateDialogState::UpdateAvailable {
                release: ReleaseInfo {
                    tag_name: "v0.2.0".into(),
                    name: "Smart Connect v0.2.0".into(),
                    body: "## What's Changed\n* Added in-app updater\n* Redesigned modal dialogs".into(),
                    published_at: "2026-11-23".into(),
                    html_url: "https://github.com/Lalitmukesh69/smartconnect-Linux/releases/tag/v0.2.0".into(),
                    assets: vec![],
                },
                matched_asset: None,
            },
            UpdateDialogState::Downloading { fraction: 0.45, cur_mb: 2.7, total_mb: 5.9 },
            UpdateDialogState::ReadyToRestart,
            UpdateDialogState::Error { message: "Could not reach GitHub".into(), details: "Connection timed out".into() },
        ];

        let target = InstallTarget::SharunShared(std::path::PathBuf::from("/home/user/.local/opt/smartconnect-linux/shared/bin/smartconnect-gui"));

        for s in states {
            let prim = build_update_dialog_for_state(
                None,
                &s,
                &target,
                "0.1.0",
                dummy_cb.clone(),
                dummy_cb.clone(),
                dummy_cb.clone(),
                dummy_cb.clone(),
            );

            // Invariant: Width is 440px (Sm)
            assert_eq!(prim.dialog.content_width(), DialogSize::Sm.width());

            // Invariant: Count of primary buttons <= 1
            let mut primary_count = 0;
            let mut check_child = prim.footer_actions.first_child();
            while let Some(ch) = check_child {
                if ch.has_css_class("sc-btn-primary") || ch.has_css_class("suggested-action") {
                    primary_count += 1;
                }
                check_child = ch.next_sibling();
            }
            assert!(primary_count <= 1, "Software Update dialog has {} primary buttons (expected <= 1)", primary_count);
        }

        // 2. Verify About Developer Dialog (static snapshot)
        {
            let prim = build_developer_dialog(None, &DeveloperProfile::snapshot());

            // Invariant: Width is 600px (Lg)
            assert_eq!(prim.dialog.content_width(), DialogSize::Lg.width());

            // Invariant: Developer avatar stays compact (never blows up to image natural size)
            fn find_avatar(w: &gtk::Widget) -> Option<gtk::Widget> {
                if w.has_css_class("sc-dialog-avatar") {
                    return Some(w.clone());
                }
                let mut child = w.first_child();
                while let Some(ch) = child {
                    if let Some(found) = find_avatar(&ch) {
                        return Some(found);
                    }
                    child = ch.next_sibling();
                }
                None
            }
            let av = find_avatar(prim.body_box.upcast_ref()).expect("developer avatar widget");
            let (av_min_w, av_nat_w, _, _) = av.measure(gtk::Orientation::Horizontal, -1);
            let (av_min_h, av_nat_h, _, _) = av.measure(gtk::Orientation::Vertical, -1);
            assert!(av_min_w <= 72 && av_nat_w <= 72, "avatar width blew up: min={av_min_w} nat={av_nat_w}");
            assert!(av_min_h <= 72 && av_nat_h <= 72, "avatar height blew up: min={av_min_h} nat={av_nat_h}");

            // Invariant: Count of nested cards == 0
            fn count_nested_cards(w: &gtk::Widget) -> usize {
                let mut count = if w.has_css_class("sc-dev-card") || w.has_css_class("card") { 1 } else { 0 };
                let mut child = w.first_child();
                while let Some(ch) = child {
                    count += count_nested_cards(&ch);
                    child = ch.next_sibling();
                }
                count
            }
            let nested = count_nested_cards(prim.body_box.upcast_ref());
            assert_eq!(nested, 0, "About Developer dialog must have 0 nested cards");

            // Invariant: Count of primary buttons <= 1
            let mut primary_count = 0;
            let mut check_child = prim.footer_actions.first_child();
            while let Some(ch) = check_child {
                if ch.has_css_class("sc-btn-primary") || ch.has_css_class("suggested-action") {
                    primary_count += 1;
                }
                check_child = ch.next_sibling();
            }
            assert!(primary_count <= 1, "About Developer dialog has {} primary buttons (expected <= 1)", primary_count);
        }
        });
    }

    #[test]
    #[ignore]
    fn test_capture_dialog_redesign_screenshots() {
        if adw::init().is_err() { return; }
        use gtk::gsk::prelude::*;
        use gtk::prelude::*;
        use crate::updater::{build_update_dialog_for_state, UpdateDialogState, InstallTarget, ReleaseInfo, ReleaseAsset};
        use crate::palette::{build_developer_dialog, DeveloperProfile};
        use std::rc::Rc;

        let app = adw::Application::builder().application_id("dev.smartconnect.dialog.shots").build();
        let _ = app.register(None::<&gtk::gio::Cancellable>);
        crate::theme::apply_theme();

        let r = gtk::gsk::CairoRenderer::new();
        let _ = r.realize(None::<&gdk::Surface>);
        let art_dir = "/home/lalitmukesh/.gemini/antigravity/brain/06bb29b7-6cfe-49b1-a088-1f523ed5698c";

        let sizes = [(960, 600), (1280, 720), (1366, 768), (1920, 1080)];
        let target = InstallTarget::SharunShared(std::path::PathBuf::from("/home/lalitmukesh/.local/opt/smartconnect-linux/shared/bin/smartconnect-gui"));
        let dummy = Rc::new(|| {});

        let update_states = [
            ("checking", UpdateDialogState::Checking),
            ("uptodate", UpdateDialogState::UpToDate { checked_caption: "Checked just now".into() }),
            ("available", UpdateDialogState::UpdateAvailable {
                release: ReleaseInfo {
                    tag_name: "v0.2.0".into(),
                    name: "Smart Connect v0.2.0".into(),
                    body: "## What's Changed\n* Added in-app software updater with atomic replacements\n* Redesigned modal dialogs using 2026 design system tokens".into(),
                    published_at: "2026-11-23".into(),
                    html_url: "https://github.com/Lalitmukesh69/smartconnect-Linux/releases/tag/v0.2.0".into(),
                    assets: vec![ReleaseAsset {
                        name: "smartconnect-gui".into(),
                        size: 5_926_608,
                        browser_download_url: "https://github.com/Lalitmukesh69/smartconnect-Linux/releases/download/v0.2.0/smartconnect-gui".into(),
                    }],
                },
                matched_asset: Some(ReleaseAsset {
                    name: "smartconnect-gui".into(),
                    size: 5_926_608,
                    browser_download_url: "https://github.com/Lalitmukesh69/smartconnect-Linux/releases/download/v0.2.0/smartconnect-gui".into(),
                }),
            }),
            ("downloading", UpdateDialogState::Downloading { fraction: 0.62, cur_mb: 3.6, total_mb: 5.9 }),
            ("ready", UpdateDialogState::ReadyToRestart),
            ("error", UpdateDialogState::Error { message: "Could not reach GitHub releases API".into(), details: "HTTP 403: API rate limit exceeded for IP".into() }),
        ];

        let dev_states = [
            ("static", DeveloperProfile::snapshot()),
        ];

        for (w, h) in sizes {
            // Render Software Update Dialog states
            for (st_name, st) in &update_states {
                let win = adw::ApplicationWindow::builder()
                    .application(&app)
                    .default_width(w)
                    .default_height(h)
                    .css_classes(["sc-root"])
                    .build();

                let prim = build_update_dialog_for_state(None, st, &target, "0.1.0", dummy.clone(), dummy.clone(), dummy.clone(), dummy.clone());

                let canvas = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .width_request(w)
                    .height_request(h)
                    .css_classes(["sc-canvas"])
                    .build();

                let scrim = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .width_request(w)
                    .height_request(h)
                    .css_classes(["sc-dialog-scrim"])
                    .hexpand(true)
                    .vexpand(true)
                    .build();

                let centering = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .hexpand(true)
                    .vexpand(true)
                    .halign(gtk::Align::Center)
                    .valign(gtk::Align::Center)
                    .build();

                prim.root.unparent();
                centering.append(&prim.root);
                scrim.append(&centering);
                canvas.append(&scrim);

                win.set_content(Some(&canvas));
                win.present();

                for _ in 0..30 { gtk::glib::MainContext::default().iteration(false); }

                let snap = gtk::Snapshot::new();
                let paintable = gtk::WidgetPaintable::new(Some(&canvas));
                paintable.snapshot(&snap, w as f64, h as f64);
                if let Some(node) = snap.to_node() {
                    let texture = r.render_texture(&node, None);
                    let out_path = format!("{}/dialog_update_{}_{}x{}.png", art_dir, st_name, w, h);
                    let _ = texture.save_to_png(&out_path);
                    println!("Rendered: {}", out_path);
                }

                if w == 1280 && h == 720 {
                    let c_snap = gtk::Snapshot::new();
                    let c_paintable = gtk::WidgetPaintable::new(Some(&prim.root));
                    let cw = (prim.root.width() as f64).max(440.0);
                    let ch = (prim.root.height() as f64).max(300.0);
                    c_paintable.snapshot(&c_snap, cw, ch);
                    if let Some(c_node) = c_snap.to_node() {
                        let c_tex = r.render_texture(&c_node, None);
                        let c_path = format!("{}/after_dialog_update_{}.png", art_dir, st_name);
                        let _ = c_tex.save_to_png(&c_path);
                        println!("Rendered closeup: {}", c_path);
                    }
                }

                win.close();
                for _ in 0..10 { gtk::glib::MainContext::default().iteration(false); }
            }

            // Render About Developer Dialog states
            for (st_name, st) in &dev_states {
                let win = adw::ApplicationWindow::builder()
                    .application(&app)
                    .default_width(w)
                    .default_height(h)
                    .css_classes(["sc-root"])
                    .build();

                let prim = build_developer_dialog(None, st);

                let canvas = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .width_request(w)
                    .height_request(h)
                    .css_classes(["sc-canvas"])
                    .build();

                let scrim = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .width_request(w)
                    .height_request(h)
                    .css_classes(["sc-dialog-scrim"])
                    .hexpand(true)
                    .vexpand(true)
                    .build();

                let centering = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .hexpand(true)
                    .vexpand(true)
                    .halign(gtk::Align::Center)
                    .valign(gtk::Align::Center)
                    .build();

                prim.root.unparent();
                centering.append(&prim.root);
                scrim.append(&centering);
                canvas.append(&scrim);

                win.set_content(Some(&canvas));
                win.present();

                for _ in 0..30 { gtk::glib::MainContext::default().iteration(false); }

                let snap = gtk::Snapshot::new();
                let paintable = gtk::WidgetPaintable::new(Some(&canvas));
                paintable.snapshot(&snap, w as f64, h as f64);
                if let Some(node) = snap.to_node() {
                    let texture = r.render_texture(&node, None);
                    let out_path = format!("{}/dialog_developer_{}_{}x{}.png", art_dir, st_name, w, h);
                    let _ = texture.save_to_png(&out_path);
                    println!("Rendered: {}", out_path);
                }

                if w == 1280 && h == 720 {
                    let c_snap = gtk::Snapshot::new();
                    let c_paintable = gtk::WidgetPaintable::new(Some(&prim.root));
                    let cw = (prim.root.width() as f64).max(440.0);
                    let ch = (prim.root.height() as f64).max(300.0);
                    c_paintable.snapshot(&c_snap, cw, ch);
                    if let Some(c_node) = c_snap.to_node() {
                        let c_tex = r.render_texture(&c_node, None);
                        let c_path = format!("{}/after_dialog_developer_{}.png", art_dir, st_name);
                        let _ = c_tex.save_to_png(&c_path);
                        println!("Rendered closeup: {}", c_path);
                    }
                }

                win.close();
                for _ in 0..10 { gtk::glib::MainContext::default().iteration(false); }
            }
        }
    }

    #[test]
    #[ignore]
    fn test_capture_redesign_screenshots() {
        if adw::init().is_err() { return; }
        use gtk::gsk::prelude::*;
        use gtk::prelude::*;

        let app = adw::Application::builder().application_id("dev.smartconnect.redesign").build();
        let _ = app.register(None::<&gtk::gio::Cancellable>);
        let ui = crate::window::Ui::new(&app);
        crate::theme::apply_theme();

        let r = gtk::gsk::CairoRenderer::new();
        let _ = r.realize(None::<&gdk::Surface>);

        let art_dir = "/home/lalitmukesh/.gemini/antigravity/brain/06bb29b7-6cfe-49b1-a088-1f523ed5698c";

        let sizes = [(960, 600), (1280, 720), (1366, 768), (1920, 1080)];
        let tabs = ["phone", "apps", "display", "files", "notifications"];

        for (w, h) in sizes {
            ui.window().set_default_size(w, h);
            ui.window().set_size_request(w, h);
            ui.window().present();

            for tab in tabs {
                ui.switch_tab(tab);
                for _ in 0..25 {
                    gtk::glib::MainContext::default().iteration(false);
                }
                let snap = gtk::Snapshot::new();
                let paintable = gtk::WidgetPaintable::new(Some(ui.window()));
                paintable.snapshot(&snap, w as f64, h as f64);
                if let Some(node) = snap.to_node() {
                    let texture = r.render_texture(&node, None);
                    let out_path = format!("{}/after_{}_{}x{}.png", art_dir, tab, w, h);
                    let _ = texture.save_to_png(&out_path);
                    println!("Rendered redesign capture: {}", out_path);
                }
            }
        }
    }

    #[test]
    fn brand_logos_decode_clamp_and_follow_theme_mode() {
        super::run_gtk_test(|| {
            let light_tex = brand_logo_texture(false).expect("light topbar logo PNG must decode");
            let dark_tex = brand_logo_texture(true).expect("dark topbar logo PNG must decode");
            assert_eq!((light_tex.width(), light_tex.height()), (160, 80));
            assert_eq!((dark_tex.width(), dark_tex.height()), (160, 80));
            assert_ne!(light_tex, dark_tex);

            set_theme_mode(ThemeMode::Day);
            let widget = brand_logo_widget(22);
            let (min_w, nat_w, _, _) = widget.measure(gtk::Orientation::Horizontal, -1);
            let (min_h, nat_h, _, _) = widget.measure(gtk::Orientation::Vertical, -1);
            assert!(min_w <= 44 && nat_w <= 44, "brand logo expanded too wide: min={min_w} nat={nat_w}");
            assert!(min_h <= 22 && nat_h <= 22, "brand logo expanded too tall: min={min_h} nat={nat_h}");

            let pic = widget
                .first_child()
                .and_then(|c| c.first_child())
                .and_downcast::<gtk::Picture>()
                .expect("clamped brand Picture");
            assert_eq!(pic.paintable().as_ref(), Some(light_tex.upcast_ref()));

            set_theme_mode(ThemeMode::Night);
            assert_eq!(pic.paintable().as_ref(), Some(dark_tex.upcast_ref()));

            set_theme_mode(ThemeMode::Day);
            assert_eq!(pic.paintable().as_ref(), Some(light_tex.upcast_ref()));
        });
    }

}
