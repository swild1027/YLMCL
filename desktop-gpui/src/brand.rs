//! The original Y in YLMCL, on its 18 × 18 pixel grid. Both stepped arms
//! join halfway down. The entire lower half is a straight, centred stem.
//! Chrome and the executable share this silhouette at every size.
pub const BADGE: f32 = 36.;
pub const RADIUS: f32 = 8.;
pub const MARK: f32 = 22.;
pub const GRID: f32 = 18.;

pub const SPANS: [(f32, f32, f32, f32); 8] = [
    (0., 0., 4., 5.),
    (14., 0., 18., 5.),
    (0., 5., 7., 6.),
    (11., 5., 18., 6.),
    (3., 6., 7., 8.),
    (11., 6., 15., 8.),
    (3., 8., 15., 9.),
    (7., 9., 11., 18.),
];

#[cfg(test)]
#[test]
fn original_y_keeps_both_shoulders_and_a_half_height_stem() {
    let rows = [
        "####..........####",
        "#######....#######",
        "...####....####...",
        "...############...",
        ".......####.......",
    ];
    for (y, row) in [0, 0, 0, 0, 0, 1, 2, 2, 3, 4, 4, 4, 4, 4, 4, 4, 4, 4]
        .into_iter()
        .enumerate()
    {
        for (x, pixel) in rows[row].bytes().enumerate() {
            let (u, v) = (x as f32, y as f32);
            let ink = SPANS
                .iter()
                .any(|&(l, t, r, b)| (l..r).contains(&u) && (t..b).contains(&v));
            assert_eq!(ink, pixel == b'#', "pixel ({x}, {y})");
        }
    }
}
