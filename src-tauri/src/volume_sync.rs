use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tauri::{AppHandle, Emitter};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::AUDIO_VOLUME_NOTIFICATION_DATA;

use crate::audio_engine::{
    get_device_endpoint_state, get_endpoint_volume, ComGuard, SharedAudioParams,
    DUALAUDIO_EVENT_CONTEXT, MAX_VOLUME,
};

enum PrimarySignal {
    Changed { new_vol: f32, new_muted: bool },
    Stop,
}

#[inline]
fn round_two_decimals(value: f32) -> f32 {
    (value * 100.0).round() / 100.0
}

/// Computes the updated Mirror channel `(volume, muted)` when the Windows primary output changes.
/// Preserves the relative volume offset between Primary and Mirror when `linked` is true.
pub fn compute_linked_mirror_update(
    prev_primary_vol: f32,
    prev_primary_muted: bool,
    new_primary_vol: f32,
    new_primary_muted: bool,
    cur_mirror_vol: f32,
    cur_mirror_muted: bool,
    linked: bool,
) -> (f32, bool) {
    if !linked {
        return (cur_mirror_vol, cur_mirror_muted);
    }

    let delta = new_primary_vol - prev_primary_vol;
    let next_mirror_vol = if delta.abs() > 0.0005 {
        round_two_decimals((cur_mirror_vol + delta).clamp(0.0, MAX_VOLUME))
    } else {
        cur_mirror_vol
    };

    let next_mirror_muted = if new_primary_muted != prev_primary_muted {
        new_primary_muted
    } else {
        cur_mirror_muted
    };

    (next_mirror_vol, next_mirror_muted)
}

#[windows_core::implement(IAudioEndpointVolumeCallback)]
struct PrimaryVolumeCallback {
    tx: mpsc::Sender<PrimarySignal>,
}

impl IAudioEndpointVolumeCallback_Impl for PrimaryVolumeCallback_Impl {
    #[allow(non_snake_case, clippy::not_unsafe_ptr_arg_deref)]
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows_core::Result<()> {
        if pnotify.is_null() {
            return Ok(());
        }
        let data = unsafe { &*pnotify };
        // Ignore notifications triggered by DualAudio's own primary-slider writes.
        if data.guidEventContext == DUALAUDIO_EVENT_CONTEXT {
            return Ok(());
        }
        let _ = self.tx.send(PrimarySignal::Changed {
            new_vol: data.fMasterVolume,
            new_muted: data.bMuted.as_bool(),
        });
        Ok(())
    }
}

/// Watches the native Windows default playback endpoint in read-only mode via
/// `IAudioEndpointVolumeCallback`, keeping the Primary card and (when linked) the Mirror output
/// synchronized with hardware keyboard volume/mute keys and Windows taskbar controls.
pub struct PrimaryVolumeWatcher {
    thread: Option<JoinHandle<()>>,
    stop_tx: Option<mpsc::Sender<PrimarySignal>>,
}

impl PrimaryVolumeWatcher {
    pub fn new() -> Self {
        Self {
            thread: None,
            stop_tx: None,
        }
    }

    pub fn start(
        &mut self,
        app: AppHandle,
        shared: Arc<SharedAudioParams>,
        primary_device_id: String,
    ) -> Result<(), String> {
        self.stop();

        let (tx, rx) = mpsc::channel::<PrimarySignal>();
        let cb_tx = tx.clone();
        self.stop_tx = Some(tx);

        let handle = thread::Builder::new()
            .name("dualaudio-vol-watcher".to_string())
            .spawn(move || {
                let Ok(_com) = ComGuard::new() else {
                    return;
                };

                let (init_vol, init_muted) =
                    get_device_endpoint_state(&primary_device_id).unwrap_or((1.0, false));
                shared.channel_a.set_volume(init_vol);
                shared.channel_a.set_muted(init_muted);
                let _ = app.emit("channel-params-changed", shared.snapshot_params());

                let Ok(endpoint_vol) = get_endpoint_volume(&primary_device_id) else {
                    return;
                };
                let callback: IAudioEndpointVolumeCallback =
                    PrimaryVolumeCallback { tx: cb_tx }.into();
                if unsafe { endpoint_vol.RegisterControlChangeNotify(&callback) }.is_err() {
                    return;
                }

                loop {
                    match rx.recv_timeout(Duration::from_millis(500)) {
                        Ok(PrimarySignal::Changed { new_vol, new_muted }) => {
                            let prev_vol = shared.channel_a.volume();
                            let prev_muted = shared.channel_a.is_muted();
                            let clamped_vol = round_two_decimals(new_vol.clamp(0.0, 1.0));
                            shared.channel_a.set_volume(clamped_vol);
                            shared.channel_a.set_muted(new_muted);

                            let linked = shared.link_volumes.load(Ordering::Relaxed);
                            let cur_mirror_vol = shared.channel_b.volume();
                            let cur_mirror_muted = shared.channel_b.is_muted();
                            let (next_mirror_vol, next_mirror_muted) = compute_linked_mirror_update(
                                prev_vol,
                                prev_muted,
                                clamped_vol,
                                new_muted,
                                cur_mirror_vol,
                                cur_mirror_muted,
                                linked,
                            );

                            shared.channel_b.set_volume(next_mirror_vol);
                            shared.channel_b.set_muted(next_mirror_muted);

                            let _ = app.emit("channel-params-changed", shared.snapshot_params());
                        }
                        Ok(PrimarySignal::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                }

                let _ = unsafe { endpoint_vol.UnregisterControlChangeNotify(&callback) };
            })
            .map_err(|e| format!("Impossible de démarrer l'observateur de volume: {e}"))?;

        self.thread = Some(handle);
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(PrimarySignal::Stop);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for PrimaryVolumeWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_volume_propagates_delta_preserving_balance() {
        let (mv, mm) =
            compute_linked_mirror_update(0.50, false, 0.56, false, 0.80, false, true);
        assert!((mv - 0.86).abs() < 1e-5);
        assert!(!mm);

        // Downward step and boundary clamping
        let (mv2, _) =
            compute_linked_mirror_update(0.50, false, 0.30, false, 0.15, false, true);
        assert_eq!(mv2, 0.0);

        let (mv3, _) =
            compute_linked_mirror_update(0.50, false, 0.70, false, 1.40, false, true);
        assert!((mv3 - MAX_VOLUME).abs() < 1e-5);
    }

    #[test]
    fn linked_mute_follows_primary_toggle() {
        let (mv, mm) = compute_linked_mirror_update(0.50, false, 0.50, true, 0.80, false, true);
        assert!((mv - 0.80).abs() < 1e-5);
        assert!(mm);

        let (_, mm2) = compute_linked_mirror_update(0.50, true, 0.50, false, 0.80, true, true);
        assert!(!mm2);
    }

    #[test]
    fn unlinked_leaves_mirror_untouched() {
        let (mv, mm) = compute_linked_mirror_update(0.50, false, 0.80, true, 0.40, false, false);
        assert!((mv - 0.40).abs() < 1e-5);
        assert!(!mm);
    }
}
