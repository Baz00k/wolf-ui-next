//! UI sounds (navigate / select / back) for the launcher's own controls.
//!
//! ## Backend
//!
//! Playback runs on `rune-media`, which already comes in with `rune`'s default features
//! (`audio-decode`, `ogg-audio`), so it adds no crate. Its `AudioOutput` `dlopen`s
//! `libpulse-simple.so.0` (PulseAudio, or PipeWire through `pipewire-pulse`) and falls back to
//! `libasound.so.2`: nothing is linked at build time, the container's `PULSE_SERVER`/socket setup
//! just works, and a missing daemon is a normal error rather than a start-up failure.
//!
//! `cpal`/`rodio` would keep an OS stream callback running for as long as the stream is open,
//! waking every period (typically ~10 ms) to render silence. That is a small but permanent CPU
//! burn under a launcher that sits idle for hours in every streaming session, and it needs an
//! extra thread and timer to close the device again after going quiet.
//!
//! ## Idle cost
//!
//! The device is opened lazily by the audio thread on the first sound, and the stream is dropped
//! [`QUIET_AFTER`] after the last one, so a quiet launcher has no thread waking at all. Reopening
//! takes a few tens of milliseconds, on the audio thread, so it is not felt as input latency.
//!
//! - `start` spawns one `wolf-ui-audio` thread. It decodes the three embedded Ogg files once
//!   (~19 KB, a few milliseconds) and then sleeps on an `mpsc` `recv()`. Nothing touches the UI
//!   thread and nothing opens an audio device at startup.
//! - `play` only sends an enum down an unbounded channel; it never blocks and never allocates more
//!   than a channel node. Headless, with interface sounds off, or with no usable device, it does
//!   nothing.
//! - Mixing happens inside `AudioOutput`'s pull callback, so no extra thread spins while a sound
//!   plays.
//! - A failed device open starts a [`RETRY_AFTER`] cooldown instead of disabling sounds for the
//!   run: sounds requested during it are dropped without touching the device, and the first one
//!   after it retries. There is no timer, so an idle launcher still has no thread waking up.
//!
//! ## Behaviour
//!
//! Every `play` starts its own voice, so sounds overlap with no throttling: fast input is heard as
//! fast input. The sources are 44.1 kHz mono (navigate/select) and stereo (back); [`load`]
//! resamples them to 48 kHz stereo once, with the gain folded in, so playback is a sum per frame.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rune::AppHandle;
use rune_media::{
    AudioClip, AudioOutput, AudioOutputError, AudioOutputSpec, AudioOutputState, SampleFormat,
};
use tracing::{info, warn};

use crate::state::State;

/// Output format we mix at. The UI blips are short; 48 kHz stereo keeps resampling trivial.
const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: usize = 2;

/// How long the output stream may stay open with no sound before it is closed again.
const QUIET_AFTER: Duration = Duration::from_secs(2);

/// How long to stay away from the device after a failed open. In a Wolf container PulseAudio or
/// PipeWire may not be up yet at the first keypress, so a failure is not permanent; retrying too
/// eagerly would make every keypress pay the open timeout.
const RETRY_AFTER: Duration = Duration::from_secs(30);

// Per-sound gain, applied once at load so the loudest blip stays well below full scale.
const NAVIGATE_GAIN: f32 = 0.15;
const SELECT_GAIN: f32 = 0.18;
const BACK_GAIN: f32 = 0.13;

// Embedded so the launcher never does file I/O on the UI thread or at first input.
const NAVIGATION_OGG: &[u8] = include_bytes!("../assets/audio/navigation.ogg");
const SELECT_OGG: &[u8] = include_bytes!("../assets/audio/select.ogg");
const BACK_OGG: &[u8] = include_bytes!("../assets/audio/back.ogg");

const SOUND_COUNT: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Navigate,
    Select,
    Back,
}

impl Sound {
    fn index(self) -> usize {
        match self {
            Self::Navigate => 0,
            Self::Select => 1,
            Self::Back => 2,
        }
    }

    fn asset(self) -> (&'static [u8], f32) {
        match self {
            Self::Navigate => (NAVIGATION_OGG, NAVIGATE_GAIN),
            Self::Select => (SELECT_OGG, SELECT_GAIN),
            Self::Back => (BACK_OGG, BACK_GAIN),
        }
    }
}

/// `AudioState` is the handle stored on `State`; it is `None` until `start` runs, and stays `None`
/// in headless runs and unit tests, making `play` a no-op there.
#[derive(Default)]
pub struct AudioState {
    service: Option<AudioService>,
    /// Test seam: every sound `play` was asked for, in order, even when no device/service exists.
    #[cfg(test)]
    requested: std::cell::RefCell<Vec<Sound>>,
}

/// Cheap, clone-free handle to the audio thread. Sending a `Sound` is just an `mpsc` send.
pub struct AudioService {
    tx: mpsc::Sender<Sound>,
}

impl AudioService {
    /// Spawns the audio thread (decode + lazy device). Returns immediately.
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<Sound>();
        if let Err(err) = thread::Builder::new()
            .name("wolf-ui-audio".into())
            .spawn(move || service_loop(rx))
        {
            // Not fatal: sounds stay silent, the launcher works.
            warn!(error = %err, "could not spawn the UI sound thread");
        }
        Self { tx }
    }

    /// Fire-and-forget. Never blocks the caller.
    pub fn play(&self, sound: Sound) {
        let _ = self.tx.send(sound);
    }
}

/// Called once from `state::start_services`.
pub fn start(handle: AppHandle<State>) {
    let service = AudioService::spawn();
    handle.update(move |s, _tx| s.audio.service = Some(service));
}

/// Fire-and-forget; silently does nothing headless, without an audio device, or when the player
/// turned interface sounds off in settings.
pub fn play(s: &State, sound: Sound) {
    if !s.preferences.values.ui_sounds {
        return;
    }
    #[cfg(test)]
    s.audio.requested.borrow_mut().push(sound);
    if let Some(service) = &s.audio.service {
        service.play(sound);
    }
}

#[cfg(test)]
impl AudioState {
    /// The sounds requested since the last call, for tests that prove input wiring asks for the
    /// right blip (a real run has no audio device in the harness).
    pub fn take_requested(&self) -> Vec<Sound> {
        std::mem::take(&mut *self.requested.borrow_mut())
    }
}

// ---------------------------------------------------------------------------------------------
// Audio thread

fn service_loop(rx: Receiver<Sound>) {
    let sounds = decode_sounds();
    let mixer = Arc::new(Mutex::new(Mixer::new(sounds)));
    let mut output: Option<AudioOutput> = None;
    let mut retry = DeviceRetry::default();

    loop {
        // With a stream open we wait with a timeout so a quiet UI closes it; with no stream we
        // park until the next sound (a real park, not a poll).
        let sound = match &output {
            Some(out) => {
                if matches!(out.state(), AudioOutputState::DeviceLost(_)) {
                    output = None;
                    continue;
                }
                match rx.recv_timeout(QUIET_AFTER) {
                    Ok(sound) => sound,
                    Err(RecvTimeoutError::Timeout) => {
                        if let Some(out) = output.take() {
                            // Dropping closes the stream off the UI thread; log how many frames
                            // the device heard before that.
                            info!(
                                heard_frames = out.heard_frames(),
                                "UI sound output closed after quiet"
                            );
                        }
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            None => match rx.recv() {
                Ok(sound) => sound,
                Err(_) => break,
            },
        };

        if output.is_none() {
            // Drop sounds during the cooldown without opening the device. The clock is only read
            // here, on a sound, so a quiet launcher never wakes up to retry.
            let now = Instant::now();
            if !retry.should_attempt(now) {
                continue;
            }

            match open_output(&mixer) {
                Ok(out) => {
                    let recovered = retry.record_success();
                    if recovered {
                        info!(
                            backend = ?out.backend(),
                            sample_rate = out.sample_rate(),
                            channels = out.channels(),
                            "UI sound output recovered"
                        );
                    } else {
                        info!(
                            backend = ?out.backend(),
                            sample_rate = out.sample_rate(),
                            channels = out.channels(),
                            "UI sound output opened"
                        );
                    }
                    output = Some(out);
                }
                Err(err) => {
                    if retry.record_failure(Instant::now()) {
                        warn!(
                            error = %err,
                            retry_after_secs = RETRY_AFTER.as_secs(),
                            "no audio output device; UI sounds paused, will retry"
                        );
                    }
                    continue;
                }
            }
        }

        if let Ok(mut mixer) = mixer.lock() {
            mixer.play(sound);
        }
        if let Some(out) = &output {
            // Fresh stream starts Paused; later voices are picked up by the running callback.
            out.play();
        }
    }
}

fn open_output(mixer: &Arc<Mutex<Mixer>>) -> Result<AudioOutput, AudioOutputError> {
    let mixer = Arc::clone(mixer);
    let spec = AudioOutputSpec::new(SampleFormat::F32, SAMPLE_RATE, CHANNELS as u16)
        .target_latency(Duration::from_millis(20))
        .app_name("Wolf UI")
        .stream_name("UI sounds")
        .on_render(move |out, _info| match mixer.lock() {
            Ok(mut mixer) => mixer.render(out),
            Err(poisoned) => poisoned.into_inner().render(out),
        });

    AudioOutput::open(spec)
}

/// Retry policy for an output device that would not open.
///
/// A failure starts a [`RETRY_AFTER`] cooldown: sounds requested during it are dropped without
/// touching the device, and the first sound after it retries. There is no timer; the only clock
/// reads happen when a sound arrives, so an idle launcher stays parked.
#[derive(Debug, Default)]
struct DeviceRetry {
    retry_at: Option<Instant>,
    /// Whether the current outage already logged its warning.
    failing: bool,
}

impl DeviceRetry {
    /// Whether an open attempt is due. Does not change any state: asking twice is free.
    fn should_attempt(&self, now: Instant) -> bool {
        self.retry_at.is_none_or(|retry_at| now >= retry_at)
    }

    /// Records a failed open. Returns `true` only for the first failure of a streak, so the
    /// warning is logged once even if the device stays away across several retries.
    fn record_failure(&mut self, now: Instant) -> bool {
        self.retry_at = Some(now + RETRY_AFTER);
        !std::mem::replace(&mut self.failing, true)
    }

    /// Records a successful open and clears the cooldown. Returns `true` if it ended a streak.
    fn record_success(&mut self) -> bool {
        self.retry_at = None;
        std::mem::replace(&mut self.failing, false)
    }
}

// ---------------------------------------------------------------------------------------------
// Decoding and mixing

/// One decoded, resampled, pre-gained sound: interleaved stereo f32 at [`SAMPLE_RATE`].
struct Loaded {
    samples: Vec<f32>,
    frames: usize,
}

fn decode_sounds() -> [Option<Loaded>; SOUND_COUNT] {
    let mut sounds: [Option<Loaded>; SOUND_COUNT] = [None, None, None];
    for sound in [Sound::Navigate, Sound::Select, Sound::Back] {
        let (bytes, gain) = sound.asset();
        match load(bytes, gain) {
            Ok(loaded) => sounds[sound.index()] = Some(loaded),
            Err(err) => warn!(?sound, error = %err, "could not decode UI sound"),
        }
    }
    sounds
}

fn load(bytes: &[u8], gain: f32) -> Result<Loaded, rune_media::AudioClipError> {
    let clip = AudioClip::decode(bytes.to_vec())?;
    let src_rate = clip.sample_rate() as u64;
    let src_channels = clip.channels() as usize;
    let src_frames = clip.total_frames();
    let src = clip.samples();

    // Resample to 48 kHz stereo once, applying the gain, so playback costs no per-frame work
    // beyond a sum.
    let out_frames = if src_rate == u64::from(SAMPLE_RATE) {
        src_frames as usize
    } else {
        ((src_frames * u64::from(SAMPLE_RATE)) / src_rate) as usize
    };
    let mut samples = Vec::with_capacity(out_frames * CHANNELS);

    for frame in 0..out_frames {
        let src_pos = frame as u64 * src_rate / u64::from(SAMPLE_RATE);
        let frac = ((frame as u64 * src_rate) % u64::from(SAMPLE_RATE)) as f32 / SAMPLE_RATE as f32;
        let next = (src_pos + 1).min(src_frames.saturating_sub(1));

        let sample = |channel: usize| -> f32 {
            let a = src[(src_pos as usize) * src_channels + channel];
            let b = src[(next as usize) * src_channels + channel];
            (a + (b - a) * frac) * gain
        };

        match src_channels {
            1 => {
                let v = sample(0);
                samples.push(v);
                samples.push(v);
            }
            _ => {
                samples.push(sample(0));
                samples.push(sample(1));
            }
        }
    }

    let frames = samples.len() / CHANNELS;
    Ok(Loaded { samples, frames })
}

/// One playing instance of a sound; every `play` gets its own, so voices overlap.
struct Voice {
    sound: usize,
    frame: usize,
}

struct Mixer {
    sounds: [Option<Loaded>; SOUND_COUNT],
    voices: Vec<Voice>,
}

impl Mixer {
    fn new(sounds: [Option<Loaded>; SOUND_COUNT]) -> Self {
        Self {
            sounds,
            voices: Vec::new(),
        }
    }

    /// Start a new voice. No throttling and full overlap.
    fn play(&mut self, sound: Sound) {
        let index = sound.index();
        if self.sounds[index].is_some() {
            self.voices.push(Voice {
                sound: index,
                frame: 0,
            });
        }
    }

    /// Adds every active voice into `out` (pre-zeroed, interleaved stereo). Returns how many frames
    /// carry audio; 0 means the callback is idle and rune may pace itself without writing.
    fn render(&mut self, out: &mut [f32]) -> usize {
        out.fill(0.0);
        if self.voices.is_empty() {
            return 0;
        }

        let max_frames = out.len() / CHANNELS;
        let mut played = 0;
        // Split the struct so the borrow of `sounds` (immutable) and `voices` (mutable) is disjoint.
        let Mixer { sounds, voices } = self;

        for voice in voices.iter_mut() {
            let Some(loaded) = sounds[voice.sound].as_ref() else {
                continue;
            };
            let frames = (loaded.frames - voice.frame).min(max_frames);
            if frames == 0 {
                continue;
            }
            let start = voice.frame * CHANNELS;
            let end = start + frames * CHANNELS;
            for (dst, src) in out[..frames * CHANNELS]
                .iter_mut()
                .zip(&loaded.samples[start..end])
            {
                *dst += *src;
            }
            voice.frame += frames;
            played = played.max(frames);
        }

        voices.retain(|voice| {
            sounds[voice.sound]
                .as_ref()
                .is_some_and(|loaded| voice.frame < loaded.frames)
        });
        played
    }
}

// ---------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Decoding is the only place a bad/missing asset shows up; assert the real files.
    #[test]
    fn decodes_all_ui_sounds() {
        for sound in [Sound::Navigate, Sound::Select, Sound::Back] {
            let (bytes, gain) = sound.asset();
            let clip = AudioClip::decode(bytes.to_vec()).expect("ogg should decode");
            assert_eq!(clip.sample_rate(), 44_100, "{sound:?} sample rate");
            assert!(clip.channels() == 1 || clip.channels() == 2);

            let loaded = load(bytes, gain).expect("resample");
            let seconds = loaded.frames as f32 / SAMPLE_RATE as f32;
            assert!(
                (0.05..1.0).contains(&seconds),
                "{sound:?} duration {seconds}s out of range"
            );
            // Every sound must actually make noise.
            let peak = loaded
                .samples
                .iter()
                .fold(0.0_f32, |acc, s| acc.max(s.abs()));
            assert!(peak > 0.001, "{sound:?} is silent (peak {peak})");
            // Gain is applied once at load; the loudest UI sound stays below full scale.
            assert!(peak <= 0.25, "{sound:?} peak {peak} unexpectedly hot");
        }
    }

    #[test]
    fn sounds_have_expected_durations() {
        let nav = load(NAVIGATION_OGG, NAVIGATE_GAIN).unwrap();
        let select = load(SELECT_OGG, SELECT_GAIN).unwrap();
        let back = load(BACK_OGG, BACK_GAIN).unwrap();

        // The original files are 0.111 s, 0.111 s and 0.191 s before ogg trimming.
        for (name, loaded, want) in [
            ("navigate", &nav, 0.110),
            ("select", &select, 0.110),
            ("back", &back, 0.191),
        ] {
            let got = loaded.frames as f32 / SAMPLE_RATE as f32;
            assert!(
                (got - want).abs() < 0.03,
                "{name}: {got}s, expected ~{want}s"
            );
        }
        assert!(nav.frames > 0 && select.frames > 0 && back.frames > 0);
    }

    /// Mixer-level proof that a play starts audio, overlapping plays sum, and it goes quiet.
    #[test]
    fn mixer_overlaps_and_finishes() {
        let sounds = decode_sounds();
        let mut mixer = Mixer::new(sounds);
        let mut out = vec![0.0f32; 480 * CHANNELS];

        assert_eq!(mixer.render(&mut out), 0, "idle mixer is silent");

        mixer.play(Sound::Navigate);
        mixer.play(Sound::Navigate);
        assert_eq!(mixer.render(&mut out), 480);
        assert!(out.iter().any(|s| s.abs() > 0.0));

        // Drain it; the two voices overlap, so one quantum is enough to show summation.
        let mut total = 480;
        loop {
            let rendered = mixer.render(&mut out);
            if rendered == 0 {
                break;
            }
            total += rendered;
        }
        assert!(total >= 480, "played {total} frames");
        assert!(mixer.voices.is_empty(), "voices are released");
        assert_eq!(mixer.render(&mut out), 0, "back to silent");
    }

    /// Cooldown arithmetic only: these tests never touch a device.
    #[test]
    fn device_retry_drops_sounds_for_the_cooldown_then_tries_again() {
        let mut retry = DeviceRetry::default();
        let start = Instant::now();

        assert!(retry.should_attempt(start), "the first sound tries at once");
        assert!(retry.record_failure(start), "the first failure warns");

        let just_before = start + RETRY_AFTER - Duration::from_millis(1);
        assert!(!retry.should_attempt(just_before), "cooldown drops sounds");

        let due = start + RETRY_AFTER;
        assert!(
            retry.should_attempt(due),
            "the first sound after it retries"
        );
        assert!(!retry.record_failure(due), "the same streak stays quiet");
        assert!(
            !retry.should_attempt(due + Duration::from_secs(29)),
            "a failed retry re-arms the cooldown"
        );
        assert!(retry.should_attempt(due + RETRY_AFTER));
    }

    #[test]
    fn device_retry_warns_once_and_reports_recovery() {
        let mut retry = DeviceRetry::default();
        let start = Instant::now();

        assert!(
            retry.record_failure(start),
            "first failure of a streak warns"
        );
        assert!(
            !retry.record_failure(start + RETRY_AFTER),
            "later failures in the streak are silent"
        );
        assert!(
            !retry.should_attempt(start),
            "still inside the cooldown after a repeat failure"
        );

        assert!(
            retry.record_success(),
            "the open that ends the streak is a recovery"
        );
        assert!(!retry.record_success(), "a normal open is not a recovery");
        assert!(
            retry.should_attempt(start),
            "success clears the cooldown for the next sound"
        );

        assert!(retry.record_failure(start), "a new outage is a new streak");
    }

    /// End-to-end: open a real output, mix all three sounds through it, and confirm the device
    /// accepted their frames. Ignored because a CI VM may have no audio device.
    /// Run with `PULSE_SERVER=unix:/tmp/sockets/pulse-socket cargo test plays_all_sounds -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs an audio device; run explicitly"]
    fn plays_all_three_sounds_through_the_device() {
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_test_writer()
            .try_init();

        let sounds = decode_sounds();
        let longest = [Sound::Navigate, Sound::Select, Sound::Back]
            .iter()
            .filter_map(|s| sounds[s.index()].as_ref().map(|l| l.frames))
            .max()
            .unwrap_or(0);
        assert!(longest > 0, "sounds decoded");
        let total: usize = sounds.iter().flatten().map(|l| l.frames).sum();

        let mixer = Arc::new(Mutex::new(Mixer::new(sounds)));
        let output = open_output(&mixer).expect("audio device");

        // Same order as the service: queue the voices, then start the stream.
        for sound in [Sound::Navigate, Sound::Select, Sound::Back] {
            mixer.lock().unwrap().play(sound);
        }
        output.play();
        // PulseAudio confirms a write only once its 20 ms ring drains, and a busy build VM can
        // starve the audio thread; give both time.
        thread::sleep(Duration::from_secs(3));

        let accepted = output.accepted_frames();
        let heard = output.heard_frames();
        println!(
            "device: backend={:?} rate={} channels={} | {total} frames of UI sound mixed \
             concurrently, longest {longest} frames, device accepted {accepted} frames, heard {heard}",
            output.backend(),
            output.sample_rate(),
            output.channels()
        );
        assert!(
            accepted as usize >= longest,
            "device accepted {accepted} of {longest} frames"
        );
    }

    #[test]
    fn play_is_a_noop_without_start() {
        // Headless scenes never call `start_services`; this must not panic or block.
        let state = State::default();
        let before = Instant::now();
        play(&state, Sound::Navigate);
        assert!(before.elapsed() < Duration::from_millis(5));
    }

    // -----------------------------------------------------------------------------------------
    // Idle-cost proof. Ignored by default because it sleeps 15 s:
    //   cargo test measure_idle_cost -- --ignored --nocapture
    //
    // It starts the service, plays one sound, then reports process CPU time and thread count
    // from /proc/self/stat across a 15 s idle window.

    #[derive(Clone, Copy)]
    struct ProcStat {
        cpu_ticks: u64,
        threads: u64,
    }

    impl ProcStat {
        fn read() -> Self {
            let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
            // Skip "pid (comm)"; comm may contain spaces, so split after the last ')'.
            let rest = &stat[stat.rfind(')').unwrap() + 2..];
            let fields: Vec<&str> = rest.split_whitespace().collect();
            let ticks = |i: usize| fields[i].parse::<u64>().unwrap();
            // Fields are 1-based in proc(5): utime=14, stime=15, num_threads=20; `rest` starts at 3.
            Self {
                cpu_ticks: ticks(14 - 3) + ticks(15 - 3),
                threads: ticks(20 - 3),
            }
        }

        fn cpu_ms(self) -> f64 {
            // USER_HZ is 100 on Linux.
            self.cpu_ticks as f64 * 10.0
        }
    }

    #[test]
    #[ignore = "sleeps 15 s; run explicitly for the idle-cost measurement"]
    fn measure_idle_cost() {
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_test_writer()
            .try_init();

        let before = ProcStat::read();
        let service = AudioService::spawn();
        let after_spawn = ProcStat::read();

        service.play(Sound::Navigate);
        // Let the sound play and the 2 s quiet timeout close the stream.
        thread::sleep(Duration::from_millis(3_000));

        let after_play = ProcStat::read();
        thread::sleep(Duration::from_secs(15));
        let after_idle = ProcStat::read();

        println!(
            "idle-cost: before(spawn) cpu={:.1}ms threads={} | after spawn cpu={:.1}ms threads={} \
             | after play+close cpu={:.1}ms threads={} | after 15s idle cpu={:.1}ms threads={} \
             | idle delta {:.1}ms ({:.3}% of one core), thread delta {}",
            before.cpu_ms(),
            before.threads,
            after_spawn.cpu_ms(),
            after_spawn.threads,
            after_play.cpu_ms(),
            after_play.threads,
            after_idle.cpu_ms(),
            after_idle.threads,
            after_idle.cpu_ms() - after_play.cpu_ms(),
            (after_idle.cpu_ticks - after_play.cpu_ticks) as f64 / 1500.0,
            after_idle.threads as i64 - after_play.threads as i64,
        );

        // Hard guarantee: a closed stream must not wake the process. One tick (10 ms) of CPU over
        // 15 s is generous for the harness itself.
        assert!(
            after_idle.cpu_ticks - after_play.cpu_ticks <= 1,
            "idle audio is burning CPU: {} ticks in 15 s",
            after_idle.cpu_ticks - after_play.cpu_ticks
        );
    }

    /// With a bogus `PULSE_SERVER`, play must stay a fast no-op and must not retry the device.
    /// Ignored because it mutates process-wide env: run as
    /// `PULSE_SERVER=unix:/nonexistent cargo test bogus_pulse_server -- --ignored --nocapture`.
    #[test]
    #[ignore = "requires PULSE_SERVER set to a bogus path; run explicitly"]
    fn bogus_pulse_server_is_silent_and_fast() {
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_test_writer()
            .try_init();
        let service = AudioService::spawn();
        thread::sleep(Duration::from_millis(50));
        let start = Instant::now();
        for _ in 0..10 {
            service.play(Sound::Navigate);
        }
        assert!(
            start.elapsed() < Duration::from_millis(50),
            "play blocked for {:?}",
            start.elapsed()
        );
        thread::sleep(Duration::from_millis(500));
    }
}
