//! Themes: terminal palettes plus UI chrome colors derived from them.
//!
//! Every theme is one terminal palette. The window chrome (tab bar, sidebar, borders, text
//! tiers, status colors) is derived from it, so any theme, built-in or imported later, gives a
//! matching UI. Derivation rules live in `docs/design.md` (Appearance).

mod builtin;
pub mod import;

use std::borrow::Cow;
use std::path::Path;
use std::sync::Mutex;

use gpui::{Hsla, Rgba};
use t1k_terminal::palette::Palette;
use t1k_terminal::Rgb;

pub use builtin::BUILTIN;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Dark,
    Light,
}

/// How the app picks between the dark and light theme slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AppearanceMode {
    #[default]
    System,
    Dark,
    Light,
}

/// A theme as declared: hex colors, ANSI 0-15, optional accent override.
#[derive(Clone, Debug)]
pub struct Theme {
    pub name: Cow<'static, str>,
    pub appearance: Appearance,
    pub fg: u32,
    pub bg: u32,
    pub cursor: u32,
    pub selection: u32,
    pub ansi: [u32; 16],
    /// UI accent (selected-tab bar, unread). Defaults to ANSI blue.
    pub accent: Option<u32>,
}

/// Chrome colors for the app UI. Names follow the tokens in `docs/design.md`.
#[derive(Clone, Copy, Debug)]
pub struct UiColors {
    pub bg_chrome: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_terminal: Hsla,
    pub bg_raised: Hsla,
    pub bg_hover: Hsla,
    /// Hover fill on the sidebar (its own shade, since the sidebar isn't the terminal's).
    pub sidebar_hover: Hsla,
    /// Hairline between the sidebar and the terminal (broken where the selected tab joins).
    pub sidebar_edge: Hsla,
    pub bg_selected: Hsla,
    pub bg_control: Hsla,
    pub border: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_tertiary: Hsla,
    pub text_quiet: Hsla,
    pub text_disabled: Hsla,
    pub accent: Hsla,
    /// Text on an accent fill (primary buttons, on pills): dark on a light accent, white on a
    /// dark one, so it always reads.
    pub on_accent: Hsla,
    pub link: Hsla,
    pub status_working: Hsla,
    pub status_needs: Hsla,
    pub status_done: Hsla,
    pub status_error: Hsla,
    /// Toasts at the bottom of the sidebar (canvas v3-bf B): inverted, the theme's text color
    /// as the surface, so they stand off the sidebar in any theme.
    pub toast_bg: Hsla,
    pub toast_text: Hsla,
    pub toast_muted: Hsla,
    /// The accent moved toward the terminal background until it reads on `toast_bg` (4.5:1).
    pub toast_accent: Hsla,
    /// Opacity for program icons (lowered while the window is inactive).
    pub icon_alpha: f32,
    /// The Prism design's colors: surfaces are glass, corners are rounder (`r`).
    pub prism: bool,
    /// The selected row's fill (Phosphor joins it to the terminal, so it's the terminal's color).
    pub sidebar_selected: Hsla,
    /// The right-hand panel and the Settings page.
    pub bg_panel: Hsla,
    /// Grouped cards in Settings.
    pub bg_card: Hsla,
    /// Prism: how much larger than designed (at 13 pt text) icons and gaps are (`z`).
    pub zoom: f32,
    /// Prism: the same for the heights of rows and headings, which follow density too (`h`).
    pub air: f32,
}

fn blend(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (x, y) = (Rgba::from(a), Rgba::from(b));
    let l = |p: f32, q: f32| p + (q - p) * t;
    Rgba { r: l(x.r, y.r), g: l(x.g, y.g), b: l(x.b, y.b), a: l(x.a, y.a) }.into()
}

impl UiColors {
    /// A corner radius, given as Phosphor's. Prism rounds more, in step, so nested corners
    /// (a menu and its rows) keep fitting each other.
    pub fn r(&self, phosphor: f32) -> gpui::Pixels {
        let r = if !self.prism || phosphor <= 2. {
            phosphor
        } else if phosphor <= 4. {
            phosphor + 1.
        } else if phosphor <= 7. {
            phosphor + 3.
        } else if phosphor <= 9. {
            phosphor + 5.
        } else {
            phosphor + 8.
        };
        gpui::px(r)
    }

    /// An icon's size or a gap, grown in Prism with the interface's text. Phosphor's stay put.
    pub fn z(&self, v: f32) -> f32 {
        if self.prism { (v * self.zoom * 2.).round() / 2. } else { v }
    }

    /// A row's or heading's height (or the room above one), grown in Prism with the text and
    /// the density, as the tab rows are.
    pub fn h(&self, v: f32) -> f32 {
        if self.prism { (v * self.air * 2.).round() / 2. } else { v }
    }

    /// The corner of a control `h` high: a capsule in Prism.
    pub fn cap(&self, phosphor: f32, h: f32) -> gpui::Pixels {
        gpui::px(if self.prism { h / 2. } else { phosphor })
    }

    /// The window's inactive look (canvas v3-u, option d), `k` of the way there (0 = active,
    /// 1 = inactive, in between while fading). Chrome text and accents soften toward the
    /// sidebar, borders and fills flatten. Amber and red stay as they are, so a tab that needs
    /// you stands out more, not less. The terminal is drawn from its own palette and is untouched.
    pub fn inactive(&self, k: f32) -> UiColors {
        if k <= 0. {
            return *self;
        }
        let k = k.min(1.);
        let surface = self.bg_sidebar;
        let text = |c: Hsla| blend(c, surface, 0.30 * k);
        let line = |c: Hsla| Hsla { a: c.a * (1. - 0.40 * k), ..c };
        let fill = |c: Hsla| blend(c, surface, 0.50 * k);
        let accent = |c: Hsla| blend(Hsla { s: c.s * (1. - 0.35 * k), ..c }, surface, 0.25 * k);
        UiColors {
            bg_raised: fill(self.bg_raised),
            bg_hover: fill(self.bg_hover),
            sidebar_hover: fill(self.sidebar_hover),
            bg_control: fill(self.bg_control),
            sidebar_edge: line(self.sidebar_edge),
            border: line(self.border),
            text_primary: text(self.text_primary),
            text_secondary: text(self.text_secondary),
            text_tertiary: text(self.text_tertiary),
            text_quiet: text(self.text_quiet),
            text_disabled: text(self.text_disabled),
            accent: accent(self.accent),
            link: accent(self.link),
            status_working: text(self.status_working),
            status_done: accent(self.status_done),
            icon_alpha: 1. - 0.25 * k,
            ..*self
        }
    }
}

fn rgb(v: u32) -> Rgb {
    Rgb { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8 }
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let x = ((a >> s) & 0xff) as f32;
        let y = ((b >> s) & 0xff) as f32;
        ((x + (y - x) * t).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

fn hsla(v: u32, alpha: f32) -> Hsla {
    let mut c: Hsla =
        Rgba { r: ((v >> 16) & 0xff) as f32 / 255., g: ((v >> 8) & 0xff) as f32 / 255., b: (v & 0xff) as f32 / 255., a: 1. }
            .into();
    c.a = alpha;
    c
}

impl Theme {
    fn same_colors(&self, o: &Theme) -> bool {
        (self.fg, self.bg, self.cursor, self.selection, self.ansi, self.accent)
            == (o.fg, o.bg, o.cursor, o.selection, o.ansi, o.accent)
    }

    pub fn is_dark(&self) -> bool {
        self.appearance == Appearance::Dark
    }

    fn link_hex(&self) -> u32 {
        // Bright blue reads better on dark backgrounds; normal blue on light.
        if self.is_dark() { self.ansi[12] } else { self.ansi[4] }
    }

    pub fn palette(&self) -> Palette {
        Palette {
            foreground: rgb(self.fg),
            background: rgb(self.bg),
            cursor: rgb(self.cursor),
            cursor_text: rgb(self.bg),
            selection_bg: rgb(self.selection),
            selection_fg: None,
            link: rgb(self.link_hex()),
            ansi: self.ansi.map(rgb),
        }
    }

    /// Near-black on white or white on black (contrast 18:1 or more): the chrome then keeps
    /// secondary text, borders and selection strong instead of fading them into the background.
    pub fn is_high_contrast(&self) -> bool {
        let (a, b) = (lum(self.fg), lum(self.bg));
        (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 18.
    }

    pub fn ui(&self) -> UiColors {
        let (bg, fg) = (self.bg, self.fg);
        let hc = self.is_high_contrast();
        // Text tiers and fills: (normal, high contrast).
        let t = |n: f32, h: f32| if hc { h } else { n };
        // Dark: the selected row is the terminal's own color joined to it, so the sidebar sits a
        // clear step lighter (8.5%) for that row to stand out at a glance.
        let sidebar = mix(bg, fg, if self.is_dark() { t(0.085, 0.1) } else { t(0.12, 0.1) });
        let shade = if self.is_dark() { 0x000000 } else { 0x6b7280 };
        let accent = self.accent.unwrap_or(if self.is_dark() { self.ansi[12] } else { self.ansi[4] });
        UiColors {
            bg_chrome: hsla(mix(bg, shade, if self.is_dark() { 0.18 } else { 0.07 }), 1.),
            // Design v3-o S3: shaded toward the theme's own text color (lighter than the
            // terminal in dark, darker in light), so warm themes stay warm.
            bg_sidebar: hsla(sidebar, 1.),
            sidebar_hover: hsla(mix(sidebar, fg, t(0.06, 0.12)), 1.),
            sidebar_edge: hsla(fg, t(0.08, 0.45)),
            bg_terminal: hsla(bg, 1.),
            // Cards, popovers and offers sit on the sidebar (itself 5% toward the text in dark
            // themes), so they need a clear step above it to read as a separate surface.
            bg_raised: hsla(mix(bg, fg, if self.is_dark() { t(0.14, 0.16) } else { 0.0 }), 1.),
            // Dark: these sit mostly on raised surfaces (palette, menus, pickers at 14%), so they
            // step up from there: hover a little, selection clearly, controls in between.
            bg_hover: hsla(mix(bg, fg, if self.is_dark() { t(0.19, 0.22) } else { t(0.06, 0.1) }), 1.),
            bg_selected: hsla(mix(bg, fg, if self.is_dark() { t(0.25, 0.3) } else { t(0.11, 0.2) }), 1.),
            bg_control: hsla(mix(bg, fg, if self.is_dark() { t(0.21, 0.26) } else { t(0.16, 0.22) }), 1.),
            border: hsla(fg, t(0.10, 0.45)),
            text_primary: hsla(fg, 1.),
            text_secondary: hsla(mix(bg, fg, t(0.72, 0.9)), 1.),
            text_tertiary: hsla(mix(bg, fg, t(0.52, 0.78)), 1.),
            text_quiet: hsla(mix(bg, fg, t(0.62, 0.84)), 1.),
            text_disabled: hsla(mix(bg, fg, t(0.36, 0.62)), 1.),
            accent: hsla(accent, 1.),
            on_accent: hsla(on(accent), 1.),
            link: hsla(self.link_hex(), 1.),
            status_working: hsla(mix(bg, fg, t(0.52, 0.78)), 1.),
            status_needs: hsla(self.ansi[3], 1.),
            status_done: hsla(self.ansi[2], 1.),
            status_error: hsla(self.ansi[1], 1.),
            toast_bg: hsla(fg, 1.),
            toast_text: hsla(bg, 1.),
            toast_muted: hsla(mix(fg, bg, 0.55), 1.),
            toast_accent: hsla(
                (0..=20).map(|i| mix(accent, bg, i as f32 * 0.05)).find(|&c| contrast(c, fg) >= 4.5).unwrap_or(bg),
                1.,
            ),
            icon_alpha: 1.,
            prism: false,
            sidebar_selected: hsla(bg, 1.),
            bg_panel: hsla(sidebar, 1.),
            bg_card: hsla(bg, 1.),
            zoom: 1.,
            air: 1.,
        }
    }

    /// The Prism design's colors: the sidebar and toolbar are glass lifted off the terminal, and
    /// interface text, the accent and the status colors move toward white (black on light
    /// themes) until they read on that glass. The terminal keeps the theme's own colors.
    pub fn prism_ui(&self) -> UiColors {
        let base = self.ui();
        let (bg, fg, dark, hc) = (self.bg, self.fg, self.is_dark(), self.is_high_contrast());
        let end = if dark { 0xffffff } else { 0x000000 };
        // The canvas's glass, as it looks over the terminal's color (it is 78% opaque there).
        let glass = if hc { bg } else { mix(bg, fg, if dark { 0.1 } else { 0.027 }) };
        let selected = mix(glass, fg, if hc { 0.2 } else if dark { 0.13 } else { 0.1 });
        // The hardest surface text sits on: a selected row.
        let lift = |c: u32, min: f32| {
            (0..=25).map(|i| mix(c, end, i as f32 * 0.04)).find(|&c| contrast(c, selected) >= min && contrast(c, bg) >= min).unwrap_or(end)
        };
        let accent = lift(self.accent.unwrap_or(if dark { self.ansi[12] } else { self.ansi[4] }), 4.5);
        // Some light themes use a near-black yellow, which no longer reads as a warning.
        let amber = if !dark && !hc && contrast(self.ansi[3], bg) > 7. { 0xb06200 } else { self.ansi[3] };
        let tier = |t: f32, high: f32| mix(bg, fg, if hc { high } else { t });
        let step = |d: f32, l: f32, h: f32| hsla(mix(bg, fg, if hc { h } else if dark { d } else { l }), 1.);
        UiColors {
            bg_sidebar: hsla(glass, 1.),
            sidebar_hover: hsla(mix(glass, fg, if hc { 0.12 } else { 0.06 }), 1.),
            sidebar_selected: hsla(selected, 1.),
            sidebar_edge: if hc { hsla(fg, 0.7) } else if dark { hsla(0xffffff, 0.16) } else { hsla(0xffffff, 0.9) },
            bg_raised: step(0.17, 0., 0.16),
            bg_hover: step(0.22, 0.06, 0.22),
            bg_selected: step(0.27, 0.11, 0.3),
            bg_control: step(0.24, 0.13, 0.26),
            bg_panel: step(0.045, 0.025, 0.),
            bg_card: step(0.09, 0., 0.1),
            text_primary: hsla(lift(fg, 7.), 1.),
            text_secondary: hsla(lift(tier(0.72, 0.9), 4.5), 1.),
            text_tertiary: hsla(lift(tier(0.6, 0.85), 4.5), 1.),
            text_quiet: hsla(lift(tier(0.64, 0.87), 4.5), 1.),
            text_disabled: hsla(lift(tier(0.45, 0.7), 3.), 1.),
            status_working: hsla(lift(tier(0.6, 0.85), 4.5), 1.),
            accent: hsla(accent, 1.),
            on_accent: hsla(on(accent), 1.),
            link: hsla(lift(self.link_hex(), 4.5), 1.),
            status_needs: hsla(lift(amber, 4.5), 1.),
            status_done: hsla(lift(self.ansi[2], 4.5), 1.),
            status_error: hsla(lift(self.ansi[1], 4.5), 1.),
            prism: true,
            ..base
        }
    }
}

/// Themes imported into the user's themes folder (leaked: there are few, and they live forever).
static USER: Mutex<Vec<&'static Theme>> = Mutex::new(Vec::new());

/// All themes: built-ins first, then user themes (a user theme with a built-in's name wins).
pub fn all() -> Vec<&'static Theme> {
    let user = USER.lock().unwrap().clone();
    let mut out: Vec<&'static Theme> =
        BUILTIN.iter().filter(|b| !user.iter().any(|u| u.name.eq_ignore_ascii_case(&b.name))).collect();
    out.extend(user);
    out
}

pub fn find(name: &str) -> Option<&'static Theme> {
    all().into_iter().find(|t| t.name.eq_ignore_ascii_case(name))
}

/// (Re)load every theme file in `dir`. Returns the number loaded; bad files are logged and skipped.
pub fn load_user_themes(dir: &Path) -> usize {
    let mut loaded: Vec<&'static Theme> = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut paths: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    paths.sort();
    for p in paths {
        match import::load(&p) {
            Ok(t) => {
                // Reuse the leaked copy if nothing changed, so reloads don't grow memory.
                let existing = USER.lock().unwrap().iter().copied().find(|e| e.name == t.name && e.same_colors(&t));
                loaded.push(existing.unwrap_or_else(|| Box::leak(Box::new(t))));
            }
            Err(e) => log::warn!("theme {}: {e}", p.display()),
        }
    }
    let n = loaded.len();
    *USER.lock().unwrap() = loaded;
    n
}

pub fn default_for(appearance: Appearance) -> &'static Theme {
    match appearance {
        Appearance::Dark => &BUILTIN[0],
        Appearance::Light => &BUILTIN[1],
    }
}

/// WCAG relative luminance of a 0xRRGGBB color.
/// Text color for a fill: near-black on light fills, white on dark ones (whichever contrasts
/// more).
pub fn on(fill: u32) -> u32 {
    let l = lum(fill);
    let (dark, light) = ((l + 0.05) / (lum(0x111317) + 0.05), 1.05 / (l + 0.05));
    if dark >= light { 0x111317 } else { 0xFFFFFF }
}

/// Text color for a fill given as Hsla.
pub fn on_hsla(fill: Hsla) -> Hsla {
    let c = fill.to_rgb();
    let v = ((c.r * 255.).round() as u32) << 16 | ((c.g * 255.).round() as u32) << 8 | (c.b * 255.).round() as u32;
    hsla(on(v), 1.)
}

/// WCAG contrast ratio between two 0xRRGGBB colors.
pub fn contrast(a: u32, b: u32) -> f32 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

pub fn lum(v: u32) -> f32 {
    let f = |c: u32| {
        let c = c as f32 / 255.;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f((v >> 16) & 0xff) + 0.7152 * f((v >> 8) & 0xff) + 0.0722 * f(v & 0xff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_contrast_themes_meet_aaa() {
        let ratio = |a: u32, b: u32| {
            let (x, y) = (lum(a), lum(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        };
        for name in ["High Contrast Dark", "High Contrast Light"] {
            let t = find(name).unwrap();
            assert!(t.is_high_contrast(), "{name}");
            // ANSI black is a background color on dark themes; everything else is text.
            let skip = if t.is_dark() { 1 } else { 0 };
            for (i, c) in t.ansi.iter().enumerate().skip(skip) {
                assert!(ratio(*c, t.bg) >= 7., "{name} ansi {i}: {:.1}", ratio(*c, t.bg));
            }
        }
        assert!(!find("Mercury Dark").unwrap().is_high_contrast());
        assert!(!find("Mercury Light").unwrap().is_high_contrast());
    }

    #[test]
    fn prism_text_reads_on_its_glass() {
        let hex = |c: Hsla| {
            let c = c.to_rgb();
            let ch = |v: f32| (v * 255.).round() as u32;
            ch(c.r) << 16 | ch(c.g) << 8 | ch(c.b)
        };
        for t in BUILTIN {
            let u = t.prism_ui();
            for surface in [u.bg_sidebar, u.sidebar_selected, u.bg_terminal] {
                for (what, c, min) in [
                    ("primary", u.text_primary, 6.),
                    ("secondary", u.text_secondary, 4.4),
                    ("tertiary", u.text_tertiary, 4.4),
                    ("accent", u.accent, 4.4),
                    ("needs", u.status_needs, 4.4),
                    ("done", u.status_done, 4.4),
                    ("error", u.status_error, 4.4),
                ] {
                    let r = contrast(hex(c), hex(surface));
                    assert!(r >= min, "{}: {what} {r:.2}", t.name);
                }
            }
            assert!(contrast(hex(u.on_accent), hex(u.accent)) >= 4.4, "{}: on accent", t.name);
            // The terminal's own surface never changes with the design.
            assert_eq!(hex(u.bg_terminal), t.bg);
        }
    }

    #[test]
    fn names_unique_and_slots_exist() {
        let mut names: Vec<_> = BUILTIN.iter().map(|t| t.name.to_lowercase()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), BUILTIN.len());
        assert!(default_for(Appearance::Dark).is_dark());
        assert!(!default_for(Appearance::Light).is_dark());
    }

    #[test]
    fn appearance_matches_background_and_text_is_readable() {
        for t in BUILTIN {
            assert_eq!(t.is_dark(), lum(t.bg) < 0.2, "{} appearance vs bg", t.name);
            assert!(contrast(t.fg, t.bg) >= 4.5, "{} fg/bg contrast {}", t.name, contrast(t.fg, t.bg));
            assert!(contrast(t.link_hex(), t.bg) >= 3.0, "{} link contrast", t.name);
        }
    }
}
