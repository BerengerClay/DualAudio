use tauri::{AppHandle, State};

use crate::audio_engine::{
    get_primary_endpoint_volume, list_active_output_devices, AudioDeviceInfo, AudioEngineState,
    AudioLevels, Channel, RoutingStatus,
};

#[tauri::command]
pub fn list_output_devices() -> Result<Vec<AudioDeviceInfo>, String> {
    list_active_output_devices()
}

#[tauri::command]
pub fn start_routing(
    app: AppHandle,
    state: State<'_, AudioEngineState>,
    mirror_device_id: String,
) -> Result<RoutingStatus, String> {
    let mut engine = state
        .0
        .lock()
        .map_err(|_| "Verrou interne du moteur audio corrompu.".to_string())?;
    engine.start(app, mirror_device_id)
}

#[tauri::command]
pub fn stop_routing(state: State<'_, AudioEngineState>) -> Result<RoutingStatus, String> {
    let mut engine = state
        .0
        .lock()
        .map_err(|_| "Verrou interne du moteur audio corrompu.".to_string())?;
    Ok(engine.stop())
}

#[tauri::command]
pub fn set_primary_device(
    app: AppHandle,
    state: State<'_, AudioEngineState>,
    device_id: String,
) -> Result<RoutingStatus, String> {
    let mut engine = state
        .0
        .lock()
        .map_err(|_| "Verrou interne du moteur audio corrompu.".to_string())?;
    engine.set_primary_device(app, device_id)
}

#[tauri::command]
pub fn set_mirror_device(
    app: AppHandle,
    state: State<'_, AudioEngineState>,
    mirror_device_id: String,
    previous_mirror_id: Option<String>,
) -> Result<RoutingStatus, String> {
    let mut engine = state
        .0
        .lock()
        .map_err(|_| "Verrou interne du moteur audio corrompu.".to_string())?;
    engine.set_mirror_device(app, mirror_device_id, previous_mirror_id)
}

#[tauri::command]
pub fn set_channel_volume(
    state: State<'_, AudioEngineState>,
    channel: String,
    volume: f32,
) -> Result<(), String> {
    let ch = Channel::parse(&channel)?;
    let engine = state
        .0
        .lock()
        .map_err(|_| "Verrou interne du moteur audio corrompu.".to_string())?;
    engine.set_volume(ch, volume);
    Ok(())
}

#[tauri::command]
pub fn set_channel_mute(
    state: State<'_, AudioEngineState>,
    channel: String,
    muted: bool,
) -> Result<(), String> {
    let ch = Channel::parse(&channel)?;
    let engine = state
        .0
        .lock()
        .map_err(|_| "Verrou interne du moteur audio corrompu.".to_string())?;
    engine.set_mute(ch, muted);
    Ok(())
}

#[tauri::command]
pub fn set_channel_delay(
    state: State<'_, AudioEngineState>,
    delay_ms: u32,
) -> Result<(), String> {
    let engine = state
        .0
        .lock()
        .map_err(|_| "Verrou interne du moteur audio corrompu.".to_string())?;
    engine.set_delay(delay_ms);
    Ok(())
}

#[tauri::command]
pub fn set_link_volumes(
    state: State<'_, AudioEngineState>,
    linked: bool,
) -> Result<(), String> {
    let engine = state
        .0
        .lock()
        .map_err(|_| "Verrou interne du moteur audio corrompu.".to_string())?;
    engine.set_link_volumes(linked);
    Ok(())
}

#[tauri::command]
pub fn get_primary_volume() -> Result<(f32, bool), String> {
    get_primary_endpoint_volume()
}

#[tauri::command]
pub fn get_audio_levels(state: State<'_, AudioEngineState>) -> Result<AudioLevels, String> {
    let engine = state
        .0
        .lock()
        .map_err(|_| "Verrou interne du moteur audio corrompu.".to_string())?;
    Ok(engine.levels())
}

#[tauri::command]
pub fn get_routing_status(state: State<'_, AudioEngineState>) -> Result<RoutingStatus, String> {
    let engine = state
        .0
        .lock()
        .map_err(|_| "Verrou interne du moteur audio corrompu.".to_string())?;
    Ok(engine.status())
}
