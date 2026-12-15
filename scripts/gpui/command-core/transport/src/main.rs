//! Compile the 3 x 3 Cycles captures into lighting textures. All arithmetic
//! is on linear RGB. Input order is increasing pitch, then increasing yaw.
use exr::prelude::{FlatImage, read_all_flat_layers_from_file};
use serde_json::Value;
use std::{
    env,
    fs::{self, File},
    io::BufWriter,
    path::Path,
};

const SOURCE: usize = 864;
const LENS: usize = 36;
const RESPONSE: usize = 216;
const N: usize = SOURCE * SOURCE;
const COUNT: usize = 19;

fn plane(input: &FlatImage, name: &str, channel: char) -> Vec<f32> {
    let layer = input
        .layer_data
        .iter()
        .find(|l| {
            l.attributes
                .layer_name
                .as_ref()
                .is_some_and(|s| s.to_string() == format!("ViewLayer.{name}"))
        })
        .expect("required light group");
    let edge = layer.size.width();
    assert_eq!(edge, layer.size.height());
    assert!(edge == SOURCE || edge == SOURCE * 2);
    let c = layer
        .channel_data
        .list
        .iter()
        .find(|c| c.name.to_string().ends_with(channel))
        .expect("RGB");
    let samples = c.sample_data.values_as_f32().collect::<Vec<_>>();
    assert!(samples.iter().all(|v| v.is_finite()));
    if edge == SOURCE {
        return samples;
    }
    // Integrate 2 x 2 independent camera samples in radiance space. The
    // runtime tile dimensions are independent of the offline sample count.
    let mut reduced = vec![0.; N];
    for y in 0..SOURCE {
        for x in 0..SOURCE {
            let i = 2 * y * edge + 2 * x;
            reduced[y * SOURCE + x] =
                (samples[i] + samples[i + 1] + samples[i + edge] + samples[i + edge + 1]) * 0.25;
        }
    }
    reduced
}

fn encode(file: &Path, pixels: &[u8], width: usize, height: usize, kind: png::ColorType) {
    let mut png = png::Encoder::new(
        BufWriter::new(File::create_new(file).unwrap()),
        width as u32,
        height as u32,
    );
    png.set_color(kind);
    png.set_depth(png::BitDepth::Eight);
    png.set_compression(png::Compression::High);
    let mut writer = png.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
}

fn compress(value: f32, scale: f32) -> u8 {
    ((value.max(0.) * scale).ln_1p() * (255. / (6. * std::f32::consts::LN_2))).round() as u8
}

fn pack(source: &Path, view: usize, ambient: &mut [u8], light: &mut [u8]) {
    let (col, row) = (view % 3, view / 3);
    let mut peak = [0f64; 3];
    let spec: Value =
        serde_json::from_slice(&fs::read(source.join("render.json")).unwrap()).unwrap();
    let args = &spec["settings"];
    assert!(args["basis"] == true && args["passes"] == true);
    assert!(args["size"] == SOURCE || args["size"] == SOURCE * 2);
    assert_eq!(args["yaw"].as_f64().unwrap(), (23 + col * 12) as f64);
    assert_eq!(args["pitch"].as_f64().unwrap(), (21 + row * 6) as f64);
    assert_eq!(args["distance"].as_f64(), Some(63.));
    assert_eq!(args["frame"].as_f64(), Some(34.));
    let input = read_all_flat_layers_from_file(source.join("cycles.exr")).unwrap();
    let mut separate = vec![vec![0f32; N]; COUNT];
    for (k, channel) in ['R', 'G', 'B'].into_iter().enumerate() {
        let raw = plane(&input, "Noisy Image", channel);
        let filtered = plane(&input, "Combined", channel);
        let mut sky = plane(&input, "Combined_Sky", channel);
        let mut sum = sky.clone();
        // Split denoised energy between the traced sources in proportion
        // to each source's contribution at the original sample.
        let ratio = raw
            .iter()
            .zip(&filtered)
            .map(|(&a, &b)| {
                if a > 0.0001 {
                    (b / a).clamp(0., 1.65)
                } else {
                    1.
                }
            })
            .collect::<Vec<_>>();
        for i in 0..N {
            sky[i] *= ratio[i];
        }
        for (index, mapped) in separate.iter_mut().enumerate() {
            let lamp = &spec["lamps"][index];
            assert_eq!(lamp["energy"].as_f64(), Some(1.));
            let rgb = lamp["rgb"].as_array().expect("linear lamp tint");
            let norm = rgb.iter().map(|x| x.as_f64().unwrap().powi(2)).sum::<f64>();
            let weight = (rgb[k].as_f64().unwrap() / norm) as f32;
            let plane = plane(&input, &format!("Combined_Emitter{index:02}"), channel);
            for i in 0..N {
                sum[i] += plane[i];
                mapped[i] += plane[i] * ratio[i] * weight;
            }
        }
        let mae = sum
            .iter()
            .zip(&raw)
            .map(|(a, b)| f64::from((a - b).abs()))
            .sum::<f64>()
            / N as f64;
        assert!(mae < 0.0001, "missing radiance at {view}:{channel}");
        peak[k] = mae;
        for y in 0..SOURCE {
            for x in 0..SOURCE {
                let pixel = (row * SOURCE + y) * SOURCE * 3 + col * SOURCE + x;
                ambient[3 * pixel + k] = compress(sky[y * SOURCE + x], 12.0);
            }
        }
    }
    // Five RGBA planes at one quarter of the input edge. Each component
    // is the irradiance of ONE lamp, including glass, bounce and volume.
    for (index, weighted) in separate.iter().enumerate() {
        // A small 1:1 patch per glass die prevents a subpixel lens
        // from smearing into a neighbour in the close inspection view.
        let center = &spec["lamps"][index]["image"];
        let start = |axis: usize| {
            ((center[axis].as_f64().unwrap() * SOURCE as f64).floor() as usize)
                .checked_sub(LENS / 2)
                .expect("lens in view")
        };
        let (x0, y0) = (start(0), start(1));
        assert!(x0 + LENS <= SOURCE && y0 + LENS <= SOURCE);
        for y in 0..LENS {
            for x in 0..LENS {
                let offset = (3 * RESPONSE + y) * RESPONSE * 15 + (view * 5 + index / 4) * LENS + x;
                light[offset * 4 + index % 4] = compress(weighted[(y0 + y) * SOURCE + x0 + x], 10.);
            }
        }
        for y in 0..RESPONSE {
            for x in 0..RESPONSE {
                let mut total = 0.;
                let i = y * 4 * SOURCE + x * 4;
                for line in 0..4 {
                    total += weighted[i + line * SOURCE..i + line * SOURCE + 4]
                        .iter()
                        .sum::<f32>();
                }
                let value = total / 16.;
                let offset =
                    (row * RESPONSE + y) * RESPONSE * 15 + (index / 4 * 3 + col) * RESPONSE + x;
                light[4 * offset + index % 4] = if value < 0.00074 {
                    0
                } else {
                    compress(value, 10.)
                };
            }
        }
    }
    println!(
        "view {view}  {} {}  raw RGB sum MAE {:.9} {:.9} {:.9}",
        args["yaw"], args["pitch"], peak[0], peak[1], peak[2]
    );
}

fn main() {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    assert_eq!(
        args.len(),
        10,
        "output and nine camera directories in row-major order"
    );
    let out = Path::new(&args[0]);
    fs::create_dir(out).expect("new output directory");
    let mut ambient = vec![0; SOURCE * SOURCE * 9 * 3];
    let mut light = vec![0; RESPONSE * 15 * (RESPONSE * 3 + LENS) * 4];
    for (index, src) in args[1..].iter().enumerate() {
        pack(Path::new(src), index, &mut ambient, &mut light);
    }
    encode(
        &out.join("clay.png"),
        &ambient,
        SOURCE * 3,
        SOURCE * 3,
        png::ColorType::Rgb,
    );
    encode(
        &out.join("phosphors.png"),
        &light,
        RESPONSE * 15,
        RESPONSE * 3 + LENS,
        png::ColorType::Rgba,
    );
    // Keep the caption glyph independent of the dashboard-sized maps.
    // Average in linear light; the fourth channel is energy, never alpha.
    let width = RESPONSE * 5;
    let mut badge = vec![0u8; width * RESPONSE * 4];
    for y in 0..RESPONSE {
        for x in 0..width {
            for c in 0..4 {
                let mut energy = 0.;
                for j in 0..3 {
                    for k in 0..3 {
                        let ix = ((3 * y + j) * RESPONSE * 15 + 3 * x + k) * 4 + c;
                        energy += (f32::from(light[ix]) * (6. / 255.)).exp2() - 1.;
                    }
                }
                badge[4 * (y * width + x) + c] = compress(energy / 90., 10.);
            }
        }
    }
    encode(
        &out.join("phosphors-icon.png"),
        &badge,
        width,
        RESPONSE,
        png::ColorType::Rgba,
    );
}
