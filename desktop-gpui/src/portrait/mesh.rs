//! Vanilla 26.3 player boxes and orthographic inventory camera. Units and pivots
//! intentionally match the world model, not the sidebar's DPI or window size.
use bytemuck::{Pod, Zeroable};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub body: f32,
    pub head: f32,
    pub nod: f32,
    pub pitch: f32,
}
impl Pose {
    pub const REST: Self = Self {
        body: 0.,
        head: 0.,
        nod: 0.,
        pitch: 0.,
    };
    pub fn follow(width: f32, height: f32, x: f32, y: f32) -> Self {
        // InventoryScreen in Java 26.3 uses a 70-unit viewport, a 40-unit
        // distance and Math.atan(double), then casts each angle to float.
        let gui_scale = height / 70.;
        let angle = |offset: f32| (f64::from(offset / gui_scale / 40.).atan() as f32) * 20.;
        let yaw = angle(x - width * 0.5);
        let pitch = angle(height * 0.5 - y);
        Self {
            body: yaw,
            head: yaw,
            nod: -pitch,
            pitch,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub clip: [f32; 4],
    pub uv: [f32; 2],
    pub tint: [f32; 4],
}
type V = [f32; 3];
fn rotate([x, y, z]: V, yaw: f32, pitch: f32, roll: f32) -> V {
    let (a, b) = yaw.to_radians().sin_cos();
    let (c, d) = pitch.to_radians().sin_cos();
    let (e, f) = roll.sin_cos();
    let (x, y) = (x * f - y * e, x * e + y * f);
    let (y, z) = (y * d - z * c, y * c + z * d);
    [x * b + z * a, y, -x * a + z * b]
}

pub fn atlas(u: u32, v: u32, w: u32, h: u32, d: u32) -> [[u32; 4]; 6] {
    [
        [u + d, v + d, w, h],
        [u + 2 * d + w, v + d, w, h],
        [u, v + d, d, h],
        [u + d + w, v + d, d, h],
        [u + d, v, w, d],
        [u + d + w, v, w, d],
    ]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Camera {
    Inventory(Pose),
    Wardrobe { yaw: f32, pitch: f32 },
}
impl Camera {
    fn view(self, q: V) -> V {
        match self {
            Self::Inventory(p) => rotate(q, 0., -p.pitch, 0.),
            Self::Wardrobe { yaw, pitch } => {
                let v = rotate([q[0], q[1] - 1.13, q[2]], yaw, 0., 0.);
                let [x, y, z] = rotate(v, 0., -pitch, 0.);
                [x, y, z - 2.4]
            }
        }
    }
    fn clip(self, [x, y, z]: V, aspect: f32) -> [f32; 4] {
        match self {
            Self::Inventory(_) => [
                x * 60. / 70. / aspect,
                (y - 0.9625) * 60. / 70.,
                0.5 - z / 32.,
                1.,
            ],
            Self::Wardrobe { .. } => {
                let f = 1. / 35f32.to_radians().tan();
                [
                    x * f / aspect,
                    y * f,
                    (-z - 0.05) * 128. / (128. - 0.05),
                    -z,
                ]
            }
        }
    }
    /// A billboard, not a screen label. Its projected size and depth change
    /// with the camera just like the original standing player name tag.
    pub fn append_label(self, width: f32, aspect: f32, out: &mut Vec<Vertex>) {
        let anchor = self.view([0., 2.3, 0.]);
        for (x, y, w, h, depth, tint, solid) in [
            (
                -width / 2. - 1.,
                -1.,
                width + 2.,
                10.,
                0.,
                [0., 0., 0., 63. / 255.],
                true,
            ),
            (
                -width / 2.,
                0.,
                width,
                8.,
                0.03,
                [1., 1., 1., 128. / 255.],
                false,
            ),
            (-width / 2., 0., width, 8., 0.03, [1.; 4], false),
        ] {
            for j in [0, 2, 1, 0, 3, 2] {
                let [u, v] = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]][j];
                out.push(Vertex {
                    clip: self.clip(
                        [
                            anchor[0] + (x + u * w) * 0.025,
                            anchor[1] - (y + v * h) * 0.025,
                            anchor[2] + depth * 0.025,
                        ],
                        aspect,
                    ),
                    uv: if solid { [-1., -1.] } else { [u, v] },
                    tint,
                });
            }
        }
    }
}

pub fn vertices(slim: bool, layers: bool, camera: Camera, aspect: f32) -> Vec<Vertex> {
    let mut out = Vec::new();
    write_vertices(slim, layers, camera, aspect, &mut out);
    out
}

pub fn write_vertices(
    slim: bool,
    layers: bool,
    camera: Camera,
    aspect: f32,
    out: &mut Vec<Vertex>,
) {
    let pose = if let Camera::Inventory(p) = camera {
        p
    } else {
        Pose::REST
    };
    let arm = if slim { 3 } else { 4 };
    let parts = [
        ([-4, -8, -4], [8, 8, 8], [0, 0, 0], [0, 0], [32, 0], 0.),
        ([-4, 0, -2], [8, 12, 4], [0, 0, 0], [16, 16], [16, 32], 0.),
        (
            [if slim { -2 } else { -3 }, -2, -2],
            [arm, 12, 4],
            [-5, 2, 0],
            [40, 16],
            [40, 32],
            0.1,
        ),
        (
            [-1, -2, -2],
            [arm, 12, 4],
            [5, 2, 0],
            [32, 48],
            [48, 48],
            -0.1,
        ),
        ([-2, 0, -2], [4, 12, 4], [0, 12, 0], [0, 16], [0, 32], 0.),
        ([-2, 0, -2], [4, 12, 4], [0, 12, 0], [16, 48], [0, 48], 0.),
    ];
    let extra = if matches!(camera, Camera::Wardrobe { .. }) {
        18
    } else {
        0
    };
    out.clear();
    out.reserve_exact((if layers { 432 } else { 216 }) + extra);
    for outer in 0..=usize::from(layers) {
        for (i, &(pos, dim, pivot, base, overlay, roll)) in parts.iter().enumerate() {
            let pad = if outer == 0 {
                0.
            } else if i == 0 {
                0.5
            } else {
                0.25
            };
            let [x, y, z] = pos.map(|v| v as f32 - pad);
            let [w, h, d] = dim;
            let [xx, yy, zz] = std::array::from_fn(|n| pos[n] as f32 + dim[n] as f32 + pad);
            let [u, v] = if outer == 0 { base } else { overlay };
            let uvs = atlas(u, v, w, h, d);
            let faces = [
                (
                    [[x, y, z], [xx, y, z], [xx, yy, z], [x, yy, z]],
                    [0., 0., -1.],
                ),
                (
                    [[xx, y, zz], [x, y, zz], [x, yy, zz], [xx, yy, zz]],
                    [0., 0., 1.],
                ),
                (
                    [[x, y, zz], [x, y, z], [x, yy, z], [x, yy, zz]],
                    [-1., 0., 0.],
                ),
                (
                    [[xx, y, z], [xx, y, zz], [xx, yy, zz], [xx, yy, z]],
                    [1., 0., 0.],
                ),
                (
                    [[x, y, zz], [xx, y, zz], [xx, y, z], [x, y, z]],
                    [0., -1., 0.],
                ),
                (
                    [[x, yy, z], [xx, yy, z], [xx, yy, zz], [x, yy, zz]],
                    [0., 1., 0.],
                ),
            ];
            let transform = |p| {
                if i == 0 {
                    rotate(p, -pose.head, pose.nod, 0.)
                } else {
                    rotate(p, 0., 0., roll)
                }
            };
            for ((corners, normal), [u, v, uw, vh]) in faces.into_iter().zip(uvs) {
                let [nx, ny, nz] = transform(normal);
                let n = rotate(
                    rotate([nx, -ny, -nz], pose.body, 0., 0.),
                    0.,
                    -pose.pitch,
                    0.,
                );
                let dot = |l: V| {
                    (n[0] * l[0] + n[1] * l[1] + n[2] * l[2])
                        / (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt()
                };
                let (l, r) = if matches!(camera, Camera::Inventory(_)) {
                    // Model normals above have already crossed into view
                    // space. Put the key light in front of the player (+Z).
                    ([0.45, 0.85, 1.3], [-0.6, 1., 0.18])
                } else {
                    ([0.2, 1., -0.7], [-0.2, 1., 0.7])
                };
                let light = ((dot(l).max(0.) + dot(r).max(0.)) * 0.6 + 0.4).min(1.);
                let tex = [[u, v], [u + uw, v], [u + uw, v + vh], [u, v + vh]];
                // Each pair of triangles has four distinct transformed corners.
                let face: [Vertex; 4] = std::array::from_fn(|j| {
                    let [x, y, z] = transform(corners[j]);
                    let offset = match i {
                        4 => -1.9,
                        5 => 1.9,
                        _ => pivot[0] as f32,
                    };
                    let q = rotate(
                        [
                            (x + offset) * 0.9375 / 16.,
                            (1.501 - (y + pivot[1] as f32) / 16.) * 0.9375,
                            -(z + pivot[2] as f32) * 0.9375 / 16.,
                        ],
                        pose.body,
                        0.,
                        0.,
                    );
                    let clip = camera.clip(camera.view(q), aspect);
                    // WebGPU's depth interval is [0,1], WebGL's was [-1,1].
                    Vertex {
                        clip,
                        uv: tex[j].map(|v| v as f32 / 64.),
                        tint: [light, light, light, 1.],
                    }
                });
                out.extend([0, 2, 1, 0, 3, 2].map(|j| face[j]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wardrobe_label_fits_the_same_buffer_for_both_models_and_layers() {
        for (slim, layers) in [(true, true), (true, false), (false, true), (false, false)] {
            let camera = Camera::Wardrobe {
                yaw: 180.,
                pitch: -12.,
            };
            let mut mesh = vertices(slim, layers, camera, 1.5);
            let start = mesh.as_ptr();
            camera.append_label(90., 1.5, &mut mesh);
            assert_eq!(start, mesh.as_ptr());
            assert_eq!(mesh.len(), if layers { 450 } else { 234 });
        }
    }

    #[test]
    fn inventory_follows_pose_and_scale_on_both_sides_of_the_new_scene() {
        for h in [132., 156., 198.] {
            let w = h * 0.71;
            let at = |x, y| Pose::follow(w, h, w * x, h * y);
            assert_eq!(at(0.5, 0.5), Pose::REST);
            let above_left = at(-2., -1.);
            let below_right = at(3., 2.);
            assert!(above_left.body < 0. && above_left.pitch > 0.);
            assert!(below_right.body > 0. && below_right.pitch < 0.);
            assert!((above_left.head + below_right.head).abs() < 0.0001);
            assert_eq!(above_left.body, above_left.head);
            assert_eq!(above_left.nod, -above_left.pitch);
            assert_eq!(above_left, Pose::follow(2. * w, 2. * h, -4. * w, -2. * h));
            for slim in [false, true] {
                let lit = vertices(slim, true, Camera::Inventory(Pose::REST), 0.71);
                assert!(
                    lit[0].tint[0] > 0.82,
                    "key light should reach the front face"
                );
            }
        }
    }

    #[test]
    fn opposed_pointer_positions_rotate_about_the_same_pivot() {
        let left = Pose::follow(168., 151., -300., 75.5);
        let right = Pose::follow(168., 151., 468., 75.5);
        assert_eq!(left.body, -right.body);
        assert!(left.body < -20.);
        assert_eq!(left.pitch, 0.);
        assert_eq!(vertices(true, true, Camera::Inventory(left), 1.).len(), 432);
        assert_eq!(
            vertices(false, false, Camera::Inventory(Pose::REST), 1.).len(),
            216
        );
    }
}

#[cfg(test)]
mod inventory_26_3 {
    use super::Pose;
    #[test]
    fn follows_the_gui_coordinate_curve_without_a_dead_zone_or_interpolation() {
        for k in [1., 1.25, 1.5, 2., 3.] {
            let point =
                |dx: f32, dy: f32| Pose::follow(50. * k, 70. * k, (25. + dx) * k, (35. + dy) * k);
            assert_eq!(point(0., 0.), Pose::REST);
            let a = point(40., -40.);
            assert!((a.body - 15.707964).abs() < 0.00001);
            assert_eq!(a.body, a.head);
            assert_eq!(a.pitch, -a.nod);
            assert_eq!(a.body, a.pitch);
            assert!(point(0.125, 0.).body > 0.);
            assert!(point(0.25, 0.).body > point(0.125, 0.).body);
            assert_eq!(point(-40., 40.).body, -a.body);
        }
    }
}
