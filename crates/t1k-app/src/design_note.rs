//! "New design: Prism" (the Prism canvas, boards 9-11): a card in Phosphor's sidebar with a
//! picture, a larger view to compare the two designs, and, once tried, Switch back / Keep.
//! Offered once, to people who used T1K before Prism; setup asks everyone else.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, LazyLock};

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, Image, ImageFormat, MouseButton, Window};

use crate::overlay::Overlay;
use crate::workspace::Workspace;

const TRYING: u8 = 1;
const DONE: u8 = 2;

/// One answer for the app, whichever window it was given in (each window's session saves it).
static STATE: AtomicU8 = AtomicU8::new(0);

pub fn saved() -> u8 {
    STATE.load(Ordering::Relaxed)
}

/// At launch. New users choose in setup, and someone already on Prism has found it.
pub fn load(saved: u8, first_launch: bool, prism: bool) {
    let s = if saved == 0 && (first_launch || prism) { DONE } else { saved };
    STATE.fetch_max(s, Ordering::Relaxed);
    match std::env::var("T1K_DEBUG_PRISM_NOTE").as_deref() {
        Ok("offer") => STATE.store(0, Ordering::Relaxed),
        Ok("trying") => STATE.store(TRYING, Ordering::Relaxed),
        _ => {}
    }
}

/// The design was picked by hand, so there's nothing left to offer.
pub fn chosen() {
    STATE.store(DONE, Ordering::Relaxed);
}

/// Which card is due in this design.
fn due(state: u8, prism: bool) -> Option<Card> {
    match (state, prism) {
        (0, false) => Some(Card::Offer),
        (TRYING, true) => Some(Card::Trying),
        _ => None,
    }
}

#[derive(Debug, PartialEq)]
enum Card {
    Offer,
    Trying,
}

/// The main window in demo mode, in the design and the theme's kind (dark or light).
fn picture(prism: bool, dark: bool) -> Arc<Image> {
    static PICTURES: LazyLock<[Arc<Image>; 4]> = LazyLock::new(|| {
        let img = |b: &'static [u8]| Arc::new(Image::from_bytes(ImageFormat::Jpeg, b.to_vec()));
        [
            img(include_bytes!("../../../resources/designs/phosphor-light.jpg")),
            img(include_bytes!("../../../resources/designs/phosphor-dark.jpg")),
            img(include_bytes!("../../../resources/designs/prism-light.jpg")),
            img(include_bytes!("../../../resources/designs/prism-dark.jpg")),
        ]
    });
    PICTURES[usize::from(prism) * 2 + usize::from(dark)].clone()
}

impl Workspace {
    /// Try Prism: at once, with the way back in view until one is chosen.
    pub fn try_prism(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_design("prism", window, cx);
        self.answer_design(TRYING, cx);
        self.close_overlay(window, cx);
    }

    fn answer_design(&mut self, state: u8, cx: &mut Context<Self>) {
        STATE.store(state, Ordering::Relaxed);
        self.save();
        // Other windows show the card too.
        cx.refresh_windows();
    }

    pub fn compare_designs_key(&mut self, prism: bool, key: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<Overlay> {
        match key {
            "escape" => None,
            "left" => Some(Overlay::CompareDesigns { prism: false }),
            "right" => Some(Overlay::CompareDesigns { prism: true }),
            "enter" => {
                self.try_prism(window, cx);
                None
            }
            _ => Some(Overlay::CompareDesigns { prism }),
        }
    }
}

fn button(ws: &Workspace, id: &'static str, label: &'static str, primary: bool, h: f32) -> gpui::Stateful<gpui::Div> {
    let ui = ws.ui;
    div()
        .id(id)
        .h(px(h))
        .px(px(12.))
        .rounded(ui.cap(6., h))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.5))
        .cursor_pointer()
        .map(|d| if primary { d.bg(ui.accent).text_color(ui.on_accent).font_weight(FontWeight::MEDIUM) } else { d.bg(ui.bg_control).text_color(ui.text_primary) })
        .hover(|d| d.opacity(0.88))
        .child(label)
}

/// The sidebar's card, when one is due.
pub fn card(ws: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let ui = ws.ui;
    let forced = std::env::var_os("T1K_DEBUG_PRISM_NOTE").is_some();
    if (crate::demo::on() && !forced) || ws.import_offer || !matches!(ws.overlay, Overlay::None) {
        return None;
    }
    let which = due(saved(), ws.prism())?;
    let frame = div()
        .absolute()
        .left(px(10.))
        .right(px(10.))
        .bottom(px(10.))
        .p(px(10.))
        .rounded(ui.r(10.))
        .bg(ui.bg_raised)
        .border_1()
        .border_color(ui.border)
        .shadow_lg()
        .occlude()
        .flex()
        .flex_col()
        .gap(px(10.));
    let words = |title: &'static str, body: &'static str| {
        div()
            .px(px(2.))
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).child(title))
            .child(div().text_size(px(12.)).line_height(px(17.)).text_color(ui.text_secondary).child(body))
    };
    Some(match which {
        Card::Offer => {
            let w = ws.config.sidebar.width.clamp(crate::rail::MIN_W, crate::rail::MAX_W) - 42.;
            frame
                .child(
                    div()
                        .id("prism-larger")
                        .cursor_pointer()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(ui.border)
                        .overflow_hidden()
                        .hover(|d| d.opacity(0.9))
                        .tooltip(crate::tooltip::text(ui, "See it larger"))
                        .on_click(cx.listener(|this, _, window, cx| this.open_overlay(Overlay::CompareDesigns { prism: true }, window, cx)))
                        .child(gpui::img(picture(true, ws.theme.is_dark())).w(px(w)).h(px((w * 0.625).round())).rounded(px(5.))),
                )
                .child(words("New design: Prism", "A floating glass sidebar and toolbar. Same tabs, same shortcuts."))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(button(ws, "prism-later", "Not now", false, 28.).flex_1().on_click(cx.listener(|this, _, _, cx| this.answer_design(DONE, cx))))
                        .child(button(ws, "prism-try", "Try Prism", true, 28.).flex_1().on_click(cx.listener(|this, _, window, cx| this.try_prism(window, cx)))),
                )
                .into_any_element()
        }
        Card::Trying => frame
            .child(words("You're trying Prism", "Change it any time in Settings › Appearance."))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    // `set_design` also answers the card.
                    .child(button(ws, "prism-back", "Switch back", false, 28.).flex_1().on_click(cx.listener(|this, _, window, cx| {
                        this.set_design("phosphor", window, cx);
                        this.answer_design(DONE, cx);
                    })))
                    .child(button(ws, "prism-keep", "Keep Prism", true, 28.).flex_1().on_click(cx.listener(|this, _, _, cx| this.answer_design(DONE, cx)))),
            )
            .into_any_element(),
    })
}

/// The larger view: both designs, one at a time. Nothing changes until Try Prism.
pub fn compare(ws: &Workspace, prism: bool, window: &Window, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = ws.ui;
    let size = window.viewport_size();
    // As large as fits, at the pictures' 16:10.
    let w = (f32::from(size.width) - 128.).min((f32::from(size.height) - 220.) * 1.6).clamp(320., 960.).round();
    let tab = |id: &'static str, label: &'static str, p: bool| {
        button(ws, id, label, p == prism, 28.).on_click(cx.listener(move |this, _, _, cx| {
            this.overlay = Overlay::CompareDesigns { prism: p };
            cx.notify();
        }))
    };
    div()
        // A click inside isn't a click on the scrim, which closes this.
        .id("compare-designs")
        .on_click(|_, _, cx| cx.stop_propagation())
        .p(px(22.))
        .rounded(ui.r(14.))
        .bg(ui.bg_raised)
        .border_1()
        .border_color(ui.border)
        .shadow_lg()
        .flex()
        .flex_col()
        .gap(px(18.))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .w(px(w))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(ui.text_primary).child("Two designs, one T1K"))
                        .child(div().text_size(px(12.5)).text_color(ui.text_secondary).child("Your tabs, theme and shortcuts stay the same in both.")),
                )
                .child(div().flex_none().flex().gap(px(4.)).child(tab("cmp-phosphor", "Phosphor, now", false)).child(tab("cmp-prism", "Prism", true))),
        )
        .child(gpui::img(picture(prism, ws.theme.is_dark())).w(px(w)).h(px((w * 0.625).round())).rounded(px(9.)))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.))
                .child(button(ws, "cmp-later", "Not now", false, 30.).on_click(cx.listener(|this, _, window, cx| {
                    this.answer_design(DONE, cx);
                    this.close_overlay(window, cx);
                })))
                .child(button(ws, "cmp-try", "Try Prism", true, 30.).on_click(cx.listener(|this, _, window, cx| this.try_prism(window, cx)))),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_card_shows_only_in_its_design() {
        assert_eq!(due(0, false), Some(Card::Offer));
        assert_eq!(due(0, true), None);
        assert_eq!(due(TRYING, true), Some(Card::Trying));
        // Went back through config.toml instead of the card.
        assert_eq!(due(TRYING, false), None);
        assert_eq!(due(DONE, false), None);
        assert_eq!(due(DONE, true), None);
    }
}
