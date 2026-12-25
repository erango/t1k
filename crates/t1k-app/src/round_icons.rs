//! Prism's icons (canvas "T1K in Apple's design language", boards 1 and 16): one family on a
//! 16-unit grid, 1.4 strokes with round ends and joins, corners that curve. GPUI rasterizes
//! them once per size and tints them, so they stay smooth and cost nothing per frame.
//! Phosphor keeps the drawn icons in `icons.rs`.

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{prelude::*, px, svg, AnyElement, AssetSource, Hsla, SharedString};

/// Whether icons draw rounded: follows the design, app-wide.
static ROUND: AtomicBool = AtomicBool::new(false);

pub fn set(round: bool) {
    ROUND.store(round, Ordering::Relaxed);
}

pub fn on() -> bool {
    ROUND.load(Ordering::Relaxed)
}

/// A sheet of paper with a folded corner, on its own 18 × 20 grid: files and documents add a
/// mark inside it, with a finer line.
const PAGE: &str = "M5 1.7h5.6L15 6.1v10.2a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V3.7a2 2 0 0 1 2-2ZM10.6 1.7v3A1.4 1.4 0 0 0 12 6.1h3";

/// The canvas's own marks, at their own sizes and weights (small marks are heavier): name, the
/// width and height they're drawn on, the square box they're centered in, stroke, path.
const MARKS: &[(&str, f32, f32, f32, f32, &str)] = &[
    ("left", 9., 15., 16., 1.8, "M7.5 1.5 1.5 7.5l6 6"),
    ("right", 9., 15., 16., 1.8, "m1.5 1.5 6 6-6 6"),
    ("plus", 15., 15., 16., 1.6, "M7.5 1.5v12M1.5 7.5h12"),
    ("search", 13., 13., 14., 1.5, "M5.5 1.3a4.2 4.2 0 1 1 0 8.4 4.2 4.2 0 0 1 0-8.4ZM8.8 8.8l3 3"),
    ("check", 12., 12., 12., 1.9, "M2 6.5 4.7 9 10 3"),
    ("close", 10., 10., 14., 1.6, "m1 1 8 8M9 1 1 9"),
    ("open", 9., 9., 9., 1.6, "M1.2 2.8 4.5 6.2 7.8 2.8"),
    ("folded", 9., 9., 9., 1.6, "M2.8 1.2 6.2 4.5 2.8 7.8"),
    ("inspector", 18., 14., 18., 1.4, "M3.7.7h10.6a3 3 0 0 1 3 3v6.6a3 3 0 0 1-3 3H3.7a3 3 0 0 1-3-3V3.7a3 3 0 0 1 3-3ZM11.5 1v12M13.5 4h2M13.5 6.5h2"),
    ("cargo", 26., 26., 26., 2.2, "M13 9A4 4 0 1 1 13 17 4 4 0 0 1 13 9ZM13 5.5V7M13 19V20.5M5.5 13H7M19 13H20.5M7.7 7.7 8.8 8.8M17.2 17.2 18.3 18.3M18.3 7.7 17.2 8.8M8.8 17.2 7.7 18.3"),
    ("node", 26., 26., 26., 2., "M13 6 19 9.5V16.5L13 20 7 16.5V9.5Z"),
    ("prompt", 26., 26., 26., 2., "M7.5 9l4 4-4 4M13.5 17.5h5"),
];

/// Name, and its path. `+` in front: a mark on `PAGE`. `*` in front: filled
/// instead of stroked. After a `~`: drawn faint.
const ICONS: &[(&str, &str)] = &[
    // Window and toolbar.
    ("more", "*M3.4 6.75a1.25 1.25 0 1 1 0 2.5 1.25 1.25 0 0 1 0-2.5ZM8 6.75a1.25 1.25 0 1 1 0 2.5 1.25 1.25 0 0 1 0-2.5ZM12.6 6.75a1.25 1.25 0 1 1 0 2.5 1.25 1.25 0 0 1 0-2.5Z"),
    ("collapse-right", "M3.6 3.6 8 8l-4.4 4.4M8.4 3.6 12.8 8l-4.4 4.4"),
    ("sliders", "M1.8 4.2h6.4M12.4 4.2h1.8M10.3 2.4a1.8 1.8 0 1 1 0 3.6 1.8 1.8 0 0 1 0-3.6ZM14.2 11.8H7.8M3.6 11.8H1.8M5.7 10a1.8 1.8 0 1 1 0 3.6 1.8 1.8 0 0 1 0-3.6Z"),
    ("fewer", "M2 3.8h12M2 12.2h6.2~M2 8h12"),
    ("tray", "M4.6 2.6h6.8a1.6 1.6 0 0 1 1.5 1l1.3 4.6v3.4a1.8 1.8 0 0 1-1.8 1.8H3.6a1.8 1.8 0 0 1-1.8-1.8V8.2l1.3-4.6a1.6 1.6 0 0 1 1.5-1ZM1.8 8.4h2.6a1 1 0 0 1 .9.6l.3.6a1 1 0 0 0 .9.6h3a1 1 0 0 0 .9-.6l.3-.6a1 1 0 0 1 .9-.6h2.6"),
    ("tiles", "M3.1 1.7h2.2a1.5 1.5 0 0 1 1.5 1.5v2.2a1.5 1.5 0 0 1-1.5 1.5H3.1a1.5 1.5 0 0 1-1.5-1.5V3.2a1.5 1.5 0 0 1 1.5-1.5ZM10.7 1.7h2.2a1.5 1.5 0 0 1 1.5 1.5v2.2a1.5 1.5 0 0 1-1.5 1.5h-2.2a1.5 1.5 0 0 1-1.5-1.5V3.2a1.5 1.5 0 0 1 1.5-1.5ZM3.1 9.1h2.2a1.5 1.5 0 0 1 1.5 1.5v2.2a1.5 1.5 0 0 1-1.5 1.5H3.1a1.5 1.5 0 0 1-1.5-1.5v-2.2a1.5 1.5 0 0 1 1.5-1.5ZM10.7 9.1h2.2a1.5 1.5 0 0 1 1.5 1.5v2.2a1.5 1.5 0 0 1-1.5 1.5h-2.2a1.5 1.5 0 0 1-1.5-1.5v-2.2a1.5 1.5 0 0 1 1.5-1.5Z"),
    // Small marks.
    ("clock", "M8 2a6 6 0 1 1 0 12A6 6 0 0 1 8 2ZM8 4.8V8l2.2 1.4"),
    ("refresh", "M13.4 8a5.4 5.4 0 1 1-1.7-3.9L13.4 5.6M13.4 2.4v3.2h-3.2"),
    ("reopen", "M2.6 8a5.4 5.4 0 1 0 1.7-3.9L2.6 5.6M2.6 2.4v3.2h3.2"),
    ("ring", "M8 3.4a4.6 4.6 0 1 1 0 9.2 4.6 4.6 0 0 1 0-9.2Z"),
    ("lock", "M4.6 7h6.8A1.6 1.6 0 0 1 13 8.6v3.6a1.6 1.6 0 0 1-1.6 1.6H4.6A1.6 1.6 0 0 1 3 12.2V8.6A1.6 1.6 0 0 1 4.6 7ZM5.2 7V5a2.8 2.8 0 0 1 5.6 0v2"),
    ("pin", "M5.4 2h5.2M6.2 2v3.8c0 .5-.2.9-.6 1.2L4.2 8.2c-.7.6-.3 1.6.6 1.6h6.4c.9 0 1.3-1 .6-1.6L10.4 7a1.6 1.6 0 0 1-.6-1.2V2M8 9.8v4.2"),
    ("speaker", "M8 3.4v9.2c0 .6-.7.9-1.1.5L4.4 10.8H2.8a1 1 0 0 1-1-1V6.2a1 1 0 0 1 1-1h1.6l2.5-2.3c.4-.4 1.1-.1 1.1.5ZM10.4 6a2.8 2.8 0 0 1 0 4M12.3 4.2a5.4 5.4 0 0 1 0 7.6"),
    ("speaker-off", "M8 3.4v9.2c0 .6-.7.9-1.1.5L4.4 10.8H2.8a1 1 0 0 1-1-1V6.2a1 1 0 0 1 1-1h1.6l2.5-2.3c.4-.4 1.1-.1 1.1.5ZM10.8 6.2l3.6 3.6M14.4 6.2l-3.6 3.6"),
    ("deploy", "M5 12.6h-.6A2.9 2.9 0 0 1 4 6.8a4.1 4.1 0 0 1 8-.3 3.1 3.1 0 0 1-.3 6.1H11M8 14V8.8M6 10.6l2-2 2 2"),
    ("bolt", "M9 1.8 3.6 8.6a.6.6 0 0 0 .5 1h3.4L7 14.2l5.4-6.8a.6.6 0 0 0-.5-1H8.5Z"),
    ("alert-disc", "*M8 .8a7.2 7.2 0 1 1 0 14.4A7.2 7.2 0 0 1 8 .8Z"),
    ("alert-stop", "*M6.7 1.9a1.5 1.5 0 0 1 2.6 0l5.9 10.6a1.5 1.5 0 0 1-1.3 2.2H2.1a1.5 1.5 0 0 1-1.3-2.2Z"),
    // Outputs.
    ("page", "+"),
    ("doc", "+M6 10.5h6M6 13.5h4"),
    ("merge", "M4.4 1.8a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4ZM4.4 10.8a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4ZM11.8 7.4a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4ZM4.4 5.2v5.6M4.4 5.2c0 2.6 2 3.9 5.7 3.9"),
    ("pr-open", "M4 1.8a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4ZM4 10.8a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4ZM12 10.8a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4ZM4 5.2v5.6M12 10.8V5.5a2 2 0 0 0-2-2H7.6M9.3 1.7 7.5 3.5l1.8 1.8"),
    ("pr-closed", "M4 1.8a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4ZM4 10.8a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4ZM12 10.8a1.7 1.7 0 1 1 0 3.4 1.7 1.7 0 0 1 0-3.4ZM4 5.2v5.6M12 10.8V8M10.3 2.1l3.4 3.4M13.7 2.1l-3.4 3.4"),
    ("chain", "M6.7 9.3a2.7 2.7 0 0 0 3.9 0l2.4-2.4A2.7 2.7 0 0 0 9.1 3l-.9.9M9.3 6.7a2.7 2.7 0 0 0-3.9 0L3 9.1A2.7 2.7 0 0 0 6.9 13l.9-.9"),
    ("folder", "M3.4 2.8h2.7c.5 0 .9.2 1.2.5l.9 1c.3.3.7.5 1.2.5h3.2a1.6 1.6 0 0 1 1.6 1.6v5.2a1.6 1.6 0 0 1-1.6 1.6H3.4a1.6 1.6 0 0 1-1.6-1.6V4.4a1.6 1.6 0 0 1 1.6-1.6Z"),
    ("closed", "M4 4l8 8M12 4l-8 8"),
    ("chart", "M2.4 2.4v9.4a1.8 1.8 0 0 0 1.8 1.8h9.4M6 10.4V8.2M9.2 10.4V5.4M12.4 10.4V3"),
    ("motion", "M4 2.8h8a2.2 2.2 0 0 1 2.2 2.2v6A2.2 2.2 0 0 1 12 13.2H4A2.2 2.2 0 0 1 1.8 11V5A2.2 2.2 0 0 1 4 2.8ZM6.8 6.1v3.8c0 .3.3.5.6.3l3-1.9c.2-.1.2-.5 0-.6l-3-1.9c-.3-.2-.6 0-.6.3Z"),
    ("slides", "M3.6 2.4h8.8a1.8 1.8 0 0 1 1.8 1.8v4.8a1.8 1.8 0 0 1-1.8 1.8H3.6A1.8 1.8 0 0 1 1.8 9V4.2a1.8 1.8 0 0 1 1.8-1.8ZM8 10.8v2.8M5.4 13.6h5.2"),
    ("design", "M10.2 1.8a4 4 0 1 1 0 8 4 4 0 0 1 0-8ZM6.2 6.2H3.6A1.8 1.8 0 0 0 1.8 8v4.4a1.8 1.8 0 0 0 1.8 1.8H8a1.8 1.8 0 0 0 1.8-1.8V9.8"),
    ("code", "M5.4 4.2 1.8 8l3.6 3.8M10.6 4.2 14.2 8l-3.6 3.8"),
    ("map", "M5.8 2.4 2.5 3.8a1.1 1.1 0 0 0-.7 1v7.5c0 .8.8 1.3 1.5 1l2.5-1.1 4.4 1.8 3.3-1.4a1.1 1.1 0 0 0 .7-1V4.1c0-.8-.8-1.3-1.5-1l-2.5 1.1ZM5.8 2.4v9.8M10.2 4.2V14"),
    ("calendar", "M4 3.2h8A2.2 2.2 0 0 1 14.2 5.4v6.4A2.2 2.2 0 0 1 12 14H4a2.2 2.2 0 0 1-2.2-2.2V5.4A2.2 2.2 0 0 1 4 3.2ZM1.8 6.8h12.4M5.2 1.8v2.6M10.8 1.8v2.6"),
    ("game", "M5 4h6a3.2 3.2 0 0 1 3.1 2.5l.7 3.1a1.9 1.9 0 0 1-3.2 1.8l-1-1H5.4l-1 1a1.9 1.9 0 0 1-3.2-1.8l.7-3.1A3.2 3.2 0 0 1 5 4ZM5.4 6v2.4M4.2 7.2h2.4M10.6 7.2h.01"),
    ("link", "+M6.8 14l4.4-4.4M7.8 9.6h3.4V13"),
    ("table", "M4 2.8h8A2.2 2.2 0 0 1 14.2 5v6a2.2 2.2 0 0 1-2.2 2.2H4A2.2 2.2 0 0 1 1.8 11V5A2.2 2.2 0 0 1 4 2.8ZM1.8 6.3h12.4M1.8 9.8h12.4M6.2 2.8v10.4"),
    ("dashboard", "M3.3 1.8h1.9a1.5 1.5 0 0 1 1.5 1.5v3.6a1.5 1.5 0 0 1-1.5 1.5H3.3a1.5 1.5 0 0 1-1.5-1.5V3.3a1.5 1.5 0 0 1 1.5-1.5ZM10.8 1.8h1.9a1.5 1.5 0 0 1 1.5 1.5v.8a1.5 1.5 0 0 1-1.5 1.5h-1.9a1.5 1.5 0 0 1-1.5-1.5v-.8a1.5 1.5 0 0 1 1.5-1.5ZM10.8 7.6h1.9a1.5 1.5 0 0 1 1.5 1.5v3.6a1.5 1.5 0 0 1-1.5 1.5h-1.9a1.5 1.5 0 0 1-1.5-1.5V9.1a1.5 1.5 0 0 1 1.5-1.5ZM3.3 10.4h1.9a1.5 1.5 0 0 1 1.5 1.5v.8a1.5 1.5 0 0 1-1.5 1.5H3.3a1.5 1.5 0 0 1-1.5-1.5v-.8a1.5 1.5 0 0 1 1.5-1.5Z"),
    // Ticket trackers.
    ("t-linear", "M8 1.8a6.2 6.2 0 1 1 0 12.4A6.2 6.2 0 0 1 8 1.8ZM2.2 10.2l3.6 3.6M1.9 7.1l7 7M3.2 4.1l8.7 8.7"),
    ("t-jira", "M9.1 2.3l4.6 4.6a1.6 1.6 0 0 1 0 2.2l-4.6 4.6a1.6 1.6 0 0 1-2.2 0L2.3 9.1a1.6 1.6 0 0 1 0-2.2l4.6-4.6a1.6 1.6 0 0 1 2.2 0ZM8 5.3 10.7 8 8 10.7 5.3 8Z"),
    ("t-gitlab", "M8 14 2.2 9.7a1.1 1.1 0 0 1-.4-1.2L3.4 3c.1-.4.6-.4.8 0L5.6 7h4.8l1.4-4c.2-.4.7-.4.8 0l1.6 5.5a1.1 1.1 0 0 1-.4 1.2Z"),
    ("t-shortcut", "M8.1 2.7 2.6 9.1a1.2 1.2 0 0 0 .2 1.7l3.1 2.7a1.2 1.2 0 0 0 1.7-.1l5.5-6.4a1.2 1.2 0 0 0-.1-1.7L9.8 2.6a1.2 1.2 0 0 0-1.7.1ZM5.7 5.9l4.6 4"),
    ("t-asana", "M8 2.2a2.4 2.4 0 1 1 0 4.8 2.4 2.4 0 0 1 0-4.8ZM4.2 8.8a2.4 2.4 0 1 1 0 4.8 2.4 2.4 0 0 1 0-4.8ZM11.8 8.8a2.4 2.4 0 1 1 0 4.8 2.4 2.4 0 0 1 0-4.8Z"),
    ("t-clickup", "M3.4 7.2 8 3l4.6 4.2M2.8 10.8A6.8 6.8 0 0 0 8 13.4a6.8 6.8 0 0 0 5.2-2.6"),
    ("t-trello", "M4 1.8h8A2.2 2.2 0 0 1 14.2 4v8a2.2 2.2 0 0 1-2.2 2.2H4A2.2 2.2 0 0 1 1.8 12V4A2.2 2.2 0 0 1 4 1.8ZM5.6 4.8v6.4M10.4 4.8v3.2"),
    ("t-azure", "M4 2.8h8A2.2 2.2 0 0 1 14.2 5v6a2.2 2.2 0 0 1-2.2 2.2H4A2.2 2.2 0 0 1 1.8 11V5A2.2 2.2 0 0 1 4 2.8ZM5 8.2l2.2 2.2L11 5.8"),
    ("t-youtrack", "M8 1.8a6.2 6.2 0 1 1 0 12.4A6.2 6.2 0 0 1 8 1.8ZM5 11l6-6M5 5l3 3"),
    ("t-sentry", "M10.8 13.2h2.4c.8 0 1.3-.9.9-1.6L8.9 2.7a1 1 0 0 0-1.8 0L1.9 11.6c-.4.7.1 1.6.9 1.6h3.4a5 5 0 0 0-2.1-4.1"),
    ("t-github", "M8 1.8a6.2 6.2 0 1 1 0 12.4A6.2 6.2 0 0 1 8 1.8ZM8 7.3a.7.7 0 1 1 0 1.4.7.7 0 0 1 0-1.4Z"),
    // The Context pane.
    ("x-terminal", "M4 2.8h8A2.2 2.2 0 0 1 14.2 5v6a2.2 2.2 0 0 1-2.2 2.2H4A2.2 2.2 0 0 1 1.8 11V5A2.2 2.2 0 0 1 4 2.8ZM4.6 6l2 2-2 2M8.6 10h2.6"),
    ("x-pencil", "M2.4 13.6l.6-2.8 7.7-7.7a1.55 1.55 0 0 1 2.2 2.2L5.2 13ZM9.4 4.4l2.2 2.2"),
    ("x-doc-plus", "+M9 9.4v5M6.5 11.9h5"),
    ("x-search", "M7 2.6a4.4 4.4 0 1 1 0 8.8 4.4 4.4 0 0 1 0-8.8ZM10.3 10.3l3.2 3.2"),
    ("x-globe", "M8 1.8a6.2 6.2 0 1 1 0 12.4A6.2 6.2 0 0 1 8 1.8ZM1.8 8h12.4M8 1.8c1.7 1.7 2.5 3.8 2.5 6.2S9.7 12.5 8 14.2C6.3 12.5 5.5 10.4 5.5 8S6.3 3.5 8 1.8Z"),
    ("x-agent", "M6 2.8a2.4 2.4 0 1 1 0 4.8 2.4 2.4 0 0 1 0-4.8ZM1.8 13.4c.2-2.4 1.8-3.8 4.2-3.8s4 1.4 4.2 3.8M12.8 5.6v4M10.8 7.6h4"),
    ("x-check", "M1.8 4.4 3 5.6l2.2-2.8M1.8 10.8 3 12l2.2-2.8M8 4.4h6.2M8 10.8h6.2"),
    ("x-wrench", "M13.9 4.6a3.9 3.9 0 0 1-5.2 4.5l-4.3 4.3a1.3 1.3 0 0 1-1.8-1.8l4.3-4.3a3.9 3.9 0 0 1 4.5-5.2L9.2 4.3l.4 2.1 2.1.4Z"),
    ("x-plug", "M5.8 1.8v3.2M10.2 1.8v3.2M4.4 5h7.2a.8.8 0 0 1 .8.8v1.4a4.4 4.4 0 0 1-8.8 0V5.8a.8.8 0 0 1 .8-.8ZM8 11.6v2.6"),
    ("x-chrome", "M8 1.8a6.2 6.2 0 1 1 0 12.4A6.2 6.2 0 0 1 8 1.8ZM8 5.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5ZM8 5.5h5.6M5.8 9.2 3 4.4M10.2 9.2l-2.8 4.9"),
    ("x-info", "M8 1.8a6.2 6.2 0 1 1 0 12.4A6.2 6.2 0 0 1 8 1.8ZM8 7.4v3.6M8 5h.01"),
    ("x-broadcast", "M8 7a1 1 0 1 1 0 2 1 1 0 0 1 0-2ZM10.7 5.3a3.8 3.8 0 0 1 0 5.4M5.3 5.3a3.8 3.8 0 0 0 0 5.4M12.8 3.2a6.8 6.8 0 0 1 0 9.6M3.2 3.2a6.8 6.8 0 0 0 0 9.6"),
    ("x-broadcast-off", "M6.6 6.6l2.8 2.8M9.4 6.6 6.6 9.4M12.8 3.2a6.8 6.8 0 0 1 0 9.6M3.2 3.2a6.8 6.8 0 0 0 0 9.6"),
    // Files.
    ("f-code", "+M7.4 9.6 5.6 11.8l1.8 2.2M10.6 9.6l1.8 2.2-1.8 2.2"),
    ("f-data", "+M7.6 9.2c-1 0-1.3.5-1.3 1.1 0 .8-.2 1.3-1 1.5.8.2 1 .7 1 1.5 0 .6.3 1.1 1.3 1.1M10.4 9.2c1 0 1.3.5 1.3 1.1 0 .8.2 1.3 1 1.5-.8.2-1 .7-1 1.5 0 .6-.3 1.1-1.3 1.1"),
    ("f-web", "+M6.8 9.8 5.2 11.8l1.6 2M11.2 9.8l1.6 2-1.6 2M9.6 9.2l-1.2 5.2"),
    ("f-markdown", "+M8 9.2l-.8 5.4M11 9.2l-.8 5.4M6 10.8h6.4M5.6 13H12"),
    ("f-text", "+M6 10h6M6 12.5h6M6 15h3.4"),
    ("f-table", "+M6.4 9.2h5.2a.9.9 0 0 1 .9.9v4a.9.9 0 0 1-.9.9H6.4a.9.9 0 0 1-.9-.9v-4a.9.9 0 0 1 .9-.9ZM5.5 12.1h7M9 9.2V15"),
    ("f-image", "+M5.4 15.2l2-2.5a.7.7 0 0 1 1.1 0l.8 1 1-1.3a.7.7 0 0 1 1.1 0l1.2 1.6M7 9.9h.01"),
    ("f-pdf", "+M6 11h6v2H6Z"),
    ("f-archive", "+M9 8.6v.01M9 10.7v.01M9 13a1.1 1.1 0 1 1 0 2.2A1.1 1.1 0 0 1 9 13Z"),
    ("f-shell", "+M6 9.8l2 2-2 2M9.4 14.4h2.8"),
    ("f-config", "+M5.8 10.4h6.4M5.8 13.8h6.4M7.6 9.4v2M10.4 12.8v2"),
    ("f-lock", "+M6.8 11.6h4.4a.8.8 0 0 1 .8.8v1.9a.8.8 0 0 1-.8.8H6.8a.8.8 0 0 1-.8-.8v-1.9a.8.8 0 0 1 .8-.8ZM7.2 11.6v-1a1.8 1.8 0 0 1 3.6 0v1"),
];

fn find(name: &str) -> &'static str {
    ICONS.iter().find(|(n, _)| *n == name).map_or("+", |(_, d)| d)
}

fn document(name: &str) -> String {
    let line = |d: &str, width: f32, opacity: f32| {
        format!("<path d=\"{d}\" fill=\"none\" stroke=\"#000\" stroke-width=\"{width}\" stroke-opacity=\"{opacity}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>")
    };
    let page = |x: f32, y: f32, side: f32, body: String| {
        format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{side}\" height=\"{side}\" viewBox=\"{x} {y} {side} {side}\">{body}</svg>")
    };
    if let Some((_, w, h, side, stroke, d)) = MARKS.iter().find(|m| m.0 == name) {
        return page((w - side) / 2., (h - side) / 2., *side, line(d, *stroke, 1.));
    }
    let d = find(name);
    if let Some(mark) = d.strip_prefix('+') {
        return page(-1., 0., 20., line(PAGE, 1.4, 1.) + &if mark.is_empty() { String::new() } else { line(mark, 1.2, 1.) });
    }
    let body = if let Some(d) = d.strip_prefix('*') {
        format!("<path d=\"{d}\"/>")
    } else if let Some((d, faint)) = d.split_once('~') {
        line(d, 1.4, 1.) + &line(faint, 1.4, 0.35)
    } else {
        line(d, 1.4, 1.)
    };
    page(0., 0., 16., body)
}

/// Whether `name` is drawn on the sheet of paper, whose grid is 20 to the others' 16.
fn on_page(name: &str) -> bool {
    !MARKS.iter().any(|m| m.0 == name) && find(name).starts_with('+')
}

/// The icon `name` at `size`, or a plain page when there's none by that name. Pages draw a
/// quarter larger, so their lines weigh the same as the rest.
pub fn draw(name: &str, color: Hsla, size: f32) -> AnyElement {
    let size = if on_page(name) { size * 1.25 } else { size };
    svg().path(SharedString::from(format!("round/{name}"))).size(px(size)).flex_none().text_color(color).into_any_element()
}

/// Serves the icons to GPUI.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(path.strip_prefix("round/").map(|n| Cow::Owned(document(n).into_bytes())))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every kind Phosphor draws has a rounded icon (without one it would show a plain page).
    #[test]
    fn no_kind_is_missing() {
        let drawn = include_str!("icons.rs");
        let kinds = drawn.split('"').filter(|w| ["t-", "x-", "f-"].iter().any(|p| w.starts_with(p) && w.len() > 2));
        for k in kinds.chain(["merge", "chain", "folder", "closed", "pr-open", "pr-closed", "chart", "motion", "slides", "doc", "design", "code", "map", "calendar", "game", "link", "table", "dashboard"]) {
            assert!(ICONS.iter().any(|(n, _)| *n == k), "{k}");
        }
    }
}
