//! Opt-in reproduction of the GPU draw. There is no readback in the app.
//! The output is deliberately a deterministic camera path, not desktop video.
use super::{
    super::{Pose, motion::Motion},
    Frame, Maps, Session, State,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::PathBuf,
    sync::Arc,
    time::Instant,
};
use tokio::sync::oneshot;
use windows::{
    Win32::Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::Common::*},
    core::Interface,
};

struct Bench {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
}

impl Bench {
    fn new() -> Result<Self> {
        let (mut device, mut ctx) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_FLAG(0),
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut ctx),
            )?;
        }
        Ok(Self {
            device: device.context("device")?,
            ctx: ctx.context("context")?,
        })
    }
    fn staging(&self, edge: u32) -> Result<ID3D11Texture2D> {
        let mut tex = None;
        unsafe {
            self.device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: edge,
                    Height: edge,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut tex),
            )?;
        }
        tex.context("readback")
    }
    fn read(&self, frame: &Frame, out: &ID3D11Texture2D) -> Result<Vec<u8>> {
        let srv = frame.render(&self.device, &self.ctx)?.into_parts().0;
        let edge = frame.pose.size as usize;
        let mut bytes = Vec::with_capacity(edge * edge * 4);
        unsafe {
            let tex: ID3D11Texture2D = srv.GetResource()?.cast()?;
            self.ctx.CopyResource(out, &tex);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(out, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            for row in 0..edge {
                let line = mapped
                    .pData
                    .cast::<u8>()
                    .add(row * mapped.RowPitch as usize);
                bytes.extend_from_slice(std::slice::from_raw_parts(line, edge * 4));
            }
            self.ctx.Unmap(out, 0);
        }
        Ok(bytes)
    }
    fn query(&self, kind: D3D11_QUERY) -> Result<ID3D11Query> {
        let mut query = None;
        unsafe {
            self.device.CreateQuery(
                &D3D11_QUERY_DESC {
                    Query: kind,
                    MiscFlags: 0,
                },
                Some(&mut query),
            )?;
        }
        query.context("query")
    }
    fn time(&self, frame: &mut Frame, staging: &ID3D11Texture2D) -> Result<Option<f64>> {
        let disjoint = self.query(D3D11_QUERY_TIMESTAMP_DISJOINT)?;
        let start = self.query(D3D11_QUERY_TIMESTAMP)?;
        let end = self.query(D3D11_QUERY_TIMESTAMP)?;
        let (mut a, mut b) = (0u64, 0u64);
        let mut freq = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
        let pose = frame.pose;
        let before = frame.session.draws();
        const SAMPLES: u64 = 72;
        unsafe {
            self.ctx.Begin(&disjoint);
            self.ctx.End(&start);
        }
        for i in 0..SAMPLES {
            frame.pose.yaw = (29. + (i as f32 * 0.11).sin() * 5.).to_radians();
            frame.pose.lamps[i as usize % 19] = i as f32 / SAMPLES as f32;
            frame.render(&self.device, &self.ctx)?;
        }
        unsafe {
            self.ctx.End(&end);
            self.ctx.End(&disjoint);
        }
        ensure!(frame.session.draws() - before == SAMPLES);
        // A staging map fences the query. Never include readback in the interval.
        self.read(frame, staging)?;
        unsafe {
            self.ctx.GetData(
                &disjoint,
                Some((&raw mut freq).cast()),
                size_of_val(&freq) as u32,
                0,
            )?;
            self.ctx.GetData(
                &start,
                Some((&raw mut a).cast()),
                size_of::<u64>() as u32,
                0,
            )?;
            self.ctx
                .GetData(&end, Some((&raw mut b).cast()), size_of::<u64>() as u32, 0)?;
        }
        frame.pose = pose;
        if freq.Disjoint.as_bool() || freq.Frequency == 0 || b <= a {
            return Ok(None);
        }
        Ok(Some(
            (b - a) as f64 * 1000. / freq.Frequency as f64 / SAMPLES as f64,
        ))
    }
}
fn pose(edge: u32, m: &Motion) -> Pose {
    Pose {
        size: edge as f32,
        yaw: m.angle[0].to_radians(),
        pitch: m.angle[1].to_radians(),
        quality: if edge < 140 {
            -1.
        } else if edge < 600 {
            2.
        } else {
            3.
        },
        lamps: m.lamps(),
    }
}

#[test]
#[ignore = "Needs a hardware D3D11 device"]
fn prepared_and_deferred_core_have_identical_pixels() -> Result<()> {
    let bench = Bench::new()?;
    let mut threading = D3D11_FEATURE_DATA_THREADING::default();
    unsafe {
        bench.device.CheckFeatureSupport(
            D3D11_FEATURE_THREADING,
            (&raw mut threading).cast(),
            std::mem::size_of_val(&threading) as u32,
        )?;
    }
    ensure!(
        threading.DriverConcurrentCreates.as_bool(),
        "no concurrent creation"
    );
    for edge in [72, 320, 768] {
        let device = bench.device.clone();
        let load = move |device| {
            let (tx, _) = oneshot::channel();
            Session::load(tx, edge >= 600, edge < 140, device)
        };
        let background = std::thread::spawn(move || load(Some(device)));
        let mut reference = Frame {
            session: Arc::new(load(None)?),
            pose: pose(edge, &Motion::default()),
        };
        let mut prepared = Frame {
            session: Arc::new(background.join().expect("background upload")?),
            pose: reference.pose,
        };
        ensure!(
            matches!(*prepared.session.state.lock().unwrap(), State::Resident(_))
                && matches!(*reference.session.state.lock().unwrap(), State::Upload(_)),
            "both probes reached the same upload path"
        );
        let readback = bench.staging(edge)?;
        for lamp in [None, Some(0), Some(7), Some(18)] {
            if let Some(k) = lamp {
                reference.pose.lamps[k] = 1.7;
                reference.pose.yaw += 0.04;
                reference.pose.pitch -= 0.02;
                prepared.pose = reference.pose;
            }
            ensure!(
                bench.read(&reference, &readback)? == bench.read(&prepared, &readback)?,
                "different pixels for {edge} and {lamp:?}"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "Dedicated D3D11 QA device and an empty output path in YLMCL_CORE_PROOF"]
fn measure_command_block() -> Result<()> {
    let dir = PathBuf::from(std::env::var_os("YLMCL_CORE_PROOF").context("YLMCL_CORE_PROOF")?);
    ensure!(dir.is_absolute());
    fs::create_dir(&dir)?;
    let bench = Bench::new()?;
    let mut stats = Vec::new();
    for edge in [72, 132, 320, 768] {
        let before = Instant::now();
        let maps = Maps::load_with(edge >= 600, edge < 140, Ok)?;
        let decode = before.elapsed().as_secs_f64() * 1000.;
        let bytes = maps.base.len() + maps.energy.len();
        let mut m = Motion::default();
        let (tx, _rx) = oneshot::channel();
        let mut frame = Frame {
            session: Arc::new(Session::new(tx, edge < 140, State::Upload(maps))),
            pose: pose(edge, &m),
        };
        let readback = bench.staging(edge)?;
        let mut raw = bench.read(&frame, &readback)?;
        let identical = bench.read(&frame, &readback)?;
        ensure!(
            identical == raw && frame.session.draws() == 1,
            "static pixels must be cached"
        );
        for p in raw.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        image::save_buffer(
            dir.join(format!("rest-{edge}.png")),
            &raw,
            edge,
            edge,
            image::ColorType::Rgba8,
        )?;
        let mut times = Vec::new();
        for _ in 0..7 {
            if let Some(ms) = bench.time(&mut frame, &readback)? {
                times.push(ms);
            }
        }
        ensure!(!times.is_empty(), "no usable timestamp interval");
        times.sort_by(f64::total_cmp);
        stats.push(
            serde_json::json!({"edge":edge,"gpuMs":times,"medianMs":times[times.len()/2],
                    "decodeMs":decode,"mapBytes":bytes,"targetBytes":edge*edge*4}),
        );
        if edge != 768 {
            continue;
        }
        // Read one luminous die at a time with all other sources off.
        // This includes the changing response outside the aperture.
        let pose0 = frame.pose;
        for selected in [None, Some(1), Some(7), Some(16)] {
            frame.pose.lamps = [0.; 20];
            if let Some(k) = selected {
                frame.pose.lamps[k] = 1.7;
            }
            let mut pixels = bench.read(&frame, &readback)?;
            for p in pixels.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
            let stem = selected.map_or("off".to_string(), |v| v.to_string());
            image::save_buffer(
                dir.join(format!("source-{stem}.png")),
                &pixels,
                edge,
                edge,
                image::ColorType::Rgba8,
            )?;
        }
        frame.pose = pose0;
        let mut clip = BufWriter::new(File::create_new(dir.join("pose-768x768-30fps.bgra"))?);
        for i in 0..480 {
            let t = i as f32 / 30.;
            m.running = (180..402).contains(&i);
            if (102..430).contains(&i) {
                m.aim(
                    ((t - 3.4) * 1.14).sin() * 0.72,
                    ((t - 3.4) * 1.58).sin() * 0.66,
                    true,
                );
            } else {
                m.aim(0., 0., true);
            }
            if matches!(i, 86 | 181 | 250 | 282 | 301 | 349 | 400) {
                m.pulse(83 + i as u64 * 1999)
            }
            m.step(1. / 30.);
            frame.pose = pose(edge, &m);
            clip.write_all(&bench.read(&frame, &readback)?)?;
        }
        clip.flush()?;
    }
    fs::write(dir.join("gpu.json"), serde_json::to_vec_pretty(&stats)?)?;
    Ok(())
}
