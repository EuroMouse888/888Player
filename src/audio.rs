use super::*;
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, SizedSample,
};
use std::{
    io::Read,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed},
        Arc,
    },
};

#[derive(Default)]
pub(super) struct Clock {
    frames: AtomicU64,
    volume: AtomicU32,
    paused: AtomicBool,
    ended: AtomicBool,
    failed: AtomicBool,
    eq: [AtomicU32; 5],
}
struct Mixer {
    rx: Receiver<Vec<f32>>,
    clock: Arc<Clock>,
    packet: Vec<f32>,
    cursor: usize,
    low: [[f32; 2]; 4],
    coeff: [f32; 4],
    last_db: [f32; 5],
    levels: [f32; 5],
}
impl Mixer {
    fn new(rx: Receiver<Vec<f32>>, clock: Arc<Clock>) -> Self {
        Self {
            rx,
            clock,
            packet: Vec::new(),
            cursor: 0,
            low: [[0.; 2]; 4],
            last_db: [0.; 5],
            levels: [1.; 5],
            coeff: [120., 480., 1900., 6500.]
                .map(|hz| 1. - (-std::f32::consts::TAU * hz / 48000.).exp()),
        }
    }
    fn fill<T: SizedSample + FromSample<f32>>(&mut self, out: &mut [T], channels: usize) {
        out.fill(T::EQUILIBRIUM);
        if self.clock.paused.load(Relaxed) {
            return;
        }
        let gain = f32::from_bits(self.clock.volume.load(Relaxed)) / 100.;
        let db = self
            .clock
            .eq
            .each_ref()
            .map(|g| f32::from_bits(g.load(Relaxed)));
        let enabled = db.iter().any(|g| g.abs() > 0.01);
        if enabled && db != self.last_db {
            self.levels = db.map(|g| 10f32.powf(g / 20.));
            self.last_db = db;
        }
        let levels = self.levels;
        let mut frames = 0;
        for dst in out.chunks_exact_mut(channels) {
            if self.cursor + 1 >= self.packet.len() {
                match self.rx.try_recv() {
                    Ok(v) => {
                        self.packet = v;
                        self.cursor = 0;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.clock.ended.store(true, Relaxed);
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                }
            }
            let mut pair = [self.packet[self.cursor], self.packet[self.cursor + 1]];
            if enabled {
                for (ch, sample) in pair.iter_mut().enumerate() {
                    let mut prev = 0.;
                    let mut sum = 0.;
                    for i in 0..4 {
                        let z = &mut self.low[i][ch];
                        *z += self.coeff[i] * (*sample - *z);
                        sum += (*z - prev) * levels[i];
                        prev = *z;
                    }
                    *sample = sum + (*sample - prev) * levels[4];
                }
            }
            let [l, r] = pair.map(|x| (x * gain).clamp(-1., 1.));
            #[cfg(all(test,target_os="linux"))]
            if l.abs()>0.001 || r.abs()>0.001 { SIGNAL.store(true,Relaxed); }
            if channels == 1 {
                dst[0] = T::from_sample((l + r) * 0.5)
            } else {
                dst[0] = T::from_sample(l);
                dst[1] = T::from_sample(r)
            }
            self.cursor += 2;
            frames += 1;
        }
        self.clock.frames.fetch_add(frames, Relaxed);
    }
}
#[cfg(all(test,target_os="linux"))]
static SIGNAL:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);

#[cfg(all(test,target_os="linux"))]
#[test]
#[ignore = "Debian VM playback with virtual ALSA output"]
fn vm_playback(){
    fn play(url:String)->Result<(),String>{
        SIGNAL.store(false,Relaxed);
        let mut p=Player::default();
        p.volume=30.;
        p.settings.data=serde_json::json!({"preload":false});
        p.results.push(Track{url,len:180.,..Default::default()});
        p.select_track(0,false);
        let start=Instant::now();
        while start.elapsed()<Duration::from_secs(65){
            p.poll();
            if !p.playback_error.is_empty(){return Err(p.playback_error.clone())}
            if p.pos()>=5. && SIGNAL.load(Relaxed){
                println!("PCM_OK {:.2}s",p.pos());
                return Ok(())
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        Err("Tiempo de espera agotado".into())
    }
    if std::env::var_os("VM_LOGIN").is_some(){
        let (_tx,rx)=channel();
        let mut source=linux::login_window(&rx).unwrap();
        linux::verify_login(&rx,||music::account(&mut source,Some("YouTube Music"))).unwrap();
        music::use_session(Some(source));
    }else{
        play("/tmp/example.mp3".into()).unwrap();
        println!("LOCAL_OK");
    }
    match play(format!("{}dQw4w9WgXcQ",music::VIDEO)){
        Ok(())=>println!("YOUTUBE_OK"),
        Err(e)=>{
            let reason=if streams::verification_required(&e){"VERIFICATION"}else if e.starts_with("YouTube session:"){"SESSION"}else{"STREAM"};
            println!("FAILED_{reason}");
            panic!("Playback failed");
        }
    }
}
#[test]
fn eq_cache_follows_live_changes() {
    let (tx, rx) = sync_channel(1);
    tx.send(vec![0.1; 10]).unwrap();
    let clock = Arc::new(Clock::default());
    clock.volume.store(100f32.to_bits(), Relaxed);
    let mut mixer = Mixer::new(rx, clock.clone());
    for db in [6f32, 6., 0., 6., -3.] {
        for band in &clock.eq { band.store(db.to_bits(), Relaxed); }
        let mut frame = [0f32; 2];
        mixer.fill(&mut frame, 2);
        assert!((frame[0] - 0.1 * 10f32.powf(db / 20.)).abs() < 1e-6);
    }
}
impl Clock {
    pub(super) fn configure(&self, volume: f32, gains: [f32;5]) {
        self.volume.store(volume.to_bits(), Relaxed);
        for (c,g) in self.eq.iter().zip(gains) { c.store(g.to_bits(), Relaxed); }
    }
    pub(super) fn cancel(&self) { self.paused.store(true, Relaxed); }
    pub(super) fn cancelled(&self) -> bool { self.paused.load(Relaxed) }
    pub(super) fn samples_started(&self) -> bool { self.frames.load(Relaxed) > 0 }
}
fn output<T: SizedSample + FromSample<f32>>(
    dev: &cpal::Device,
    config: cpal::StreamConfig,
    mut mixer: Mixer,
) -> Result<cpal::Stream, String> {
    let channels = config.channels as usize;
    let state = mixer.clock.clone();
    dev.build_output_stream(
        config,
        move |out: &mut [T], _| mixer.fill(out, channels),
        move |_| state.failed.store(true, Relaxed),
        None,
    )
    .map_err(|e| e.to_string())
}
pub struct Audio {
    child: Child,
    _reader: Option<NetworkReader>,
    _stream: cpal::Stream,
    rate: u32,
    clock: Arc<Clock>,
    exit: Option<bool>,
}
struct NetworkReader(Child);
impl Drop for NetworkReader {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn decoder(source: &str, at: f32, rate: u32) -> Result<(Child, Option<NetworkReader>), String> {
    let mut ff = cmd("ffmpeg");
    ff.args(["-nostdin", "-loglevel", "error"]);
    let mut reader = None;
    if source.starts_with(music::VIDEO) {
        let mut process = NetworkReader(cmd("yt-dlp")
            .args(["--ignore-config", "--quiet", "--no-warnings", "--no-playlist",
                "--socket-timeout", "10", "--retries", "1", "--extractor-retries", "1",
                "-f", "bestaudio/best", "-o", "-", "--", source])
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn().map_err(|e| format!("yt-dlp: {e}"))?);
        ff.stdin(Stdio::from(process.0.stdout.take().unwrap()));
        ff.args(["-i", "pipe:0"]);
        reader = Some(process);
    } else if source.starts_with("http") {
        ff.args([
            "-rw_timeout",
            "15000000",
            "-reconnect",
            "1",
            "-reconnect_delay_max",
            "3",
        ]);
    }
    if at > 0. {
        ff.args(["-ss", &at.to_string()]);
    }
    // Pipes cannot seek; -ss must follow the input in that case.
    if reader.is_none() {
        ff.args(["-i", source]);
    }
    ff.args([
        "-vn",
        "-ac",
        "2",
        "-ar",
        &rate.to_string(),
        "-f",
        "f32le",
        "-flush_packets",
        "1",
        "pipe:1",
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .map(|child| (child, reader))
    .map_err(|e| format!("FFmpeg: {e}"))
}
const PACKET_FRAMES: usize = 1024;
fn packet_capacity(source: &str, rate: u32) -> usize {
    if source.starts_with("https://") || source.starts_with("http://") {
        // Fill ahead without delaying playback. Bound memory on high-rate devices.
        (rate as usize * 8).div_ceil(PACKET_FRAMES).clamp(96, 768)
    } else {
        96
    }
}
fn packets(mut reader: impl Read, tx: SyncSender<Vec<f32>>) {
    let mut bytes = [0u8; PACKET_FRAMES * 8];
    // Send the first 5 ms at 48 kHz immediately; fill the reserve during playback.
    let mut target = 256 * 8;
    loop {
        let mut n = 0;
        while n < target {
            match reader.read(&mut bytes[n..target]) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Ok(0) | Err(_) => break,
                Ok(count) => n += count,
            }
        }
        n -= n % 8;
        if n == 0 {
            break;
        }
        let samples = bytes[..n]
            .chunks_exact(4)
            .map(|s| f32::from_le_bytes(s.try_into().unwrap()))
            .collect();
        if tx.send(samples).is_err() {
            break;
        }
        target = bytes.len();
    }
}
pub struct Prepared {
    pub source: String,
    reader: Option<NetworkReader>,
    child: Option<Child>,
    rx: Option<Receiver<Vec<f32>>>,
    rate: u32,
}
impl Drop for Prepared {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
impl Prepared {
    pub fn new(source: String, at: f32, rate: u32) -> Result<Self, String> {
        let (mut child, reader) = decoder(&source, at, rate)?;
        let pipe = child.stdout.take().unwrap();
        let (tx, rx) = sync_channel(packet_capacity(&source, rate));
        std::thread::spawn(move || packets(pipe, tx));
        Ok(Self {
            source,
            child: Some(child),
            reader,
            rx: Some(rx),
            rate,
        })
    }
}
impl Audio {
    pub fn rate(&self) -> u32 {
        self.rate
    }
    pub fn eq(&self, gains: [f32; 5]) {
        for (c, g) in self.clock.eq.iter().zip(gains) {
            c.store(g.to_bits(), Relaxed);
        }
    }
    pub fn start(
        source: &str,
        at: f32,
        volume: f32,
        warm: Option<Prepared>,
    ) -> Result<Self, String> {
        let clock = Arc::new(Clock::default());
        clock.configure(volume,[0.;5]);
        Self::start_with_clock(source,at,warm,clock)
    }
    pub(super) fn start_with_clock(source: &str, at: f32, warm: Option<Prepared>, clock: Arc<Clock>) -> Result<Self,String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("No Windows audio output device")?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let rate = config.sample_rate();
        let mut ready = match warm {
            Some(w) if w.rate == rate && at == 0. => w,
            _ => Prepared::new(source.into(), at, rate)?,
        };
        let mut mixer = Mixer::new(ready.rx.take().unwrap(), clock.clone());
        mixer.coeff = [120., 480., 1900., 6500.]
            .map(|hz| 1. - (-std::f32::consts::TAU * hz / rate as f32).exp());
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => output::<f32>(&device, config.into(), mixer),
            cpal::SampleFormat::I16 => output::<i16>(&device, config.into(), mixer),
            cpal::SampleFormat::I32 => output::<i32>(&device, config.into(), mixer),
            other => return Err(format!("Unsupported output format {other:?}")),
        }?;
        stream.play().map_err(|e| e.to_string())?;
        let child = ready.child.take().unwrap();
        Ok(Self {
            child,
            _stream: stream,
            _reader: ready.reader.take(),
            rate,
            clock,
            exit: None,
        })
    }
    pub fn position(&self) -> f32 {
        self.clock.frames.load(Relaxed) as f32 / self.rate as f32
    }
    pub fn volume(&self, v: f32) {
        self.clock.volume.store(v.to_bits(), Relaxed)
    }
    pub fn pause(&self, v: bool) {
        self.clock.paused.store(v, Relaxed)
    }
    pub(super) fn interruption(&self) -> String {
        if self.clock.failed.load(Relaxed) {
            return "Audio output device disconnected or stopped".into();
        }
        match self.exit {
            Some(false) => "FFmpeg could not read the audio stream",
            _ if self.position() == 0. => "The stream returned no audio samples",
            _ => "The audio stream ended before the song finished",
        }.into()
    }
    pub fn finished(&mut self) -> Option<bool> {
        if self.clock.failed.load(Relaxed) {
            return Some(false);
        }
        if self.exit.is_none() {
            self.exit = self.child.try_wait().ok().flatten().map(|s| s.success())
        }
        if self.clock.ended.load(Relaxed) {
            self.exit
                .map(|ok| ok && self.clock.frames.load(Relaxed) > 0)
        } else {
            None
        }
    }
}
impl Drop for Audio {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
#[test]
fn first_audio_packet_precedes_end_of_input() {
    struct Stream(bool);
    impl Read for Stream {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            assert!(!self.0, "reader waited for the rest of the song");
            self.0 = true;
            Ok(out.len().min(256 * 8))
        }
    }
    let (tx, rx) = sync_channel(1);
    drop(rx);
    packets(Stream(false), tx);
}
#[test]
fn network_reserve_survives_six_seconds_without_input() {
    for rate in [44100, 48000, 96000] {
        let capacity = packet_capacity("https://example.test/music", rate);
        let (tx, rx) = sync_channel(capacity);
        let clock = Arc::new(Clock::default());
        clock.volume.store(100f32.to_bits(), Relaxed);
        let mut mixer = Mixer::new(rx, clock.clone());
        let mut output = [0f32; PACKET_FRAMES * 2];
        tx.try_send(vec![0.25; output.len()]).unwrap();
        mixer.fill(&mut output, 2);
        assert_eq!(output[0], 0.25);
        for _ in 0..capacity {
            tx.try_send(vec![0.5; output.len()]).unwrap();
        }
        for _ in 0..(rate as usize * 6).div_ceil(PACKET_FRAMES) {
            mixer.fill(&mut output, 2);
            assert!(output.iter().all(|&x| x == 0.5));
        }
    }
    assert_eq!(packet_capacity("local.wav", 48000), 96);
}
#[test]
fn live_volume_pause_and_buffering() {
    let clock = Arc::new(Clock::default());
    let (tx, rx) = sync_channel(2);
    let mut m = Mixer::new(rx, clock.clone());
    let mut out = [0f32; 2];
    m.fill(&mut out, 2);
    assert_eq!(clock.frames.load(Relaxed), 0);
    tx.send(vec![0.1, 0.2, 0.4, 0.6, 0.8, 1.]).unwrap();
    clock.volume.store(100_f32.to_bits(), Relaxed);
    m.fill(&mut out, 2);
    assert_eq!(out, [0.1, 0.2]);
    clock.volume.store(50_f32.to_bits(), Relaxed);
    m.fill(&mut out, 2);
    assert_eq!(out, [0.2, 0.3]);
    clock.paused.store(true, Relaxed);
    m.fill(&mut out, 2);
    assert_eq!(out, [0., 0.]);
    assert_eq!(clock.frames.load(Relaxed), 2);
    clock.paused.store(false, Relaxed);
    m.fill(&mut out, 2);
    assert_eq!(out, [0.4, 0.5]);
    assert_eq!(clock.frames.load(Relaxed), 3);
    clock.volume.store(0.1_f32.to_bits(), Relaxed);
    tx.send(vec![1., 1.]).unwrap();
    m.fill(&mut out, 2);
    assert!((out[0] - 0.001).abs() < 0.000001);
}
#[test]
fn local_media_pipeline() {
    let path = std::env::temp_dir().join(format!("oyt-{}-av.mp4", std::process::id()));
    let file = path.to_str().unwrap();
    let status = cmd("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=160x90:rate=10",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=320:sample_rate=48000",
            "-t",
            "3",
            "-c:v",
            "mpeg4",
            "-c:a",
            "aac",
            file,
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let (child, _reader) = decoder(file, 1., 48000).unwrap();
    let data = child.wait_with_output().unwrap();
    assert!(data.status.success());
    assert!((data.stdout.len() as i64 - 2 * 48000 * 8).abs() < 16000);
    let mut theme = theme::Theme::default();
    theme.data = serde_json::json!({"video_panel":{"fps":10,"res_w":160,"res_h":90}});
    let mut video = video::Video::default();
    video.prepare(file);
    let start = Instant::now();
    let ctx = Context::default();
    let mut frames = 0;
    for i in 0..240 {
        let pos = 1. + i as f32 / 100.;
        let out = ctx.run(RawInput::default(), |ctx| {
            video.update(ctx, &theme, Some(start), pos)
        });
        frames += out
            .textures_delta
            .set
            .iter()
            .filter(|(_, d)| d.image.size() == [160, 90])
            .count();
        if frames >= 4 {
            break;
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    video.stop();
    std::fs::remove_file(path).unwrap();
    assert!(frames >= 4, "Only received {frames} frames");
}
#[test]
#[ignore = "Requires a Windows playback device"]
fn windows_audio_output() {
    let path = std::env::temp_dir().join(format!("oyt-{}-silent.wav", std::process::id()));
    let file = path.to_str().unwrap();
    assert!(cmd("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo",
            "-t",
            "6",
            file
        ])
        .status()
        .unwrap()
        .success());
    let mut player = Player::default();
    player.queue.push(Track { url: file.into(), len: 6., ..Default::default() });
    player.volume = 30.;
    player.play(0);
    let deadline = Instant::now() + Duration::from_secs(8);
    while player.pos() < 1.25 && Instant::now() < deadline {
        player.poll();
        std::thread::sleep(Duration::from_millis(20))
    }
    assert!(player.audio.is_some(), "{}", player.status);
    let first = player.pos();
    assert!(first >= 1.25);
    let id = player.audio.as_ref().unwrap().child.id();
    player.audio.as_ref().unwrap().volume(65.);
    std::thread::sleep(Duration::from_millis(200));
    assert!(player.pos() > first);
    assert_eq!(player.audio.as_ref().unwrap().child.id(), id);
    player.pause();
    std::thread::sleep(Duration::from_millis(80));
    let paused = player.pos();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(paused, player.pos());
    player.resume();
    std::thread::sleep(Duration::from_millis(250));
    assert!(player.pos() > paused);
    player.stop();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn live_equalizer_attenuates_without_changing_position() {
    let clock = Arc::new(Clock::default());
    clock.volume.store(100f32.to_bits(), Relaxed);
    for band in &clock.eq {
        band.store((-6.0206f32).to_bits(), Relaxed);
    }
    let (tx, rx) = sync_channel(1);
    tx.send(vec![0.8, -0.4, 0.2, -0.8]).unwrap();
    let mut mixer = Mixer::new(rx, clock.clone());
    let mut out = [0f32; 4];
    mixer.fill(&mut out, 2);
    assert!((out[0] - 0.4).abs() < 0.001 && (out[3] + 0.4).abs() < 0.001);
    assert_eq!(clock.frames.load(Relaxed), 2);
}
