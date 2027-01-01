use std::collections::VecDeque;
use std::io::{self, Read};
use std::num::NonZero;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::widget::Widget;

use rodio::cpal::ErrorKind;
use rodio::{ChannelCount, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate, Source};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions, ReadOnlySource};
use symphonia::core::meta::MetadataOptions;

use crate::api::{self, ApiError, Hls};

const BUFFER_SECONDS: usize = 6;
const CHUNK: usize = 4096;
/// Segments that wait downloaded; one more is on its way. A segment lasts about ten seconds.
const SEGMENTS_AHEAD: usize = 2;
const FETCH_ATTEMPTS: u32 = 5;
const RETRY_AFTER: Duration = Duration::from_millis(300);
const TICK: Duration = Duration::from_millis(10);
const PLAY_TICK: Duration = Duration::from_millis(50);
const PAUSE_TICK: Duration = Duration::from_millis(250);
/// A device change comes as a burst of events; the new default is settled after this.
const DEVICE_SETTLE: Duration = Duration::from_millis(200);
const WEB_IDLE: Duration = Duration::from_secs(60);
pub const MAX_GAIN: f32 = 6.25;
const KNEE: f32 = 0.9;
const CEILING: f32 = 0.95;
const RELEASE_SECONDS: f32 = 0.06;
const DRIVE: f32 = 0.7;
const BASS_DRIVE: f32 = 1.2;
const BASS_HZ: f32 = 80.;
const BASS_DB: f32 = 18.;
const BASS_RAMP: f32 = 1. / 4096.;
const MAX_CHANNELS: usize = 8;

static BOOST: AtomicU32 = AtomicU32::new(0x3f80_0000);
static BASS: AtomicBool = AtomicBool::new(false);

pub fn set_bass(on: bool) {
    BASS.store(on, Ordering::Relaxed);
}

struct Shelf {
    b: [f32; 3],
    a: [f32; 2],
    state: [[f32; 4]; MAX_CHANNELS],
    mix: f32,
    target: f32,
    channel: usize,
    channels: usize,
}

impl Shelf {
    fn new(rate: u32, channels: usize) -> Self {
        let gain = 10f32.powf(BASS_DB / 40.);
        let w0 = std::f32::consts::TAU * BASS_HZ / rate.max(1) as f32;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / 2. * std::f32::consts::SQRT_2;
        let root = 2. * gain.sqrt() * alpha;
        let a0 = (gain + 1.) + (gain - 1.) * cos + root;
        Self {
            b: [
                gain * ((gain + 1.) - (gain - 1.) * cos + root) / a0,
                2. * gain * ((gain - 1.) - (gain + 1.) * cos) / a0,
                gain * ((gain + 1.) - (gain - 1.) * cos - root) / a0,
            ],
            a: [
                -2. * ((gain - 1.) + (gain + 1.) * cos) / a0,
                ((gain + 1.) + (gain - 1.) * cos - root) / a0,
            ],
            state: [[0.; 4]; MAX_CHANNELS],
            mix: 0.,
            target: 0.,
            channel: 0,
            channels: channels.clamp(1, MAX_CHANNELS),
        }
    }

    fn idle(&self) -> bool {
        self.mix == 0. && self.target == 0.
    }

    fn step(&mut self) -> usize {
        let channel = self.channel;
        self.channel = (channel + 1) % self.channels;
        channel
    }

    fn process(&mut self, channel: usize, sample: f32) -> f32 {
        let s = &mut self.state[channel];
        let wet = self.b[0] * sample + self.b[1] * s[0] + self.b[2] * s[1]
            - self.a[0] * s[2]
            - self.a[1] * s[3];
        *s = [sample, s[0], wet, s[2]];
        if self.mix != self.target {
            self.mix = if self.mix < self.target {
                (self.mix + BASS_RAMP).min(self.target)
            } else {
                (self.mix - BASS_RAMP).max(self.target)
            };
        }
        sample + (wet - sample) * self.mix
    }
}

struct Leveler {
    reduction: f32,
    release: f32,
}

impl Leveler {
    fn new(rate: u32, channels: usize) -> Self {
        let samples = RELEASE_SECONDS * rate.max(1) as f32 * channels.max(1) as f32;
        Self {
            reduction: 1.,
            release: 1. - (-1. / samples).exp(),
        }
    }

    fn idle(&self) -> bool {
        self.reduction >= 0.9999
    }

    fn process(&mut self, sample: f32, ceiling: f32) -> f32 {
        let size = sample.abs();
        let wanted = if size > ceiling { ceiling / size } else { 1. };
        if wanted < self.reduction {
            self.reduction = wanted;
        } else {
            self.reduction += (wanted - self.reduction) * self.release;
        }
        drive(sample * self.reduction, ceiling)
    }
}

fn drive(sample: f32, ceiling: f32) -> f32 {
    if ceiling <= 1. {
        return limit(sample);
    }
    sample.tanh() / ceiling.tanh()
}

fn ceiling(gain: f32, bass: bool) -> f32 {
    CEILING + DRIVE * (gain - 1.).max(0.) + if bass { BASS_DRIVE } else { 0. }
}

fn limit(sample: f32) -> f32 {
    let size = sample.abs();
    if size <= KNEE {
        return sample;
    }
    let room = 1. - KNEE;
    sample.signum() * (KNEE + room * ((size - KNEE) / room).tanh())
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Status {
    pub loaded: bool,
    pub playing: bool,
    pub buffering: bool,
    pub ended: bool,
    pub failed: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
}

enum Command {
    Load(Arc<Hls>, u64, Vec<Vec<u8>>),
    Pause,
    Resume,
    Seek(u64),
    Stop,
    Volume(f32),
}

pub struct Audio {
    commands: Sender<Command>,
    status: Arc<Mutex<Status>>,
    web: std::cell::RefCell<Web>,
    volume: std::cell::Cell<f32>,
}

impl Audio {
    pub fn new() -> Self {
        let (commands, receiver) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let shared = status.clone();
        let _ = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || run(receiver, shared));
        Self {
            commands,
            status,
            web: Default::default(),
            volume: std::cell::Cell::new(1.),
        }
    }

    pub fn load(&self, hls: Arc<Hls>, position_ms: u64, head: Vec<Vec<u8>>) {
        self.web.take();
        let _ = self.commands.send(Command::Load(hls, position_ms, head));
    }

    pub fn load_web(&self, track_id: u64, position_ms: u64) {
        let _ = self.commands.send(Command::Stop);
        let mut web = self.web.borrow_mut();
        web.track = track_id;
        web.parked = None;
        web.paused = None;
        if web
            .widget
            .as_ref()
            .is_some_and(|widget| widget.load(track_id, position_ms))
        {
            return;
        }
        web.widget.take();
        web.widget = Some(Widget::open(track_id, position_ms, self.volume.get()));
    }

    pub fn pause(&self) {
        let mut web = self.web.borrow_mut();
        if web.active() {
            if let Some(widget) = &web.widget {
                widget.pause();
                web.paused = Some(Instant::now());
            }
            return;
        }
        drop(web);
        self.update_loaded(|status| status.playing = false);
        let _ = self.commands.send(Command::Pause);
    }

    pub fn resume(&self) {
        let mut web = self.web.borrow_mut();
        if let Some(parked) = web.parked.take() {
            let track = web.track;
            drop(web);
            self.load_web(track, parked.position_ms);
            return;
        }
        if let Some(widget) = &web.widget {
            widget.play();
            web.paused = None;
            return;
        }
        drop(web);
        self.update_loaded(|status| status.playing = true);
        let _ = self.commands.send(Command::Resume);
    }

    fn update_loaded(&self, update: impl FnOnce(&mut Status)) {
        if let Ok(mut status) = self.status.lock()
            && status.loaded
            && !status.failed
        {
            update(&mut status);
        }
    }

    pub fn seek(&self, position_ms: u64) {
        let mut web = self.web.borrow_mut();
        if let Some(parked) = web.parked.as_mut() {
            let ended = parked.ended;
            parked.position_ms = position_ms;
            parked.ended = false;
            if ended {
                let track = web.track;
                drop(web);
                self.load_web(track, position_ms);
            }
            return;
        }
        if let Some(widget) = &web.widget {
            widget.seek(position_ms);
            return;
        }
        drop(web);
        // The media controls read status again before the decoder handles the seek.
        self.update_loaded(|status| status.position_ms = position_ms.min(status.duration_ms));
        let _ = self.commands.send(Command::Seek(position_ms));
    }

    pub fn reset_session(&self) {
        self.web.take();
        let _ = self.commands.send(Command::Stop);
    }
    pub fn stop(&self) {
        let mut web = self.web.borrow_mut();
        web.parked = None;
        match web.widget.as_ref() {
            Some(widget) if widget.ready() => {
                widget.stop();
                web.paused = Some(Instant::now());
            }
            Some(_) => drop(web.widget.take()),
            None => {}
        }
        drop(web);
        let _ = self.commands.send(Command::Stop);
    }

    pub fn tick(&self) {
        let mut web = self.web.borrow_mut();
        let idle = web.paused.is_some_and(|at| at.elapsed() > WEB_IDLE);
        if !idle {
            return;
        }
        web.paused = None;
        if let Some(widget) = web.widget.take() {
            let status = widget.status();
            if status.loaded && !status.failed {
                web.parked = Some(Status {
                    playing: false,
                    buffering: false,
                    ..status
                });
            }
        }
    }

    pub fn set_volume(&self, gain: f32) {
        let gain = if gain.is_finite() {
            gain.clamp(0., MAX_GAIN)
        } else {
            1.
        };
        BOOST.store(gain.max(1.).to_bits(), Ordering::Relaxed);
        let volume = gain.min(1.);
        self.volume.set(volume);
        if let Some(widget) = &self.web.borrow().widget {
            widget.volume(volume);
        }
        let _ = self.commands.send(Command::Volume(volume));
    }

    pub fn web(&self) -> bool {
        self.web.borrow().active()
    }

    pub fn status(&self) -> Status {
        let web = self.web.borrow();
        if let Some(parked) = web.parked {
            return parked;
        }
        if let Some(widget) = &web.widget {
            return widget.status();
        }
        drop(web);
        self.status.lock().map(|status| *status).unwrap_or_default()
    }
}

#[derive(Default)]
struct Web {
    widget: Option<Widget>,
    track: u64,
    paused: Option<Instant>,
    parked: Option<Status>,
}

impl Web {
    fn active(&self) -> bool {
        self.widget.is_some() || self.parked.is_some()
    }
}

struct Queue {
    samples: Mutex<VecDeque<f32>>,
    space: Condvar,
    format: OnceLock<(u32, u16)>,
    done: AtomicBool,
    failed: AtomicBool,
    cancel: AtomicBool,
    played: AtomicU64,
}

impl Queue {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            samples: Mutex::new(VecDeque::new()),
            space: Condvar::new(),
            format: OnceLock::new(),
            done: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            played: AtomicU64::new(0),
        })
    }

    fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        self.space.notify_all();
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn push(&self, data: &[f32], capacity: usize) -> bool {
        let Ok(mut samples) = self.samples.lock() else {
            return false;
        };
        while samples.len() >= capacity && !self.cancelled() {
            samples = match self.space.wait_timeout(samples, Duration::from_millis(200)) {
                Ok((guard, _)) => guard,
                Err(_) => return false,
            };
        }
        if self.cancelled() {
            return false;
        }
        samples.extend(data.iter().copied());
        true
    }

    fn empty(&self) -> bool {
        self.samples
            .lock()
            .map(|samples| samples.is_empty())
            .unwrap_or(true)
    }
}

struct QueueSource {
    queue: Arc<Queue>,
    chunk: Vec<f32>,
    cursor: usize,
    channels: ChannelCount,
    rate: SampleRate,
    gain: f32,
    ceiling: f32,
    shelf: Shelf,
    eq: crate::eq::Equalizer,
    leveler: Leveler,
}

impl Iterator for QueueSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.cursor >= self.chunk.len() {
            self.chunk.clear();
            self.cursor = 0;
            if let Ok(mut samples) = self.queue.samples.lock() {
                let take = samples.len().min(CHUNK);
                self.chunk.extend(samples.drain(..take));
            }
            self.queue.space.notify_all();
            if self.chunk.is_empty() {
                if self.queue.done.load(Ordering::SeqCst) || self.queue.cancelled() {
                    return None;
                }
                return Some(0.0);
            }
            self.queue
                .played
                .fetch_add(self.chunk.len() as u64, Ordering::Relaxed);
            self.gain = f32::from_bits(BOOST.load(Ordering::Relaxed));
            let bass = BASS.load(Ordering::Relaxed);
            self.ceiling = ceiling(self.gain, bass);
            self.shelf.target = if bass { 1. } else { 0. };
            self.eq.update();
        }
        let mut sample = self.chunk[self.cursor];
        self.cursor += 1;
        let channel = self.shelf.step();
        let mut shaped = !self.shelf.idle();
        if shaped {
            sample = self.shelf.process(channel, sample);
        }
        if !self.eq.idle() {
            sample = self.eq.process(channel, sample);
            shaped = true;
        }
        if shaped || self.gain > 1. || !self.leveler.idle() {
            return Some(
                self.leveler
                    .process(sample * self.gain.max(1.), self.ceiling),
            );
        }
        Some(sample)
    }
}

impl Source for QueueSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

struct Playback {
    hls: Arc<Hls>,
    queue: Arc<Queue>,
    base_ms: u64,
    attached: bool,
}

/// The open output device. The system does not move a stream to another device by itself, so
/// `lost` is set when the default device changes or goes away, and a new output is opened.
struct Output {
    player: Player,
    lost: Arc<AtomicBool>,
    _sink: MixerDeviceSink,
}

impl Output {
    fn open(volume: f32) -> Option<Self> {
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        let mut sink = DeviceSinkBuilder::from_default_device()
            .ok()
            .and_then(|builder| {
                builder
                    .with_error_callback(move |error| {
                        if matches!(
                            error.kind(),
                            ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated
                        ) {
                            flag.store(true, Ordering::SeqCst);
                        }
                    })
                    .open_sink_or_fallback()
                    .ok()
            })
            .or_else(|| DeviceSinkBuilder::open_default_sink().ok())?;
        sink.log_on_drop(false);
        let player = Player::connect_new(sink.mixer());
        player.set_volume(volume);
        Some(Self {
            player,
            lost,
            _sink: sink,
        })
    }

    fn lost(&self) -> bool {
        self.lost.load(Ordering::SeqCst)
    }
}

fn run(commands: Receiver<Command>, status: Arc<Mutex<Status>>) {
    let mut output = Output::open(1.);
    let mut volume = 1.;
    let mut current: Option<Playback> = None;
    let mut paused = false;
    loop {
        let wait = match &current {
            None => None,
            Some(playback)
                if !playback.attached && !playback.queue.failed.load(Ordering::SeqCst) =>
            {
                Some(TICK)
            }
            Some(_) if paused => Some(PAUSE_TICK),
            Some(_) => Some(PLAY_TICK),
        };
        let received = match wait {
            Some(wait) => commands.recv_timeout(wait),
            None => commands.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match received {
            Ok(command) => {
                let load = match command {
                    Command::Load(hls, position, head) => {
                        paused = false;
                        Some((hls, position, head))
                    }
                    Command::Seek(position) => current
                        .as_ref()
                        .map(|playback| (playback.hls.clone(), position, Vec::new())),
                    Command::Pause => {
                        paused = true;
                        None
                    }
                    Command::Resume => {
                        paused = false;
                        None
                    }
                    Command::Stop => {
                        if let Some(playback) = current.take() {
                            playback.queue.cancel();
                        }
                        if let Some(output) = &output {
                            output.player.clear();
                        }
                        None
                    }
                    Command::Volume(level) => {
                        volume = level;
                        if let Some(output) = &output {
                            output.player.set_volume(level);
                        }
                        None
                    }
                };
                if let Some((hls, position, head)) = load {
                    if let Some(playback) = current.take() {
                        playback.queue.cancel();
                    }
                    if let Some(output) = &output {
                        output.player.clear();
                    }
                    current = Some(start(hls, position, head));
                }
                if let Some(output) = &output {
                    if paused {
                        output.player.pause()
                    } else {
                        output.player.play()
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if let Some(playback) = current.as_mut()
            && !paused
            && output.as_ref().is_none_or(Output::lost)
        {
            // The decoded samples outlive the device, so playback goes on where it stopped.
            if output.take().is_some() {
                std::thread::sleep(DEVICE_SETTLE);
            }
            output = Output::open(volume);
            playback.attached = false;
            // Without any device the track waits, paused, for one to come back.
            paused = output.is_none();
        }
        if let (Some(playback), Some(player)) = (
            current.as_mut(),
            output.as_ref().map(|output| &output.player),
        ) && !playback.attached
            && let Some(&(rate, channels)) = playback.queue.format.get()
            && let (Some(rate), Some(channels)) = (NonZero::new(rate), NonZero::new(channels))
        {
            player.append(QueueSource {
                queue: playback.queue.clone(),
                chunk: Vec::new(),
                cursor: 0,
                channels,
                rate,
                gain: 1.,
                ceiling: CEILING,
                shelf: Shelf::new(rate.get(), channels.get() as usize),
                eq: crate::eq::Equalizer::new(rate.get(), channels.get() as usize),
                leveler: Leveler::new(rate.get(), channels.get() as usize),
            });
            playback.attached = true;
            if !paused {
                player.play();
            }
        }
        let next = match &current {
            None => Status::default(),
            Some(playback) => {
                let queue = &playback.queue;
                let failed = queue.failed.load(Ordering::SeqCst);
                let done = queue.done.load(Ordering::SeqCst);
                let empty = queue.empty();
                let played_ms = queue
                    .format
                    .get()
                    .map(|&(rate, channels)| {
                        queue.played.load(Ordering::Relaxed) * 1000
                            / (u64::from(rate) * u64::from(channels.max(1))).max(1)
                    })
                    .unwrap_or(0);
                let ended = !failed
                    && done
                    && empty
                    && output.as_ref().is_some_and(|output| output.player.empty());
                Status {
                    loaded: true,
                    playing: !paused && !failed && !ended,
                    buffering: !paused && !done && empty,
                    ended,
                    failed,
                    position_ms: (playback.base_ms + played_ms).min(playback.hls.duration_ms),
                    duration_ms: playback.hls.duration_ms,
                }
            }
        };
        if let Ok(mut shared) = status.lock() {
            *shared = next;
        }
    }
}

fn start(hls: Arc<Hls>, position_ms: u64, head: Vec<Vec<u8>>) -> Playback {
    let position_ms = position_ms.min(hls.duration_ms.saturating_sub(1000));
    let first = hls
        .segments
        .iter()
        .rposition(|segment| segment.start_ms <= position_ms)
        .unwrap_or(0);
    let skip_ms = position_ms - hls.segments[first].start_ms;
    let queue = Queue::new();
    let worker_queue = queue.clone();
    let worker_hls = hls.clone();
    let _ = std::thread::Builder::new()
        .name("decoder".into())
        .spawn(move || {
            let head = if first == 0 { head } else { Vec::new() };
            if decode(&worker_hls, first, skip_ms, head, &worker_queue).is_err()
                && !worker_queue.cancelled()
            {
                worker_queue.failed.store(true, Ordering::SeqCst);
            }
            worker_queue.done.store(true, Ordering::SeqCst);
        });
    Playback {
        hls,
        queue,
        base_ms: position_ms,
        attached: false,
    }
}

fn decode(
    hls: &Hls,
    first: usize,
    skip_ms: u64,
    head: Vec<Vec<u8>>,
    queue: &Arc<Queue>,
) -> Result<(), ()> {
    let mut urls: VecDeque<String> = VecDeque::with_capacity(hls.segments.len() - first + 1);
    urls.extend(hls.init.clone());
    urls.extend(
        hls.segments[first..]
            .iter()
            .map(|segment| segment.url.clone()),
    );
    urls.drain(..head.len().min(urls.len()));
    let reader = SegmentReader {
        ready: head.into(),
        segments: Mutex::new(download(urls, queue.clone(), api::fetch_media).map_err(|_| ())?),
        buffer: Vec::new(),
        cursor: 0,
        queue: queue.clone(),
    };
    let stream = MediaSourceStream::new(
        Box::new(ReadOnlySource::new(reader)),
        MediaSourceStreamOptions::default(),
    );
    let mut hint = Hint::new();
    hint.with_extension(if hls.init.is_some() { "mp4" } else { "mp3" });
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|_| ())?;
    let track = format.default_track(TrackType::Audio).ok_or(())?;
    let track_id = track.id;
    let Some(CodecParameters::Audio(params)) = track.codec_params.clone() else {
        return Err(());
    };
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|_| ())?;
    let mut interleaved: Vec<f32> = Vec::new();
    let mut skip_samples: Option<usize> = None;
    let mut capacity = 0;
    while !queue.cancelled() {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(_) if queue.cancelled() => break,
            Err(_) => return Err(()),
        };
        if packet.track_id != track_id {
            continue;
        }
        let Ok(buffer) = decoder.decode(&packet) else {
            continue;
        };
        let rate = buffer.spec().rate();
        let channels = buffer.spec().channels().count() as u16;
        if rate == 0 || channels == 0 {
            continue;
        }
        if queue.format.get().is_none() {
            let _ = queue.format.set((rate, channels));
            capacity = rate as usize * channels as usize * BUFFER_SECONDS;
        }
        interleaved.clear();
        buffer.copy_to_vec_interleaved(&mut interleaved);
        let skip = skip_samples
            .get_or_insert((skip_ms * u64::from(rate) / 1000) as usize * channels as usize);
        let start = (*skip).min(interleaved.len());
        *skip -= start;
        if start < interleaved.len() && !queue.push(&interleaved[start..], capacity) {
            break;
        }
    }
    Ok(())
}

/// Downloads the segments in order, ahead of the decoder. Dropping the receiver stops it.
fn download(
    urls: VecDeque<String>,
    queue: Arc<Queue>,
    fetch: impl Fn(&str) -> Result<Vec<u8>, ApiError> + Send + 'static,
) -> io::Result<Receiver<Option<Vec<u8>>>> {
    let (sender, receiver) = mpsc::sync_channel(SEGMENTS_AHEAD);
    std::thread::Builder::new()
        .name("segments".into())
        .spawn(move || {
            for url in urls {
                let data = fetch_segment(&url, &queue, &fetch);
                let failed = data.is_none();
                if sender.send(data).is_err() || failed {
                    return;
                }
            }
        })?;
    Ok(receiver)
}

fn fetch_segment(
    url: &str,
    queue: &Queue,
    fetch: &impl Fn(&str) -> Result<Vec<u8>, ApiError>,
) -> Option<Vec<u8>> {
    for attempt in 0..FETCH_ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(RETRY_AFTER * 2u32.pow(attempt - 1));
        }
        if queue.cancelled() {
            return None;
        }
        match fetch(url) {
            Ok(data) => return Some(data),
            // An expired link stays expired; the player asks for fresh ones.
            Err(ApiError::Status(400..=428 | 430..=499) | ApiError::Format) => return None,
            Err(_) => {}
        }
    }
    None
}

struct SegmentReader {
    ready: VecDeque<Vec<u8>>,
    // The mutex is never contended: the media source only has to be `Sync`.
    segments: Mutex<Receiver<Option<Vec<u8>>>>,
    buffer: Vec<u8>,
    cursor: usize,
    queue: Arc<Queue>,
}

impl Read for SegmentReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.cursor >= self.buffer.len() {
            if self.queue.cancelled() {
                return Ok(0);
            }
            let data = match self.ready.pop_front() {
                Some(data) => data,
                None => match self
                    .segments
                    .get_mut()
                    .map_err(|_| io::Error::other("segment queue"))?
                    .recv_timeout(Duration::from_millis(100))
                {
                    Ok(data) => data.ok_or_else(|| io::Error::other("segment download failed"))?,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return Ok(0),
                },
            };
            self.buffer = data;
            self.cursor = 0;
        }
        let count = out.len().min(self.buffer.len() - self.cursor);
        out[..count].copy_from_slice(&self.buffer[self.cursor..self.cursor + count]);
        self.cursor += count;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Session;

    #[test]
    fn seek_is_visible_before_the_decoder_picks_it_up() {
        let (commands, pending) = mpsc::channel();
        let audio = Audio {
            commands,
            status: Arc::new(Mutex::new(Status {
                loaded: true,
                position_ms: 2_000,
                duration_ms: 90_000,
                ..Default::default()
            })),
            web: Default::default(),
            volume: std::cell::Cell::new(1.),
        };
        audio.seek(45_000);
        assert_eq!(audio.status().position_ms, 45_000);
        assert!(!audio.status().playing);
        assert!(matches!(pending.try_recv(), Ok(Command::Seek(45_000))));
    }

    fn urls(count: usize) -> VecDeque<String> {
        (0..count).map(|index| index.to_string()).collect()
    }

    #[test]
    fn segments_download_ahead_in_order_and_stop_with_the_reader() {
        let (seen, fetched) = mpsc::channel();
        let segments = download(urls(9), Queue::new(), move |url| {
            seen.send(url.to_owned()).unwrap();
            Ok(url.as_bytes().to_vec())
        })
        .unwrap();
        let wait = Duration::from_secs(5);
        // Nothing is read yet, so only the ones ahead and the one in hand are fetched.
        for index in 0..=SEGMENTS_AHEAD {
            assert_eq!(fetched.recv_timeout(wait).unwrap(), index.to_string());
        }
        assert!(fetched.recv_timeout(Duration::from_millis(200)).is_err());
        assert_eq!(segments.recv_timeout(wait).unwrap().unwrap(), b"0");
        assert_eq!(fetched.recv_timeout(wait).unwrap(), "3");
        assert_eq!(segments.recv_timeout(wait).unwrap().unwrap(), b"1");
        drop(segments);
        while fetched.recv_timeout(wait).is_ok() {}
        assert!(matches!(
            fetched.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn segment_retries_a_bad_network_but_not_an_expired_link() {
        for (error, expected) in [(ApiError::Network, 2), (ApiError::Status(403), 1)] {
            let calls = std::cell::Cell::new(0);
            let expired = matches!(error, ApiError::Status(_));
            let data = fetch_segment("0", &Queue::new(), &|_| {
                calls.set(calls.get() + 1);
                match (calls.get(), expired) {
                    (1, true) => Err(ApiError::Status(403)),
                    (1, false) => Err(ApiError::Network),
                    _ => Ok(vec![1]),
                }
            });
            assert_eq!(calls.get(), expected);
            assert_eq!(data.is_some(), !expired);
        }
    }

    #[test]
    #[ignore]
    fn first_seconds_decode() {
        let session = Session::new(crate::token::load());
        let library = session.library(&crate::api::Library::default()).unwrap();
        let track = library
            .shelves
            .iter()
            .flat_map(|shelf| &shelf.items)
            .find_map(|item| item.track_id)
            .unwrap();
        let hls = session.stream(track).unwrap();
        println!(
            "segments {} duration {} ms",
            hls.segments.len(),
            hls.duration_ms
        );
        let queue = Queue::new();
        let worker = queue.clone();
        let handle = std::thread::spawn(move || decode(&hls, 1, 2500, Vec::new(), &worker));
        std::thread::sleep(Duration::from_secs(4));
        let buffered = queue.samples.lock().unwrap().len();
        queue.cancel();
        let _ = handle.join();
        println!("format {:?} buffered {buffered}", queue.format.get());
        assert!(queue.format.get().is_some() && buffered > 44_100);
    }

    // A public track that SoundCloud serves only as MP3 HLS.
    #[test]
    #[ignore]
    fn mp3_only_track_decodes() {
        let hls = Session::new(None).stream(1302311629).unwrap();
        assert!(hls.init.is_none());
        let queue = Queue::new();
        let worker = queue.clone();
        let handle = std::thread::spawn(move || decode(&hls, 1, 500, Vec::new(), &worker));
        std::thread::sleep(Duration::from_secs(4));
        let buffered = queue.samples.lock().unwrap().len();
        queue.cancel();
        let _ = handle.join();
        println!("format {:?} buffered {buffered}", queue.format.get());
        assert!(queue.format.get().is_some() && buffered > 44_100);
    }

    /// Decodes about `seconds` of a track from a segment, as mono.
    fn heard(hls: &Hls, first: usize, skip_ms: u64, seconds: usize) -> (Vec<f32>, u32) {
        let queue = Queue::new();
        let worker = (hls.clone(), queue.clone());
        let handle =
            std::thread::spawn(move || decode(&worker.0, first, skip_ms, Vec::new(), &worker.1));
        let mut samples = Vec::new();
        let begun = Instant::now();
        loop {
            samples.extend(queue.samples.lock().unwrap().drain(..));
            queue.space.notify_all();
            let wanted = queue
                .format
                .get()
                .map(|&(rate, channels)| rate as usize * channels as usize * seconds);
            if wanted.is_some_and(|wanted| samples.len() >= wanted)
                || handle.is_finished()
                || begun.elapsed() > Duration::from_secs(40)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        queue.cancel();
        let _ = handle.join();
        let &(rate, channels) = queue.format.get().unwrap();
        let mono = samples
            .chunks(channels as usize)
            .map(|frame| frame.iter().sum::<f32>())
            .collect();
        (mono, rate)
    }

    /// How far the sound is from where the position says it is, when a track starts midway.
    #[test]
    #[ignore]
    fn starting_midway_keeps_the_position_exact() {
        let session = Session::new(None);
        let found = session
            .search_section("official audio", crate::api::SearchKind::Tracks, None)
            .unwrap();
        let aac = found
            .tracks
            .iter()
            .filter_map(|item| Some((item.track_id?, session.stream(item.track_id?).ok()?)))
            .filter(|(_, hls)| hls.init.is_some() && hls.segments.len() > 8)
            .take(1);
        let mp3 = session.stream(1302311629).unwrap();
        for (id, hls) in std::iter::once((1302311629, mp3)).chain(aac) {
            let (whole, rate) = heard(&hls, 0, 0, 45);
            for (first, skip_ms) in [(1, 3_000), (3, 0)] {
                let (part, _) = heard(&hls, first, skip_ms, 6);
                let at = (hls.segments[first].start_ms + skip_ms) as i64 * i64::from(rate) / 1000;
                // A second of sound, looked for half a second around its place.
                let from = rate as usize * 2;
                let probe = &part[from..from + rate as usize];
                let reach = i64::from(rate) / 2;
                let best = (-reach..=reach)
                    .filter_map(|shift| {
                        let start = usize::try_from(at + from as i64 + shift).ok()?;
                        let place = whole.get(start..start + probe.len())?;
                        let dot: f32 = probe.iter().zip(place).step_by(5).map(|(a, b)| a * b).sum();
                        let size: f32 = place.iter().step_by(5).map(|b| b * b).sum();
                        Some((dot / size.sqrt().max(1e-6), shift))
                    })
                    .max_by(|a, b| a.0.total_cmp(&b.0))
                    .unwrap();
                let off_ms = best.1 * 1000 / i64::from(rate);
                println!(
                    "track {id} aac {} segment {first}+{skip_ms}: {off_ms} ms",
                    hls.init.is_some()
                );
                assert!(off_ms.abs() <= 60);
            }
        }
    }
}
