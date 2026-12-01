use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use rubato::{FastFixedIn, PolynomialDegree, Resampler};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use wasapi::{
    get_default_device, AudioClient, Device, DeviceCollection, Direction, SampleType, StreamMode,
    WaveFormat,
};
use windows::core::{GUID, HRESULT, IUnknown, Interface, PCWSTR};
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, ERole, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

use crate::volume_sync::PrimaryVolumeWatcher;

/// Internal capture sample rate used by the loopback stream before Mirror resampling.
pub const CAPTURE_SAMPLE_RATE: u32 = 48_000;
const CHANNELS: usize = 2;
/// 500 ms stereo ring buffer capacity in f32 samples (48_000 * 2 * 0.5 = 48_000 samples).
const RINGBUF_SAMPLE_CAPACITY: usize = (CAPTURE_SAMPLE_RATE as usize) * CHANNELS / 2;
/// Maximum configurable delay compensation in milliseconds.
pub const MAX_DELAY_MS: u32 = 300;
/// Maximum Mirror slider value (1.5 => +10.58 dB boost under cubic curve).
pub const MAX_VOLUME: f32 = 1.5;
/// Fixed input chunk size in frames for rubato FastFixedIn.
const RESAMPLE_CHUNK_FRAMES: usize = 256;

const ROLES: [ERole; 3] = [eConsole, eMultimedia, eCommunications];

/// Undocumented Windows `CPolicyConfigClient` CLSID (`870af99c-171d-4f9e-af0d-e63df40c2bc9`).
const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
/// Undocumented `IPolicyConfig` IID (`f8679f50-850a-41cf-9c72-430f290290c8`).
const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

struct RawComPtr(*mut c_void);

impl Drop for RawComPtr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let vtable = *(self.0 as *const *const *const c_void);
                let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                    std::mem::transmute(*vtable.add(2));
                release(self.0);
            }
        }
    }
}

/// Unique COM event context GUID so `PrimaryVolumeCallback` ignores DualAudio's own UI writes.
pub(crate) const DUALAUDIO_EVENT_CONTEXT: GUID =
    GUID::from_u128(0x9a4c2e17_5b83_4d6a_8f12_3c7e6d1a4b90);

/// RAII guard that initializes COM on the current thread and calls `CoUninitialize` on drop
/// if this guard performed the initialization (`S_OK` or `S_FALSE`).
pub struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    pub fn new() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(format!("CoInitializeEx a échoué: {hr:?}"))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub sample_rate: u32,
    pub is_default: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioLevels {
    pub peak_a_left: f32,
    pub peak_a_right: f32,
    pub peak_b_left: f32,
    pub peak_b_right: f32,
    pub rms_a_left: f32,
    pub rms_a_right: f32,
    pub rms_b_left: f32,
    pub rms_b_right: f32,
    pub is_routing: bool,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelParamsSnapshot {
    pub volume_a: f32,
    pub volume_b: f32,
    pub mute_a: bool,
    pub mute_b: bool,
    pub delay_ms_a: u32,
    pub delay_ms_b: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingStatus {
    pub is_routing: bool,
    pub primary_device_id: Option<String>,
    pub primary_device_name: Option<String>,
    pub mirror_device_id: Option<String>,
    pub link_volumes: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    A,
    B,
}

impl Channel {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_uppercase().as_str() {
            "A" => Ok(Self::A),
            "B" => Ok(Self::B),
            _ => Err(format!("Canal audio invalide: {value}")),
        }
    }
}

/// Lock-free atomic controls and VU-meter telemetry for a single output channel.
pub struct ChannelAtomics {
    volume_bits: AtomicU32,
    muted: AtomicBool,
    delay_ms: AtomicU32,
    peak_left_bits: AtomicU32,
    peak_right_bits: AtomicU32,
    rms_left_bits: AtomicU32,
    rms_right_bits: AtomicU32,
}

impl ChannelAtomics {
    pub fn new() -> Self {
        Self {
            volume_bits: AtomicU32::new(1.0_f32.to_bits()),
            muted: AtomicBool::new(false),
            delay_ms: AtomicU32::new(0),
            peak_left_bits: AtomicU32::new(0.0_f32.to_bits()),
            peak_right_bits: AtomicU32::new(0.0_f32.to_bits()),
            rms_left_bits: AtomicU32::new(0.0_f32.to_bits()),
            rms_right_bits: AtomicU32::new(0.0_f32.to_bits()),
        }
    }

    #[inline]
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    #[inline]
    pub fn set_volume(&self, volume: f32) {
        let clamped = if volume.is_finite() {
            volume.clamp(0.0, MAX_VOLUME)
        } else {
            1.0
        };
        self.volume_bits.store(clamped.to_bits(), Ordering::Relaxed);
    }

    #[inline]
    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    #[inline]
    pub fn delay_ms(&self) -> u32 {
        self.delay_ms.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn set_delay_ms(&self, delay_ms: u32) {
        self.delay_ms
            .store(delay_ms.min(MAX_DELAY_MS), Ordering::Relaxed);
    }

    #[inline]
    pub fn set_levels(&self, peak_l: f32, peak_r: f32, rms_l: f32, rms_r: f32) {
        self.peak_left_bits
            .store(peak_l.to_bits(), Ordering::Relaxed);
        self.peak_right_bits
            .store(peak_r.to_bits(), Ordering::Relaxed);
        self.rms_left_bits.store(rms_l.to_bits(), Ordering::Relaxed);
        self.rms_right_bits
            .store(rms_r.to_bits(), Ordering::Relaxed);
    }

    #[inline]
    pub fn reset_levels(&self) {
        self.set_levels(0.0, 0.0, 0.0, 0.0);
    }

    #[inline]
    pub fn read_levels(&self) -> (f32, f32, f32, f32) {
        (
            f32::from_bits(self.peak_left_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.peak_right_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.rms_left_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.rms_right_bits.load(Ordering::Relaxed)),
        )
    }
}

/// Shared lock-free state accessed by all real-time audio threads and IPC commands.
pub struct SharedAudioParams {
    pub running: AtomicBool,
    pub link_volumes: AtomicBool,
    pub channel_a: ChannelAtomics,
    pub channel_b: ChannelAtomics,
}

impl SharedAudioParams {
    pub fn new() -> Self {
        Self {
            running: AtomicBool::new(false),
            link_volumes: AtomicBool::new(true),
            channel_a: ChannelAtomics::new(),
            channel_b: ChannelAtomics::new(),
        }
    }

    pub fn snapshot_levels(&self) -> AudioLevels {
        let (pal, par, ral, rar) = self.channel_a.read_levels();
        let (pbl, pbr, rbl, rbr) = self.channel_b.read_levels();
        AudioLevels {
            peak_a_left: pal,
            peak_a_right: par,
            peak_b_left: pbl,
            peak_b_right: pbr,
            rms_a_left: ral,
            rms_a_right: rar,
            rms_b_left: rbl,
            rms_b_right: rbr,
            is_routing: self.running.load(Ordering::Relaxed),
        }
    }

    pub fn snapshot_params(&self) -> ChannelParamsSnapshot {
        ChannelParamsSnapshot {
            volume_a: self.channel_a.volume(),
            volume_b: self.channel_b.volume(),
            mute_a: self.channel_a.is_muted(),
            mute_b: self.channel_b.is_muted(),
            delay_ms_a: self.channel_a.delay_ms(),
            delay_ms_b: self.channel_b.delay_ms(),
        }
    }
}

/// Computes perceptual cubic gain (`slider^3`) or 0.0 when muted.
#[inline]
pub fn compute_cubic_gain(slider_value: f32, muted: bool) -> f32 {
    if muted {
        0.0
    } else {
        slider_value.clamp(0.0, MAX_VOLUME).powi(3)
    }
}

/// Pre-allocated interpolated stereo delay line (0..=300 ms) for synchronizing wired + Bluetooth devices.
pub struct StereoDelayLine {
    buffer: Vec<f32>,
    capacity_frames: usize,
    write_pos: usize,
    sample_rate: u32,
    current_delay_frames: f32,
}

impl StereoDelayLine {
    pub fn new(sample_rate: u32) -> Self {
        let capacity_frames = ((sample_rate as usize * MAX_DELAY_MS as usize) / 1000) + 8;
        Self {
            buffer: vec![0.0; capacity_frames * CHANNELS],
            capacity_frames,
            write_pos: 0,
            sample_rate,
            current_delay_frames: 0.0,
        }
    }

    #[inline]
    pub fn process_frame(&mut self, left: f32, right: f32, target_delay_ms: u32) -> (f32, f32) {
        let write_idx = self.write_pos * CHANNELS;
        self.buffer[write_idx] = left;
        self.buffer[write_idx + 1] = right;

        let max_delay_frames = (self.capacity_frames - 2) as f32;
        let target_frames = ((target_delay_ms.min(MAX_DELAY_MS) as f32)
            * (self.sample_rate as f32)
            / 1000.0)
            .clamp(0.0, max_delay_frames);

        // Slew current delay smoothly toward target to prevent audible zipper clicks.
        let diff = target_frames - self.current_delay_frames;
        let max_step = 0.05;
        if diff.abs() <= max_step {
            self.current_delay_frames = target_frames;
        } else {
            self.current_delay_frames += diff.signum() * max_step;
        }

        let (out_l, out_r) = if self.current_delay_frames < 0.001 {
            (left, right)
        } else {
            let delay_floor = self.current_delay_frames.floor() as usize;
            let frac = self.current_delay_frames - (delay_floor as f32);

            let idx0 = (self.write_pos + self.capacity_frames - delay_floor) % self.capacity_frames;
            let idx1 = (idx0 + self.capacity_frames - 1) % self.capacity_frames;

            let base0 = idx0 * CHANNELS;
            let base1 = idx1 * CHANNELS;

            let l = self.buffer[base0] * (1.0 - frac) + self.buffer[base1] * frac;
            let r = self.buffer[base0 + 1] * (1.0 - frac) + self.buffer[base1 + 1] * frac;
            (l, r)
        };

        self.write_pos = (self.write_pos + 1) % self.capacity_frames;
        (out_l, out_r)
    }
}

fn set_default_render_endpoint_all_roles(device_id: &str) -> Result<(), String> {
    let unk: IUnknown = unsafe { CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL) }
        .map_err(|e| format!("CPolicyConfigClient introuvable: {e}"))?;

    let mut raw: *mut c_void = std::ptr::null_mut();
    unsafe { unk.query(&IID_IPOLICY_CONFIG, &mut raw) }
        .ok()
        .map_err(|e| format!("IPolicyConfig indisponible: {e}"))?;

    let guard = RawComPtr(raw);
    if guard.0.is_null() {
        return Err("Pointeur IPolicyConfig nul".to_string());
    }

    let wide_id: Vec<u16> = device_id.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let vtable = *(guard.0 as *const *const *const c_void);
        // Vtable slot 13 corresponds to IPolicyConfig::SetDefaultEndpoint(PCWSTR, ERole).
        let set_default_fn: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT =
            std::mem::transmute(*vtable.add(13));
        for role in ROLES {
            set_default_fn(guard.0, PCWSTR(wide_id.as_ptr()), role)
                .ok()
                .map_err(|e| format!("SetDefaultEndpoint a échoué: {e}"))?;
        }
    }
    Ok(())
}

/// Resolves whether selecting `selected_id` requires swapping with the other active slot.
pub fn resolve_device_swap_target(
    selected_id: &str,
    other_id: Option<&str>,
    fallback_swap_id: Option<&str>,
) -> Result<Option<String>, String> {
    if other_id == Some(selected_id) {
        if let Some(swap) = fallback_swap_id.filter(|id| !id.is_empty() && *id != selected_id) {
            Ok(Some(swap.to_string()))
        } else {
            Err("Les sorties Principale et Miroir doivent utiliser deux périphériques distincts."
                .to_string())
        }
    } else {
        Ok(None)
    }
}

fn get_default_render_device_id() -> Result<String, String> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|e| format!("IMMDeviceEnumerator introuvable: {e}"))?;

    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map_err(|e| format!("Périphérique par défaut introuvable: {e}"))?;

    let pwstr = unsafe { device.GetId() }.map_err(|e| format!("GetId a échoué: {e}"))?;
    let id = unsafe { pwstr.to_string() }.map_err(|e| format!("UTF-16 invalide: {e}"));
    unsafe { CoTaskMemFree(Some(pwstr.0 as _)) };
    id
}

pub(crate) fn get_endpoint_volume(device_id: &str) -> Result<IAudioEndpointVolume, String> {
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|e| format!("IMMDeviceEnumerator introuvable: {e}"))?;

    let wide_id: Vec<u16> = device_id.encode_utf16().chain(Some(0)).collect();
    let device = unsafe { enumerator.GetDevice(PCWSTR(wide_id.as_ptr())) }
        .map_err(|e| format!("GetDevice a échoué: {e}"))?;

    unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|e| format!("IAudioEndpointVolume indisponible: {e}"))
}

pub(crate) fn get_device_endpoint_state(device_id: &str) -> Result<(f32, bool), String> {
    let endpoint_volume = get_endpoint_volume(device_id)?;
    let vol = unsafe { endpoint_volume.GetMasterVolumeLevelScalar() }
        .map_err(|e| format!("GetMasterVolumeLevelScalar a échoué: {e}"))?;
    let muted = unsafe { endpoint_volume.GetMute() }
        .map_err(|e| format!("GetMute a échoué: {e}"))?
        .as_bool();
    Ok((vol, muted))
}

pub(crate) fn set_device_endpoint_volume_with_context(
    device_id: &str,
    scalar: f32,
    ctx: *const GUID,
) -> Result<(), String> {
    let endpoint_volume = get_endpoint_volume(device_id)?;
    let clamped = if scalar.is_finite() {
        scalar.clamp(0.0, 1.0)
    } else {
        1.0
    };
    unsafe { endpoint_volume.SetMasterVolumeLevelScalar(clamped, ctx) }
        .map_err(|e| format!("SetMasterVolumeLevelScalar a échoué: {e}"))
}

pub(crate) fn set_device_mute_with_context(
    device_id: &str,
    muted: bool,
    ctx: *const GUID,
) -> Result<(), String> {
    let endpoint_volume = get_endpoint_volume(device_id)?;
    unsafe { endpoint_volume.SetMute(muted, ctx) }
        .map_err(|e| format!("SetMute a échoué: {e}"))
}

/// Returns the current `(scalar_volume, is_muted)` of the Windows default playback device.
pub fn get_primary_endpoint_volume() -> Result<(f32, bool), String> {
    let _com = ComGuard::new()?;
    let default_id = get_default_render_device_id()?;
    get_device_endpoint_state(&default_id)
}

/// Lists all active Windows audio playback devices with their friendly names and native sample rates.
pub fn list_active_output_devices() -> Result<Vec<AudioDeviceInfo>, String> {
    let _com = ComGuard::new()?;

    let default_id = get_default_device(&Direction::Render)
        .ok()
        .and_then(|d| d.get_id().ok());

    let collection = DeviceCollection::new(&Direction::Render)
        .map_err(|e| format!("Impossible d'énumérer les périphériques audio: {e}"))?;

    let mut devices = Vec::new();
    for item in &collection {
        let Ok(dev) = item else {
            continue;
        };
        let Ok(id) = dev.get_id() else {
            continue;
        };
        let name = dev
            .get_friendlyname()
            .unwrap_or_else(|_| "Périphérique audio inconnu".to_string());
        let sample_rate = dev
            .get_iaudioclient()
            .and_then(|c| c.get_mixformat())
            .map(|fmt| fmt.get_samplespersec())
            .unwrap_or(CAPTURE_SAMPLE_RATE);

        let is_default = default_id.as_deref() == Some(id.as_str());
        devices.push(AudioDeviceInfo {
            id,
            name,
            sample_rate,
            is_default,
        });
    }

    devices.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(devices)
}

fn find_render_device_by_id(device_id: &str) -> Result<Device, String> {
    let collection = DeviceCollection::new(&Direction::Render)
        .map_err(|e| format!("Énumération impossible: {e}"))?;

    for item in &collection {
        let Ok(dev) = item else {
            continue;
        };
        if dev.get_id().ok().as_deref() == Some(device_id) {
            return Ok(dev);
        }
    }

    Err(format!("Périphérique audio introuvable: {device_id}"))
}

fn update_primary_vu(params: &SharedAudioParams, packet_samples: &[f32]) {
    let primary = &params.channel_a;
    let gain = if primary.is_muted() {
        0.0
    } else {
        primary.volume().clamp(0.0, 1.0)
    };
    let frames = packet_samples.len() / CHANNELS;
    if frames == 0 {
        return;
    }

    let mut peak_l: f32 = 0.0;
    let mut peak_r: f32 = 0.0;
    let mut sum_sq_l: f32 = 0.0;
    let mut sum_sq_r: f32 = 0.0;

    let (frames_slice, _) = packet_samples.as_chunks::<CHANNELS>();
    for &frame in frames_slice {
        let l = (frame[0] * gain).clamp(-1.0, 1.0);
        let r = (frame[1] * gain).clamp(-1.0, 1.0);
        peak_l = peak_l.max(l.abs());
        peak_r = peak_r.max(r.abs());
        sum_sq_l += l * l;
        sum_sq_r += r * r;
    }

    let inv_n = 1.0 / (frames as f32);
    primary.set_levels(
        peak_l,
        peak_r,
        (sum_sq_l * inv_n).sqrt(),
        (sum_sq_r * inv_n).sqrt(),
    );
}

fn run_capture_thread(
    params: Arc<SharedAudioParams>,
    mut tx_mirror: HeapProd<f32>,
) -> Result<(), String> {
    let _com = ComGuard::new()?;

    let desired_format = WaveFormat::new(
        32,
        32,
        &SampleType::Float,
        CAPTURE_SAMPLE_RATE as usize,
        CHANNELS,
        None,
    );
    let block_align = desired_format.get_blockalign() as usize;

    // `include_tree = false` maps to PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
    // capturing all Windows audio except audio emitted by DualAudio itself.
    let mut audio_client =
        AudioClient::new_application_loopback_client(std::process::id(), false)
            .map_err(|e| format!("Initialisation Process Loopback échouée: {e}"))?;

    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns: 100_000,
    };
    audio_client
        .initialize_client(&desired_format, &Direction::Capture, &mode)
        .map_err(|e| format!("initialize_client loopback échoué: {e}"))?;

    let h_event = audio_client
        .set_get_eventhandle()
        .map_err(|e| format!("set_get_eventhandle loopback échoué: {e}"))?;
    let capture_client = audio_client
        .get_audiocaptureclient()
        .map_err(|e| format!("get_audiocaptureclient échoué: {e}"))?;

    let mut packet_bytes = vec![0u8; 8192 * block_align];
    let mut packet_samples = Vec::<f32>::with_capacity(8192 * CHANNELS);

    audio_client
        .start_stream()
        .map_err(|e| format!("start_stream loopback échoué: {e}"))?;

    while params.running.load(Ordering::Relaxed) {
        let _ = h_event.wait_for_event(50);
        if !params.running.load(Ordering::Relaxed) {
            break;
        }

        while let Ok(Some(next_frames)) = capture_client.get_next_packet_size() {
            if next_frames == 0 {
                break;
            }
            let needed_bytes = (next_frames as usize) * block_align;
            if needed_bytes > packet_bytes.len() {
                packet_bytes.resize(needed_bytes, 0);
            }

            let Ok((frames_read, buffer_info)) =
                capture_client.read_from_device(&mut packet_bytes[..needed_bytes])
            else {
                break;
            };
            if frames_read == 0 {
                break;
            }

            let sample_count = (frames_read as usize) * CHANNELS;
            packet_samples.clear();
            if buffer_info.flags.silent {
                packet_samples.resize(sample_count, 0.0);
            } else {
                let bytes_read = (frames_read as usize) * block_align;
                let (chunks, _) = packet_bytes[..bytes_read].as_chunks::<4>();
                for &chunk in chunks {
                    packet_samples.push(f32::from_le_bytes(chunk));
                }
            }

            update_primary_vu(&params, &packet_samples);
            let _ = tx_mirror.push_slice(&packet_samples);
        }
    }

    let _ = audio_client.stop_stream();
    Ok(())
}

struct OutputResampler {
    resampler: FastFixedIn<f32>,
    in_planar: Vec<Vec<f32>>,
    out_planar: Vec<Vec<f32>>,
    interleaved_in: Vec<f32>,
    resampled_queue: VecDeque<f32>,
}

impl OutputResampler {
    fn new(device_rate: u32) -> Result<Self, String> {
        let ratio = (device_rate as f64) / (CAPTURE_SAMPLE_RATE as f64);
        let resampler = FastFixedIn::<f32>::new(
            ratio,
            1.0,
            PolynomialDegree::Cubic,
            RESAMPLE_CHUNK_FRAMES,
            CHANNELS,
        )
        .map_err(|e| format!("Création du resampler Rubato échouée: {e}"))?;

        let max_out_frames = resampler.output_frames_max() + 32;
        Ok(Self {
            resampler,
            in_planar: vec![vec![0.0_f32; RESAMPLE_CHUNK_FRAMES]; CHANNELS],
            out_planar: vec![vec![0.0_f32; max_out_frames]; CHANNELS],
            interleaved_in: vec![0.0_f32; RESAMPLE_CHUNK_FRAMES * CHANNELS],
            resampled_queue: VecDeque::with_capacity(max_out_frames * CHANNELS * 4),
        })
    }

    fn pull_interleaved(&mut self, rx: &mut HeapCons<f32>, out_samples: &mut [f32]) {
        let needed_samples = out_samples.len();

        while self.resampled_queue.len() < needed_samples {
            let chunk_samples = RESAMPLE_CHUNK_FRAMES * CHANNELS;
            if rx.occupied_len() < chunk_samples {
                break;
            }
            let popped = rx.pop_slice(&mut self.interleaved_in[..chunk_samples]);
            if popped < chunk_samples {
                self.interleaved_in[popped..chunk_samples].fill(0.0);
            }

            for i in 0..RESAMPLE_CHUNK_FRAMES {
                self.in_planar[0][i] = self.interleaved_in[i * 2];
                self.in_planar[1][i] = self.interleaved_in[i * 2 + 1];
            }

            if let Ok((_, out_frames)) =
                self.resampler
                    .process_into_buffer(&self.in_planar, &mut self.out_planar, None)
            {
                for i in 0..out_frames {
                    self.resampled_queue.push_back(self.out_planar[0][i]);
                    self.resampled_queue.push_back(self.out_planar[1][i]);
                }
            } else {
                break;
            }
        }

        let available = self.resampled_queue.len().min(needed_samples);
        for slot in out_samples.iter_mut().take(available) {
            *slot = self.resampled_queue.pop_front().unwrap_or(0.0);
        }
        if available < needed_samples {
            out_samples[available..].fill(0.0);
        }
    }
}

fn run_mirror_render_thread(
    params: Arc<SharedAudioParams>,
    device_id: String,
    mut rx: HeapCons<f32>,
) -> Result<(), String> {
    let _com = ComGuard::new()?;
    let mirror = &params.channel_b;

    let device = find_render_device_by_id(&device_id)?;
    let mut audio_client = device
        .get_iaudioclient()
        .map_err(|e| format!("IAudioClient introuvable sur {device_id}: {e}"))?;

    let mix_format = audio_client
        .get_mixformat()
        .map_err(|e| format!("get_mixformat échoué: {e}"))?;
    let device_rate = mix_format.get_samplespersec();

    let render_format =
        WaveFormat::new(32, 32, &SampleType::Float, device_rate as usize, CHANNELS, None);
    let block_align = render_format.get_blockalign() as usize;

    let (default_period, _) = audio_client.get_device_period().unwrap_or((100_000, 0));
    let buffer_duration_hns = default_period.max(100_000);

    let mode = StreamMode::EventsShared {
        autoconvert: true,
        buffer_duration_hns,
    };
    audio_client
        .initialize_client(&render_format, &Direction::Render, &mode)
        .map_err(|e| format!("initialize_client rendu échoué: {e}"))?;

    let buffer_frames = audio_client.get_buffer_size().unwrap_or(2048) as usize;
    let h_event = audio_client
        .set_get_eventhandle()
        .map_err(|e| format!("set_get_eventhandle rendu échoué: {e}"))?;
    let render_client = audio_client
        .get_audiorenderclient()
        .map_err(|e| format!("get_audiorenderclient échoué: {e}"))?;

    let mut resampler = if device_rate != CAPTURE_SAMPLE_RATE {
        Some(OutputResampler::new(device_rate)?)
    } else {
        None
    };

    let mut delay_line = StereoDelayLine::new(device_rate);
    let mut float_buf = vec![0.0_f32; buffer_frames * CHANNELS];
    let mut byte_buf = vec![0u8; buffer_frames * block_align];

    // Pre-fill device buffer with silence so WASAPI event-driven loop starts immediately.
    let initial_space = audio_client
        .get_available_space_in_frames()
        .unwrap_or(0) as usize;
    if initial_space > 0 {
        let initial_bytes = initial_space.min(buffer_frames) * block_align;
        byte_buf[..initial_bytes].fill(0);
        let _ = render_client.write_to_device(
            initial_space.min(buffer_frames),
            &byte_buf[..initial_bytes],
            None,
        );
    }

    audio_client
        .start_stream()
        .map_err(|e| format!("start_stream rendu échoué: {e}"))?;

    let mut current_gain = compute_cubic_gain(mirror.volume(), mirror.is_muted());
    // Drift limits measured in input f32 samples (48 kHz * 2 ch): cap at ~125 ms, trim to ~25 ms.
    let max_drift_samples = (CAPTURE_SAMPLE_RATE as usize * CHANNELS) / 8;
    let target_drift_samples = (CAPTURE_SAMPLE_RATE as usize * CHANNELS) / 40;

    while params.running.load(Ordering::Relaxed) {
        let _ = h_event.wait_for_event(50);
        if !params.running.load(Ordering::Relaxed) {
            break;
        }

        let occupied = rx.occupied_len();
        if occupied > max_drift_samples {
            let mut to_skip = occupied - target_drift_samples;
            if !to_skip.is_multiple_of(2) {
                to_skip = to_skip.saturating_sub(1);
            }
            if to_skip > 0 {
                rx.skip(to_skip);
            }
        }

        let Ok(frames_avail) = audio_client.get_available_space_in_frames() else {
            continue;
        };
        let frames_needed = frames_avail as usize;
        if frames_needed == 0 {
            continue;
        }

        let samples_needed = frames_needed * CHANNELS;
        if samples_needed > float_buf.len() {
            float_buf.resize(samples_needed, 0.0);
            byte_buf.resize(frames_needed * block_align, 0);
        }

        let slice = &mut float_buf[..samples_needed];
        if let Some(ref mut res) = resampler {
            res.pull_interleaved(&mut rx, slice);
        } else {
            let popped = rx.pop_slice(slice);
            if popped < samples_needed {
                slice[popped..].fill(0.0);
            }
        }

        let target_gain = compute_cubic_gain(mirror.volume(), mirror.is_muted());
        let delay_ms = mirror.delay_ms();

        let mut peak_l: f32 = 0.0;
        let mut peak_r: f32 = 0.0;
        let mut sum_sq_l: f32 = 0.0;
        let mut sum_sq_r: f32 = 0.0;

        for frame_idx in 0..frames_needed {
            let base = frame_idx * CHANNELS;
            let raw_l = slice[base];
            let raw_r = slice[base + 1];

            let (del_l, del_r) = delay_line.process_frame(raw_l, raw_r, delay_ms);

            current_gain += (target_gain - current_gain) * 0.002;
            let out_l = (del_l * current_gain).clamp(-1.0, 1.0);
            let out_r = (del_r * current_gain).clamp(-1.0, 1.0);

            peak_l = peak_l.max(out_l.abs());
            peak_r = peak_r.max(out_r.abs());
            sum_sq_l += out_l * out_l;
            sum_sq_r += out_r * out_r;

            let byte_base = frame_idx * block_align;
            byte_buf[byte_base..byte_base + 4].copy_from_slice(&out_l.to_le_bytes());
            byte_buf[byte_base + 4..byte_base + 8].copy_from_slice(&out_r.to_le_bytes());
        }

        let inv_n = 1.0 / (frames_needed as f32);
        let rms_l = (sum_sq_l * inv_n).sqrt();
        let rms_r = (sum_sq_r * inv_n).sqrt();
        mirror.set_levels(peak_l, peak_r, rms_l, rms_r);

        let bytes_to_write = frames_needed * block_align;
        let _ =
            render_client.write_to_device(frames_needed, &byte_buf[..bytes_to_write], None);
    }

    let _ = audio_client.stop_stream();
    mirror.reset_levels();
    Ok(())
}

/// Manages Mode 1 routing: native Windows default playback + single Process Loopback mirror output.
pub struct AudioEngine {
    shared: Arc<SharedAudioParams>,
    threads: Vec<JoinHandle<()>>,
    volume_watcher: PrimaryVolumeWatcher,
    primary_device_id: Option<String>,
    primary_device_name: Option<String>,
    mirror_device_id: Option<String>,
}

impl AudioEngine {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(SharedAudioParams::new()),
            threads: Vec::new(),
            volume_watcher: PrimaryVolumeWatcher::new(),
            primary_device_id: None,
            primary_device_name: None,
            mirror_device_id: None,
        }
    }

    pub fn start(
        &mut self,
        app: AppHandle,
        mirror_device_id: String,
    ) -> Result<RoutingStatus, String> {
        if mirror_device_id.is_empty() {
            return Err("Veuillez sélectionner une sortie miroir.".to_string());
        }

        self.stop();

        let (primary_id, primary_name) = {
            let _com = ComGuard::new()?;
            let def_dev = get_default_device(&Direction::Render).map_err(|e| {
                format!("Impossible de trouver la sortie Windows par défaut: {e}")
            })?;
            let id = def_dev
                .get_id()
                .map_err(|e| format!("ID du périphérique par défaut introuvable: {e}"))?;
            let name = def_dev
                .get_friendlyname()
                .unwrap_or_else(|_| "Sortie Windows par défaut".to_string());

            if mirror_device_id == id {
                return Err(
                    "La sortie miroir ne peut pas être identique à la sortie Windows par défaut."
                        .to_string(),
                );
            }
            let _ = find_render_device_by_id(&mirror_device_id)?;

            if let Ok((vol, muted)) = get_device_endpoint_state(&id) {
                self.shared.channel_a.set_volume(vol);
                self.shared.channel_a.set_muted(muted);
            }

            (id, name)
        };

        let rb = HeapRb::<f32>::new(RINGBUF_SAMPLE_CAPACITY);
        let (tx_mirror, rx_mirror) = rb.split();

        self.shared.running.store(true, Ordering::SeqCst);

        let shared_cap = Arc::clone(&self.shared);
        let cap_handle = thread::Builder::new()
            .name("dualaudio-capture".to_string())
            .spawn(move || {
                if let Err(err) = run_capture_thread(shared_cap.clone(), tx_mirror) {
                    eprintln!("[DualAudio] Erreur thread capture: {err}");
                    shared_cap.running.store(false, Ordering::SeqCst);
                }
            })
            .map_err(|e| format!("Impossible de démarrer le thread de capture: {e}"))?;

        let shared_mirror = Arc::clone(&self.shared);
        let mirror_id_clone = mirror_device_id.clone();
        let render_handle = thread::Builder::new()
            .name("dualaudio-render-mirror".to_string())
            .spawn(move || {
                if let Err(err) =
                    run_mirror_render_thread(shared_mirror.clone(), mirror_id_clone, rx_mirror)
                {
                    eprintln!("[DualAudio] Erreur thread sortie miroir: {err}");
                    shared_mirror.channel_b.reset_levels();
                }
            })
            .map_err(|e| format!("Impossible de démarrer le thread sortie miroir: {e}"))?;

        let app_levels = app.clone();
        let shared_lvl = Arc::clone(&self.shared);
        let emitter_handle = thread::Builder::new()
            .name("dualaudio-levels".to_string())
            .spawn(move || {
                while shared_lvl.running.load(Ordering::Relaxed) {
                    let levels = shared_lvl.snapshot_levels();
                    let _ = app_levels.emit("audio-levels", levels);
                    thread::sleep(std::time::Duration::from_millis(33));
                }
                let _ = app_levels.emit("audio-levels", AudioLevels::default());
            })
            .map_err(|e| format!("Impossible de démarrer l'émetteur VU-mètres: {e}"))?;

        self.threads
            .extend([cap_handle, render_handle, emitter_handle]);

        let _ =
            self.volume_watcher
                .start(app, Arc::clone(&self.shared), primary_id.clone());

        self.primary_device_id = Some(primary_id);
        self.primary_device_name = Some(primary_name);
        self.mirror_device_id = Some(mirror_device_id);

        Ok(self.status())
    }

    pub fn stop(&mut self) -> RoutingStatus {
        self.volume_watcher.stop();
        self.shared.running.store(false, Ordering::SeqCst);
        for handle in self.threads.drain(..) {
            let _ = handle.join();
        }
        self.shared.channel_a.reset_levels();
        self.shared.channel_b.reset_levels();
        self.primary_device_id = None;
        self.primary_device_name = None;
        self.mirror_device_id = None;
        self.status()
    }

    pub fn set_primary_device(
        &mut self,
        app: AppHandle,
        device_id: String,
    ) -> Result<RoutingStatus, String> {
        if device_id.is_empty() {
            return Err("Veuillez sélectionner une sortie principale.".to_string());
        }

        let friendly_name = {
            let _com = ComGuard::new()?;
            let dev = find_render_device_by_id(&device_id)?;
            dev.get_friendlyname()
                .unwrap_or_else(|_| "Sortie Windows par défaut".to_string())
        };

        let was_routing = self.shared.running.load(Ordering::Relaxed);
        let swap_target =
            resolve_device_swap_target(&device_id, self.mirror_device_id.as_deref(), self.primary_device_id.as_deref())?;

        if was_routing {
            if let Some(new_mirror_id) = swap_target {
                self.stop();
                {
                    let _com = ComGuard::new()?;
                    set_default_render_endpoint_all_roles(&device_id)?;
                }
                thread::sleep(std::time::Duration::from_millis(50));
                let status = self.start(app.clone(), new_mirror_id)?;
                let _ = app.emit("routing-state-changed", status.clone());
                let _ = app.emit("channel-params-changed", self.shared.snapshot_params());
                return Ok(status);
            }

            // Seamless primary switch: update Windows default and move only the volume watcher.
            {
                let _com = ComGuard::new()?;
                set_default_render_endpoint_all_roles(&device_id)?;
                if let Ok((vol, muted)) = get_device_endpoint_state(&device_id) {
                    self.shared.channel_a.set_volume(vol);
                    self.shared.channel_a.set_muted(muted);
                }
            }

            let _ =
                self.volume_watcher
                    .start(app.clone(), Arc::clone(&self.shared), device_id.clone());
            self.primary_device_id = Some(device_id);
            self.primary_device_name = Some(friendly_name);

            let status = self.status();
            let _ = app.emit("channel-params-changed", self.shared.snapshot_params());
            let _ = app.emit("routing-state-changed", status.clone());
            return Ok(status);
        }

        {
            let _com = ComGuard::new()?;
            set_default_render_endpoint_all_roles(&device_id)?;
            if let Ok((vol, muted)) = get_device_endpoint_state(&device_id) {
                self.shared.channel_a.set_volume(vol);
                self.shared.channel_a.set_muted(muted);
            }
        }
        let _ = app.emit("channel-params-changed", self.shared.snapshot_params());
        Ok(self.status())
    }

    pub fn set_mirror_device(
        &mut self,
        app: AppHandle,
        mirror_device_id: String,
        previous_mirror_id: Option<String>,
    ) -> Result<RoutingStatus, String> {
        if mirror_device_id.is_empty() {
            return Err("Veuillez sélectionner une sortie miroir.".to_string());
        }

        let current_primary_id = {
            let _com = ComGuard::new()?;
            let _ = find_render_device_by_id(&mirror_device_id)?;
            self.primary_device_id
                .clone()
                .or_else(|| get_default_render_device_id().ok())
                .ok_or_else(|| "Sortie Windows par défaut introuvable.".to_string())?
        };

        let was_routing = self.shared.running.load(Ordering::Relaxed);
        let swap_target = resolve_device_swap_target(
            &mirror_device_id,
            Some(current_primary_id.as_str()),
            previous_mirror_id.as_deref(),
        )?;

        if let Some(new_primary_id) = swap_target {
            if was_routing {
                self.stop();
                {
                    let _com = ComGuard::new()?;
                    set_default_render_endpoint_all_roles(&new_primary_id)?;
                }
                thread::sleep(std::time::Duration::from_millis(50));
                let status = self.start(app.clone(), mirror_device_id)?;
                let _ = app.emit("routing-state-changed", status.clone());
                let _ = app.emit("channel-params-changed", self.shared.snapshot_params());
                return Ok(status);
            } else {
                let _com = ComGuard::new()?;
                set_default_render_endpoint_all_roles(&new_primary_id)?;
                if let Ok((vol, muted)) = get_device_endpoint_state(&new_primary_id) {
                    self.shared.channel_a.set_volume(vol);
                    self.shared.channel_a.set_muted(muted);
                }
                let _ = app.emit("channel-params-changed", self.shared.snapshot_params());
                return Ok(self.status());
            }
        }

        if was_routing {
            let status = self.start(app.clone(), mirror_device_id)?;
            let _ = app.emit("routing-state-changed", status.clone());
            return Ok(status);
        }

        Ok(self.status())
    }

    pub fn set_volume(&self, channel: Channel, volume: f32) {
        match channel {
            Channel::A => {
                let clamped = if volume.is_finite() {
                    volume.clamp(0.0, 1.0)
                } else {
                    1.0
                };
                self.shared.channel_a.set_volume(clamped);
                if let Ok(_com) = ComGuard::new() {
                    let target_id = self
                        .primary_device_id
                        .clone()
                        .or_else(|| get_default_render_device_id().ok());
                    if let Some(id) = target_id {
                        let _ = set_device_endpoint_volume_with_context(
                            &id,
                            clamped,
                            &DUALAUDIO_EVENT_CONTEXT,
                        );
                    }
                }
            }
            Channel::B => {
                self.shared.channel_b.set_volume(volume);
            }
        }
    }

    pub fn set_mute(&self, channel: Channel, muted: bool) {
        match channel {
            Channel::A => {
                self.shared.channel_a.set_muted(muted);
                if let Ok(_com) = ComGuard::new() {
                    let target_id = self
                        .primary_device_id
                        .clone()
                        .or_else(|| get_default_render_device_id().ok());
                    if let Some(id) = target_id {
                        let _ =
                            set_device_mute_with_context(&id, muted, &DUALAUDIO_EVENT_CONTEXT);
                    }
                }
            }
            Channel::B => {
                self.shared.channel_b.set_muted(muted);
            }
        }
    }

    pub fn set_delay(&self, delay_ms: u32) {
        self.shared.channel_b.set_delay_ms(delay_ms);
    }

    pub fn set_link_volumes(&self, linked: bool) {
        self.shared.link_volumes.store(linked, Ordering::Relaxed);
    }

    pub fn levels(&self) -> AudioLevels {
        self.shared.snapshot_levels()
    }

    pub fn status(&self) -> RoutingStatus {
        RoutingStatus {
            is_routing: self.shared.running.load(Ordering::Relaxed),
            primary_device_id: self.primary_device_id.clone(),
            primary_device_name: self.primary_device_name.clone(),
            mirror_device_id: self.mirror_device_id.clone(),
            link_volumes: self.shared.link_volumes.load(Ordering::Relaxed),
        }
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Thread-safe Tauri managed state wrapping `AudioEngine`.
pub struct AudioEngineState(pub Mutex<AudioEngine>);

impl AudioEngineState {
    pub fn new() -> Self {
        Self(Mutex::new(AudioEngine::new()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubic_gain_curve_and_mute() {
        assert_eq!(compute_cubic_gain(1.0, true), 0.0);
        assert!((compute_cubic_gain(1.0, false) - 1.0).abs() < 1e-6);
        assert!((compute_cubic_gain(0.5, false) - 0.125).abs() < 1e-6);
        assert!((compute_cubic_gain(1.5, false) - 3.375).abs() < 1e-6);
        assert!((compute_cubic_gain(2.5, false) - 3.375).abs() < 1e-6);
        assert_eq!(compute_cubic_gain(-0.2, false), 0.0);
    }

    #[test]
    fn stereo_delay_line_zero_and_exact_ms() {
        let mut line = StereoDelayLine::new(1000);
        let (l0, r0) = line.process_frame(0.75, -0.25, 0);
        assert!((l0 - 0.75).abs() < 1e-6);
        assert!((r0 + 0.25).abs() < 1e-6);

        let mut line2 = StereoDelayLine::new(1000);
        for i in 1..=500 {
            let val = i as f32;
            let (out_l, _) = line2.process_frame(val, -val, 10);
            if i == 500 {
                assert!((out_l - 490.0).abs() < 0.1, "got {out_l}");
            }
        }
    }

    #[test]
    fn channel_atomics_lock_free_clamping() {
        let ch = ChannelAtomics::new();
        ch.set_volume(2.2);
        assert!((ch.volume() - MAX_VOLUME).abs() < 1e-6);
        ch.set_volume(f32::NAN);
        assert!((ch.volume() - 1.0).abs() < 1e-6);
        ch.set_delay_ms(500);
        assert_eq!(ch.delay_ms(), MAX_DELAY_MS);
        ch.set_muted(true);
        assert!(ch.is_muted());
    }

    #[test]
    fn device_swap_target_resolution() {
        assert_eq!(
            resolve_device_swap_target("dev_a", Some("dev_b"), Some("dev_c")),
            Ok(None)
        );
        assert_eq!(
            resolve_device_swap_target("dev_b", Some("dev_b"), Some("dev_a")),
            Ok(Some("dev_a".to_string()))
        );
        assert!(resolve_device_swap_target("dev_b", Some("dev_b"), None).is_err());
        assert!(resolve_device_swap_target("dev_b", Some("dev_b"), Some("dev_b")).is_err());
    }
}
