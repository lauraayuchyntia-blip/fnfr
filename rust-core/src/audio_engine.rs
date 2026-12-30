use std::ffi::CString;
use std::fs::File;
use std::io::BufReader;
use std::os::raw::{c_char, c_int};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use lewton::inside_ogg::OggStreamReader;

#[cfg(target_os = "android")]
use oboe::{
    AudioOutputCallback, AudioOutputStream, AudioOutputStreamSafe, AudioStream, AudioStreamAsync,
    AudioStreamBase, AudioStreamBuilder, ContentType, DataCallbackResult, Output, PerformanceMode,
    SampleRateConversionQuality, SharingMode, Stereo, Usage,
};

// ---------------------------------------------------------------------------
// Android logcat helper
// ---------------------------------------------------------------------------
const ANDROID_LOG_INFO: c_int = 4;
const ANDROID_LOG_ERROR: c_int = 6;

#[link(name = "log")]
extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

fn log_msg(prio: c_int, msg: &str) {
    if let (Ok(tag), Ok(text)) = (CString::new("fnf_audio"), CString::new(msg)) {
        unsafe {
            __android_log_write(prio, tag.as_ptr(), text.as_ptr());
        }
    }
}

fn log_info(msg: &str) {
    log_msg(ANDROID_LOG_INFO, msg);
}

fn log_error(msg: &str) {
    log_msg(ANDROID_LOG_ERROR, msg);
}

// ---------------------------------------------------------------------------
// Decoded PCM Track (stereo interleaved f32 in [-1.0, 1.0])
// ---------------------------------------------------------------------------
struct DecodedTrack {
    samples: Vec<(f32, f32)>,
    sample_rate: u32,
}

impl DecodedTrack {
    fn total_frames(&self) -> usize {
        self.samples.len()
    }

    fn from_ogg_file(path: &Path) -> Result<Self, String> {
        if let Ok(file) = File::open(path) {
            return Self::from_ogg_reader(BufReader::new(file), &path.display().to_string());
        }
        let rel = path.to_string_lossy();
        if let Some(bytes) = crate::asset_loader::read_aasset_bytes(&rel) {
            return Self::from_ogg_reader(std::io::Cursor::new(bytes), &rel);
        }
        Err(format!("File audio '{}' tidak ditemukan di disk maupun APK/Split-APK", path.display()))
    }

    fn from_ogg_reader<R: std::io::Read + std::io::Seek>(src: R, label: &str) -> Result<Self, String> {
        let mut reader = OggStreamReader::new(src)
            .map_err(|e| format!("Gagal membaca header OGG '{}': {}", label, e))?;

        let sample_rate = reader.ident_hdr.audio_sample_rate;
        let channels = reader.ident_hdr.audio_channels as usize;
        if channels == 0 || sample_rate == 0 {
            return Err(format!("Metadata OGG tidak valid: {}", label));
        }

        let mut samples = Vec::new();
        while let Some(packet) = reader
            .read_dec_packet_itl()
            .map_err(|e| format!("Gagal decode paket OGG '{}': {}", label, e))?
        {
            if channels == 1 {
                for &s in &packet {
                    let v = (s as f32) / 32768.0;
                    samples.push((v, v));
                }
            } else {
                for chunk in packet.chunks_exact(channels) {
                    let left = (chunk[0] as f32) / 32768.0;
                    let right = (chunk[1] as f32) / 32768.0;
                    samples.push((left, right));
                }
            }
        }

        log_info(&format!(
            "Decoded OGG '{}' ({} Hz, {} ch, {} frames)",
            label,
            sample_rate,
            channels,
            samples.len()
        ));

        Ok(Self {
            samples,
            sample_rate,
        })
    }

    /// Resample linear ringan jika sample rate track berbeda dengan output stream.
    fn resample_to(&self, target_rate: u32) -> Self {
        if self.sample_rate == target_rate || self.samples.is_empty() {
            return Self {
                samples: self.samples.clone(),
                sample_rate: target_rate,
            };
        }

        let ratio = (self.sample_rate as f64) / (target_rate as f64);
        let new_len = ((self.samples.len() as f64) / ratio).round().max(1.0) as usize;
        let mut out = Vec::with_capacity(new_len);

        for i in 0..new_len {
            let src_pos = (i as f64) * ratio;
            let idx0 = (src_pos.floor() as usize).min(self.samples.len() - 1);
            let idx1 = (idx0 + 1).min(self.samples.len() - 1);
            let frac = (src_pos - idx0 as f64) as f32;

            let (l0, r0) = self.samples[idx0];
            let (l1, r1) = self.samples[idx1];
            out.push((l0 + (l1 - l0) * frac, r0 + (r1 - r0) * frac));
        }

        Self {
            samples: out,
            sample_rate: target_rate,
        }
    }
}

// ---------------------------------------------------------------------------
// Shared lock-free state antara audio callback thread & conductor/UI thread
// ---------------------------------------------------------------------------
struct SharedPlaybackState {
    inst: Arc<DecodedTrack>,
    voices: Option<Arc<DecodedTrack>>,
    sample_rate: AtomicU32,
    /// Jumlah frame stereo yang telah diputar (acuan utama conductor tanpa drift).
    played_frames: AtomicU64,
    paused: AtomicBool,
    finished: AtomicBool,
    inst_volume_bits: AtomicU32,
    voices_volume_bits: AtomicU32,
    total_frames: usize,
}

impl SharedPlaybackState {
    fn new(inst: Arc<DecodedTrack>, voices: Option<Arc<DecodedTrack>>, sample_rate: u32) -> Self {
        let total_frames = inst
            .total_frames()
            .max(voices.as_ref().map(|v| v.total_frames()).unwrap_or(0));

        Self {
            inst,
            voices,
            sample_rate: AtomicU32::new(sample_rate.max(1)),
            played_frames: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            inst_volume_bits: AtomicU32::new(1.0f32.to_bits()),
            voices_volume_bits: AtomicU32::new(1.0f32.to_bits()),
            total_frames,
        }
    }

    #[inline]
    fn get_inst_volume(&self) -> f32 {
        f32::from_bits(self.inst_volume_bits.load(Ordering::Relaxed))
    }

    #[inline]
    fn get_voices_volume(&self) -> f32 {
        f32::from_bits(self.voices_volume_bits.load(Ordering::Relaxed))
    }

    #[inline]
    fn position_ms(&self) -> f64 {
        let frames = self.played_frames.load(Ordering::Acquire) as f64;
        let sr = self.sample_rate.load(Ordering::Relaxed).max(1) as f64;
        (frames * 1000.0) / sr
    }
}

// ---------------------------------------------------------------------------
// Single-callback Dual-Track Mixer (Inst.ogg + Voices.ogg = 0 sample drift)
// ---------------------------------------------------------------------------
#[cfg(target_os = "android")]
struct DualTrackMixer {
    state: Arc<SharedPlaybackState>,
    local_cursor: usize,
}

#[cfg(target_os = "android")]
impl AudioOutputCallback for DualTrackMixer {
    type FrameType = (f32, Stereo);

    fn on_audio_ready(
        &mut self,
        _audio_stream: &mut dyn AudioOutputStreamSafe,
        frames: &mut [(f32, f32)],
    ) -> DataCallbackResult {
        if self.state.paused.load(Ordering::Acquire) || self.state.finished.load(Ordering::Acquire) {
            for frame in frames.iter_mut() {
                *frame = (0.0, 0.0);
            }
            return DataCallbackResult::Continue;
        }

        let inst_vol = self.state.get_inst_volume();
        let voices_vol = self.state.get_voices_volume();
        let inst_samples = &self.state.inst.samples;
        let voices_samples = self.state.voices.as_ref().map(|v| v.samples.as_slice());

        let mut advanced = 0u64;
        for frame in frames.iter_mut() {
            if self.local_cursor >= self.state.total_frames {
                *frame = (0.0, 0.0);
                self.state.finished.store(true, Ordering::Release);
                continue;
            }

            let (il, ir) = inst_samples
                .get(self.local_cursor)
                .copied()
                .unwrap_or((0.0, 0.0));
            let (vl, vr) = voices_samples
                .and_then(|s| s.get(self.local_cursor).copied())
                .unwrap_or((0.0, 0.0));

            let mixed_l = (il * inst_vol + vl * voices_vol).clamp(-1.0, 1.0);
            let mixed_r = (ir * inst_vol + vr * voices_vol).clamp(-1.0, 1.0);
            *frame = (mixed_l, mixed_r);

            self.local_cursor += 1;
            advanced += 1;
        }

        if advanced > 0 {
            self.state
                .played_frames
                .fetch_add(advanced, Ordering::Release);
        }

        DataCallbackResult::Continue
    }
}

// ---------------------------------------------------------------------------
// Public AudioEngine API
// ---------------------------------------------------------------------------
pub struct AudioEngine {
    shared: Option<Arc<SharedPlaybackState>>,
    #[cfg(target_os = "android")]
    stream: Option<AudioStreamAsync<Output, DualTrackMixer>>,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEngine {
    pub fn new() -> Self {
        Self {
            shared: None,
            #[cfg(target_os = "android")]
            stream: None,
        }
    }

    /// Muat & putar `Inst.ogg` dan (opsional) `Voices.ogg` secara sinkron.
    /// Keduanya di-mix dalam satu audio callback agar tidak pernah terjadi drift.
    pub fn play_song(
        &mut self,
        inst_path: &Path,
        voices_path: Option<&Path>,
    ) -> Result<(), String> {
        self.stop();

        let inst_raw = DecodedTrack::from_ogg_file(inst_path)?;
        let target_rate = inst_raw.sample_rate;

        let voices_raw = match voices_path {
            Some(p) if p.is_file() || crate::asset_loader::has_aasset(&p.to_string_lossy()) => Some(DecodedTrack::from_ogg_file(p)?),
            Some(p) => {
                log_info(&format!(
                    "Voices.ogg tidak ditemukan di '{}', lanjut hanya Inst.ogg",
                    p.display()
                ));
                None
            }
            None => None,
        };

        let inst = Arc::new(inst_raw);
        let voices = voices_raw.map(|v| {
            if v.sample_rate != target_rate {
                Arc::new(v.resample_to(target_rate))
            } else {
                Arc::new(v)
            }
        });

        let shared = Arc::new(SharedPlaybackState::new(
            Arc::clone(&inst),
            voices.as_ref().map(Arc::clone),
            target_rate,
        ));

        #[cfg(target_os = "android")]
        {
            let mixer = DualTrackMixer {
                state: Arc::clone(&shared),
                local_cursor: 0,
            };

            let mut stream = AudioStreamBuilder::default()
                .set_output()
                .set_stereo()
                .set_format::<f32>()
                .set_sample_rate(target_rate as i32)
                .set_sample_rate_conversion_quality(SampleRateConversionQuality::Medium)
                .set_sharing_mode(SharingMode::Shared)
                .set_performance_mode(PerformanceMode::LowLatency)
                .set_usage(Usage::Game)
                .set_content_type(ContentType::Music)
                .set_callback(mixer)
                .open_stream()
                .map_err(|e| {
                    let msg = format!("Gagal membuka stream audio Oboe: {:?}", e);
                    log_error(&msg);
                    msg
                })?;

            // Jika hardware membuka stream pada sample rate berbeda (mis. 48 kHz),
            // perbarui sample_rate acuan agar get_song_position_ms() tetap presisi.
            let actual_rate = stream.get_sample_rate();
            if actual_rate > 0 {
                shared
                    .sample_rate
                    .store(actual_rate as u32, Ordering::Release);
            }

            stream.start().map_err(|e| {
                let msg = format!("Gagal memulai stream audio Oboe: {:?}", e);
                log_error(&msg);
                msg
            })?;

            log_info(&format!(
                "Playing song synced (target={} Hz, actual={} Hz, total_frames={})",
                target_rate, actual_rate, shared.total_frames
            ));

            self.stream = Some(stream);
        }

        self.shared = Some(shared);
        Ok(())
    }

    /// Jeda audio tanpa menghapus posisi sample di RAM.
    pub fn pause(&mut self) {
        if let Some(shared) = &self.shared {
            shared.paused.store(true, Ordering::Release);
        }
        #[cfg(target_os = "android")]
        if let Some(stream) = self.stream.as_mut() {
            let _ = stream.pause();
        }
        log_info(&format!(
            "Audio paused at {:.2} ms",
            self.get_song_position_ms()
        ));
    }

    /// Lanjutkan audio tepat dari sample terakhir.
    pub fn resume(&mut self) {
        if let Some(shared) = &self.shared {
            if shared.finished.load(Ordering::Acquire) {
                return;
            }
            shared.paused.store(false, Ordering::Release);
        }
        #[cfg(target_os = "android")]
        if let Some(stream) = self.stream.as_mut() {
            let _ = stream.start();
        }
        log_info(&format!(
            "Audio resumed at {:.2} ms",
            self.get_song_position_ms()
        ));
    }

    /// Hentikan dan tutup stream audio aktif.
    pub fn stop(&mut self) {
        #[cfg(target_os = "android")]
        if let Some(mut stream) = self.stream.take() {
            let _ = stream.stop();
            let _ = stream.close();
        }
        self.shared = None;
    }

    /// Acuan utama (conductor) untuk kecepatan jatuhnya panah dalam milidetik.
    pub fn get_song_position_ms(&self) -> f64 {
        self.shared.as_ref().map(|s| s.position_ms()).unwrap_or(0.0)
    }

    #[allow(dead_code)]
    pub fn set_inst_volume(&self, volume: f32) {
        if let Some(shared) = &self.shared {
            shared
                .inst_volume_bits
                .store(volume.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
        }
    }

    #[allow(dead_code)]
    pub fn set_voices_volume(&self, volume: f32) {
        if let Some(shared) = &self.shared {
            shared
                .voices_volume_bits
                .store(volume.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
        }
    }
}
