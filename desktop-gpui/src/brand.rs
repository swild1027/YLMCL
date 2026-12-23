//! Horizontal spans of the 30 × 32 YLMCL mark shared by the native chrome
//! and the Windows shell icon. Coordinates are in the original design grid.
pub const SPANS: [(f32, f32, f32, f32); 8] = [
    (2., 4., 9., 12.),
    (22., 4., 29., 12.),
    (2., 12., 14., 16.),
    (17., 12., 29., 16.),
    (5., 16., 14., 18.),
    (17., 16., 23., 18.),
    (5., 18., 23., 22.),
    (10., 22., 18., 31.),
];
