//! The palette in a headless window: its footer at any interface size.

use std::path::PathBuf;

// Not a glob: GPUI exports a `test` attribute that would shadow `#[test]`.
use gpui_kit::{Bounds, Entity, Pixels, TestAppContext, VisualTestContext, px, size};

use super::{Category, PaletteInput, PaletteView};
use crate::features::workspaces::TabLayout;

/// A temporary folder, removed when dropped.
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn open(cx: &mut TestAppContext, root: PathBuf) -> (Entity<PaletteView>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_reduce_motion(true);
    });
    let input = PaletteInput {
        commands: Vec::new(),
        workspaces: Vec::new(),
        recent: Vec::new(),
        root,
        category: Category::Commands,
        tab_layout: TabLayout::Horizontal,
        browser_card: None,
        shortcuts: Vec::new(),
    };
    cx.add_window_view(|window, cx| PaletteView::new(input, window, cx))
}

fn bounds(selector: &'static str, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not drawn"))
}

fn inside(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> bool {
    inner.left() >= outer.left()
        && inner.right() <= outer.right()
        && inner.top() >= outer.top()
        && inner.bottom() <= outer.bottom()
}

#[gpui_kit::test]
fn the_footer_keeps_close_in_the_window_at_any_zoom(cx: &mut TestAppContext) {
    let root = std::env::temp_dir().join(format!("gs-palette-footer-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let root = Temp(root);
    let (view, cx) = open(cx, root.0.clone());

    // `rem` px per rem (16 is 100 %, 24 is 150 %) in a window `width` px wide.
    for (rem, width) in [
        (24., 1920.),
        (24., 800.),
        (16., 560.),
        (16., 1920.),
        (12.8, 1920.),
    ] {
        cx.simulate_resize(size(px(width), px(900.)));
        cx.update(|window, _| window.set_rem_size(px(rem)));
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        let at = format!("{rem} px rem, {width} px window");
        let close = bounds("palette-esc", cx);
        assert!(
            close.left() >= px(0.) && close.right() <= px(width),
            "esc close clipped at {at}"
        );
        // Every other hint shows whole or not at all (dropped off the row).
        let hints = bounds("palette-hints", cx);
        assert!(
            close.left() >= hints.right(),
            "esc close over the hints at {at}"
        );
        let run = bounds("palette-run", cx);
        assert!(
            inside(run, hints) || run.top() >= hints.bottom(),
            "palette-run cut at {at}"
        );
    }
}
