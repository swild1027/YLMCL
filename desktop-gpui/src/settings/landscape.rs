//! Pixel-art horizons stretch with the control; landmarks and lights retain
//! their original logical size. A scaled bitmap would distort the tree.
use crate::preferences::Biome;
use gpui_kit::*;
#[derive(Clone, Copy)]
enum Frame {
    Band(f32),
    Mark {
        w: f32,
        h: f32,
        x: f32,
        y: f32,
        right: bool,
        bottom: bool,
    },
}
struct Layer {
    frame: Frame,
    points: &'static [(f32, f32)],
    color: u32,
    alpha: f32,
}
struct Scene {
    sky: u32,
    layers: [Layer; 4],
}
include!(concat!(env!("OUT_DIR"), "/biome_scenes.rs"));
pub(super) fn preview(biome: Biome) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |b, _, win, _| {
            let scene = &SCENES[biome as usize];
            win.paint_quad(fill(b, rgb(scene.sky)).corner_radii(px(3.)));
            for l in &scene.layers {
                let (x, y, w, h) = match l.frame {
                    Frame::Band(top) => (px(0.), px(top), b.size.width, b.size.height - px(top)),
                    Frame::Mark {
                        w,
                        h,
                        x,
                        y,
                        right,
                        bottom,
                    } => (
                        if right {
                            b.size.width * (1. - x) - px(w)
                        } else {
                            b.size.width * x
                        },
                        if bottom {
                            b.size.height - px(y + h)
                        } else {
                            px(y)
                        },
                        px(w),
                        px(h),
                    ),
                };
                let mut path = PathBuilder::fill();
                for (i, &(xx, yy)) in l.points.iter().enumerate() {
                    let pos = b.origin + point(x + w * xx, y + h * yy);
                    if i == 0 {
                        path.move_to(pos)
                    } else {
                        path.line_to(pos)
                    }
                }
                path.close();
                win.paint_path(
                    path.build().expect("fixed biome artwork"),
                    rgb(l.color).opacity(l.alpha),
                );
            }
        },
    )
    .size_full()
}
