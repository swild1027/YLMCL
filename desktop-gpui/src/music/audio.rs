//! The playback thread owns the output stream. It blocks on commands when
//! paused, only checking for end of stream while samples are playing.
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::{
    fs::File,
    io::BufReader,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use tokio::sync::mpsc::UnboundedSender;

pub(super) fn decode(file: File) -> Result<Decoder<BufReader<File>>, String> {
    Decoder::try_from(file).map_err(|e| e.to_string())
}

pub(super) enum Command {
    Load {
        path: PathBuf,
        token: u64,
        volume: u8,
    },
    Refresh(u64),
    Volume(u8),
    Stop,
}

pub(super) enum Event {
    Mode { token: u64, playing: bool },
    Ended(u64),
    Failed(u64, String),
}

pub(super) fn start(
    allowed: Arc<AtomicBool>,
    events: UnboundedSender<Event>,
) -> Result<mpsc::Sender<Command>, String> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("ylmcl-audio".into())
        .spawn(move || run(rx, events, allowed))
        .map_err(|e| e.to_string())?;
    Ok(tx)
}

struct Active {
    // Drop the player before its stream.
    player: Player,
    _stream: MixerDeviceSink,
    token: u64,
}

impl Active {
    fn open(
        path: PathBuf,
        token: u64,
        volume: u8,
        events: &UnboundedSender<Event>,
    ) -> Result<Self, String> {
        let meta =
            std::fs::symlink_metadata(&path).map_err(|_| "找不到本机音乐副本，请重新关联。")?;
        if !meta.file_type().is_file() || meta.len() > 96 * 1024 * 1024 {
            return Err("本机音乐副本不是受支持的文件。".into());
        }
        let source = decode(File::open(path).map_err(|e| e.to_string())?)?.buffered();
        if source.clone().next().is_none() {
            return Err("此副本没有可解码的声音。".into());
        }
        let errors = events.clone();
        let stream = DeviceSinkBuilder::from_default_device()
            .and_then(|d| {
                d.with_error_callback(move |e| {
                    let _ = errors.send(Event::Failed(token, format!("默认音频设备中断：{e}")));
                })
                .open_stream()
            })
            .map_err(|e| format!("无法打开默认音频设备：{e}"))?;
        let player = Player::connect_new(stream.mixer());
        player.pause();
        player.set_volume(f32::from(volume) / 100.);
        player.append(source);
        Ok(Self {
            player,
            _stream: stream,
            token,
        })
    }

    fn update_mode(&self, allowed: &AtomicBool, events: &UnboundedSender<Event>) {
        let playing = allowed.load(Ordering::Acquire);
        if playing {
            self.player.play();
        } else {
            self.player.pause();
        }
        let _ = events.send(Event::Mode {
            token: self.token,
            playing,
        });
    }
}

fn run(rx: mpsc::Receiver<Command>, events: UnboundedSender<Event>, allowed: Arc<AtomicBool>) {
    let mut active: Option<Active> = None;
    loop {
        let playing = active.as_ref().is_some_and(|a| !a.player.is_paused());
        let command = if playing {
            rx.recv_timeout(Duration::from_millis(160))
        } else {
            rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        };
        match command {
            Ok(Command::Load {
                path,
                token,
                volume,
            }) => {
                active = None;
                match Active::open(path, token, volume, &events) {
                    Ok(playing) => {
                        playing.update_mode(&allowed, &events);
                        active = Some(playing);
                    }
                    Err(e) => {
                        let _ = events.send(Event::Failed(token, e));
                    }
                }
            }
            Ok(Command::Refresh(token)) => {
                if let Some(a) = active.as_ref().filter(|a| a.token == token) {
                    a.update_mode(&allowed, &events);
                }
            }
            Ok(Command::Volume(value)) => {
                if let Some(a) = active.as_ref() {
                    a.player.set_volume(f32::from(value) / 100.);
                }
            }
            Ok(Command::Stop) => {
                active = None;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(a) = active.as_ref().filter(|a| a.player.empty()) {
                    let _ = events.send(Event::Ended(a.token));
                    active = None;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::Active;
    use std::{
        thread,
        time::{Duration, Instant},
    };

    fn until(f: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !f() {
            assert!(Instant::now() < deadline, "audio cursor did not advance");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[ignore = "requires a real Windows default output endpoint; fixture is silent"]
    fn real_output_cursor_resumes_without_restarting_the_track() {
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path().join("silent-fixture.wav");
        super::super::tests::waveform(&path);
        let (events, _received) = tokio::sync::mpsc::unbounded_channel();
        let output = Active::open(path, 1, 0, &events).expect("default Windows output");
        output.player.play();
        until(|| output.player.get_pos() >= Duration::from_millis(100));
        output.player.pause();
        thread::sleep(Duration::from_millis(180));
        let position = output.player.get_pos();
        thread::sleep(Duration::from_millis(230));
        assert_eq!(output.player.get_pos(), position);
        output.player.play();
        until(|| output.player.get_pos() >= position + Duration::from_millis(100));
    }
}
