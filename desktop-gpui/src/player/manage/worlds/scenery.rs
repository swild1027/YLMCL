//! A small skyline for the empty save shelf. It has no event surface,
//! image cache entry, background work or animation clock.
use gpui_kit::{component::ActiveTheme, *};

pub(super) fn ridge(cx: &App) -> impl IntoElement {
    let t = cx.theme();
    let base = t.secondary;
    let primary = t.primary;
    let light = t.background.l > 0.5;
    let far = base.blend(primary.opacity(if light { 0.10 } else { 0.07 }));
    let mid = base.blend(primary.opacity(if light { 0.19 } else { 0.14 }));
    let near = base.blend(primary.opacity(if light { 0.31 } else { 0.24 }));
    let sun = base.blend(
        rgb(if light { 0xe49336 } else { 0xffd58c })
            .opacity(if light { 0.62 } else { 0.56 })
            .into(),
    );
    canvas(
        |_, _, _| (),
        move |b, _, win, _| {
            let unit = (f32::from(b.size.width) / 66.).min(f32::from(b.size.height) / 33.);
            let corner = |x: i16, y: i16| {
                point(
                    b.right() - px((66 - x) as f32 * unit),
                    b.bottom() - px(y as f32 * unit),
                )
            };
            let mut block = |x: i16, y: i16, w: i16, h: i16, ink: Hsla| {
                // A canvas clips at a rectangle. Match the panel's inside
                // radius explicitly where the three slopes end at the corner.
                let radii = Corners {
                    bottom_right: if x + w == 66 && y == 0 {
                        px(15.)
                    } else {
                        px(0.)
                    },
                    ..Default::default()
                };
                win.paint_quad(
                    fill(
                        Bounds::from_corners(corner(x, y + h), corner(x + w, y)),
                        ink,
                    )
                    .corner_radii(radii),
                );
            };
            // A square sun seen through the thin cloud bank.
            block(34, 17, 11, 11, far);
            block(36, 19, 7, 7, sun);
            for (x, y, w) in [
                (20, 20, 8),
                (26, 21, 7),
                (30, 20, 8),
                (44, 24, 5),
                (48, 25, 8),
                (53, 24, 8),
            ] {
                block(x, y, w, 1, mid);
            }
            // Stepped slopes leave negative space on the text side.
            for (x, w, h) in [
                (2, 8, 2),
                (10, 4, 5),
                (14, 5, 7),
                (19, 4, 10),
                (23, 4, 12),
                (27, 6, 15),
                (33, 4, 12),
                (37, 3, 10),
                (40, 9, 7),
                (49, 5, 11),
                (54, 4, 14),
                (58, 8, 17),
            ] {
                block(x, 0, w, h, far);
            }
            for (x, w, h) in [
                (8, 9, 1),
                (17, 2, 3),
                (19, 6, 5),
                (25, 6, 7),
                (31, 5, 6),
                (36, 4, 4),
                (40, 5, 3),
                (45, 4, 5),
                (49, 7, 7),
                (56, 4, 9),
                (60, 6, 11),
            ] {
                block(x, 0, w, h, mid);
            }
            for (x, y, k, tint) in [
                (21, 5, 1, mid),
                (29, 7, 1, mid),
                (50, 7, 1, mid),
                (62, 11, 1, mid),
                (54, 5, 2, near),
                (61, 6, 1, near),
                (47, 4, 1, near),
            ] {
                block(x, y, k, 8 * k, tint);
                for (width, bottom) in [(7, 2), (5, 4), (3, 6)] {
                    block(x - width / 2 * k, y + bottom * k, width * k, 2 * k, tint);
                }
                block(x, y + 8 * k, k, 2 * k, tint);
            }
            for (x, w, h) in [(32, 8, 1), (40, 4, 2), (44, 6, 4), (50, 7, 5), (57, 9, 6)] {
                block(x, 0, w, h, near);
            }
            for (x, y, w) in [(19, 2, 6), (29, 3, 4), (32, 1, 7), (38, 2, 3)] {
                block(x, y, w, 1, far);
            }
        },
    )
    .absolute()
    .right(px(1.))
    .bottom(px(1.))
    .h_full()
    .w(relative(0.32))
}
