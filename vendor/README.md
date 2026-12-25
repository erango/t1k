# Vendored crates

`gpui/` is GPUI 0.2.2 from crates.io (Apache-2.0, see `gpui/LICENSE-APACHE`) with its
examples removed and eight changes, each marked "T1K patch":

- `gpui/src/platform/mac/metal_renderer.rs`: the Metal layer's `nextDrawable` may time out.
  Without that, a stalled WindowServer or GPU freezes the main thread for good.
  Upstream fix: https://github.com/zed-industries/zed/pull/67486
- `gpui/src/window.rs`: `Window::topmost_hitbox_at` and `tooltip_covers`, so a spinner can tell during paint
  whether a menu, dialog or tooltip covers it (spinners turn as Core Animation layers above the
  Metal layer, see `crates/t1k-app/src/spin.rs`).
- `gpui/src/platform/mac/window.rs` (and `platform.rs`, `window.rs`): `Window::revive_frames`
  restarts the display link when a visible window has stopped getting frames.
- `gpui/src/scene.rs` and `window.rs`: `Window::picture`, `paint_picture` and `with_warp`, to paint
  again what an element painted, stretched and faded (a closing tab's row, see
  `crates/t1k-app/src/power.rs`).
- `gpui/src/platform/mac/window.rs` (and `platform.rs`, `window.rs`): `Window::set_traffic_light_position`
  moves the window's buttons while it's open (the Prism design insets them), growing the title
  bar's container so low ones aren't cut off.
- `gpui/src/platform/mac/metal_renderer.rs` (and `window.rs`, `platform.rs`): `Window::save_picture`
  draws the window into a PNG (`T1K_DEBUG_SHOT`), which works while the screen is locked.
- `gpui/src/scene.rs`: a shadow is put in drawing order by all it covers, blur included. By its box
  alone, a surface drawn earlier right beside it (the terminal beside Prism's sidebar) hid it.
- `gpui/src/elements/text.rs`: truncated text in a flex row gets its ellipsis. It was laid out once at
  full width, and that layout was reused when the row turned out narrower.
