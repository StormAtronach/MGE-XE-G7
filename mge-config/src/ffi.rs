use std::ffi::CStr;
use std::os::raw::c_char;
use std::path::PathBuf;
use std::ptr;

use crate::{AutoDistanceMode, AutoDistances, ConfigDocument, DistantLandSettings, OpenState};

#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FfiStatus {
    Ok = 0,
    MissingDefaults = 1,
    InvalidDefaults = 2,
    InvalidArgument = 3,
    UnknownPath = 4,
    BufferTooSmall = 5,
    ReloadFailed = 6,
    SaveFailed = 7,
}

pub struct FfiDocument {
    config: ConfigDocument,
    last_error: String,
}

impl FfiDocument {
    fn set_error(&mut self, error: impl ToString) {
        self.last_error = error.to_string();
    }

    fn set_warnings(&mut self) {
        self.last_error = self
            .config
            .warnings()
            .iter()
            .map(|warning| format!("{}: {}", warning.path, warning.message))
            .collect::<Vec<_>>()
            .join("; ");
    }
}

unsafe fn path_from_ptr(path: *const c_char) -> Result<PathBuf, FfiStatus> {
    if path.is_null() {
        return Err(FfiStatus::InvalidArgument);
    }
    // SAFETY: The caller owns the NUL-terminated string for the duration of the call.
    let path = unsafe { CStr::from_ptr(path) }
        .to_str()
        .map_err(|_| FfiStatus::InvalidArgument)?;
    Ok(PathBuf::from(path))
}

unsafe fn string_from_ptr(value: *const c_char) -> Result<String, FfiStatus> {
    if value.is_null() {
        return Err(FfiStatus::InvalidArgument);
    }
    // SAFETY: The caller owns the NUL-terminated string for the duration of the call.
    unsafe { CStr::from_ptr(value) }
        .to_str()
        .map(str::to_owned)
        .map_err(|_| FfiStatus::InvalidArgument)
}

unsafe fn write_bytes(output: *mut c_char, capacity: usize, bytes: &[u8]) -> Result<(), FfiStatus> {
    if output.is_null() || capacity == 0 {
        return Err(FfiStatus::InvalidArgument);
    }
    if bytes.len() + 1 > capacity {
        return Err(FfiStatus::BufferTooSmall);
    }
    // SAFETY: Capacity was checked and the regions cannot overlap.
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), output.cast::<u8>(), bytes.len());
        *output.add(bytes.len()) = 0;
    }
    Ok(())
}

/// Opens and validates the complete configuration document.
///
/// # Safety
/// `path` is a NUL-terminated UTF-8 path and `out_document` is writable.
pub unsafe fn open(path: *const c_char, out_document: *mut *mut FfiDocument) -> FfiStatus {
    if out_document.is_null() {
        return FfiStatus::InvalidArgument;
    }
    // Leave output predictably null on every failure.
    unsafe { *out_document = ptr::null_mut() };
    // SAFETY: Forwarding the documented ABI contract.
    let path = match unsafe { path_from_ptr(path) } {
        Ok(path) => path,
        Err(status) => return status,
    };
    let config = ConfigDocument::open(path);
    let status = match config.state() {
        OpenState::Valid => FfiStatus::Ok,
        OpenState::MissingDefaults => FfiStatus::MissingDefaults,
        OpenState::InvalidDefaults => FfiStatus::InvalidDefaults,
    };
    let last_error = config.diagnostic().map(str::to_owned).unwrap_or_else(|| {
        config
            .warnings()
            .iter()
            .map(|warning| format!("{}: {}", warning.path, warning.message))
            .collect::<Vec<_>>()
            .join("; ")
    });
    let document = Box::new(FfiDocument { config, last_error });
    // SAFETY: out_document was checked above; ownership transfers to the caller.
    unsafe { *out_document = Box::into_raw(document) };
    status
}

/// Closes a document returned by [`open`].
///
/// # Safety
/// `document` must be null or an unclosed pointer returned by [`open`].
pub unsafe fn close(document: *mut FfiDocument) {
    if !document.is_null() {
        // SAFETY: Ownership is returned exactly once by the caller.
        drop(unsafe { Box::from_raw(document) });
    }
}

/// Gets a numeric runtime mapping without modifying `out_value` on failure.
///
/// # Safety
/// All pointers obey their C ABI contracts for the duration of the call.
pub unsafe fn get_number(document: *const FfiDocument, path: *const c_char, out_value: *mut f64) -> FfiStatus {
    if document.is_null() || out_value.is_null() {
        return FfiStatus::InvalidArgument;
    }
    // SAFETY: Pointers were checked above.
    let path = match unsafe { string_from_ptr(path) } {
        Ok(path) => path,
        Err(status) => return status,
    };
    // SAFETY: The caller retains a live immutable document handle.
    let document = unsafe { &*document };
    let Some(value) = document.config.get_number(&path) else {
        return FfiStatus::UnknownPath;
    };
    // SAFETY: out_value was checked and is only assigned on success.
    unsafe { *out_value = value };
    FfiStatus::Ok
}

/// Sets a numeric runtime mapping.
///
/// # Safety
/// All pointers obey their C ABI contracts for the duration of the call.
pub unsafe fn set_number(document: *mut FfiDocument, path: *const c_char, value: f64) -> FfiStatus {
    if document.is_null() {
        return FfiStatus::InvalidArgument;
    }
    // SAFETY: Pointers were checked above.
    let path = match unsafe { string_from_ptr(path) } {
        Ok(path) => path,
        Err(status) => return status,
    };
    // SAFETY: The caller owns the mutable document handle on one thread.
    let document = unsafe { &mut *document };
    match document.config.set_number(&path, value) {
        Ok(()) => {
            document.set_warnings();
            FfiStatus::Ok
        }
        Err(error) => {
            document.set_error(error);
            FfiStatus::UnknownPath
        }
    }
}

/// Gets a UTF-8 string without truncation.
///
/// # Safety
/// All pointers obey their C ABI contracts for the duration of the call.
pub unsafe fn get_string(
    document: *const FfiDocument,
    path: *const c_char,
    output: *mut c_char,
    capacity: usize,
) -> FfiStatus {
    if document.is_null() {
        return FfiStatus::InvalidArgument;
    }
    // SAFETY: Forwarding the documented pointer contracts.
    let path = match unsafe { string_from_ptr(path) } {
        Ok(path) => path,
        Err(status) => return status,
    };
    // SAFETY: The caller retains a live immutable document handle.
    let document = unsafe { &*document };
    let Some(value) = document.config.get_string(&path) else {
        return FfiStatus::UnknownPath;
    };
    // SAFETY: Forwarding the documented output contract.
    match unsafe { write_bytes(output, capacity, value.as_bytes()) } {
        Ok(()) => FfiStatus::Ok,
        Err(status) => status,
    }
}

/// Sets a UTF-8 string.
///
/// # Safety
/// All pointers obey their C ABI contracts for the duration of the call.
pub unsafe fn set_string(document: *mut FfiDocument, path: *const c_char, value: *const c_char) -> FfiStatus {
    if document.is_null() {
        return FfiStatus::InvalidArgument;
    }
    // SAFETY: Forwarding the documented pointer contracts.
    let path = match unsafe { string_from_ptr(path) } {
        Ok(path) => path,
        Err(status) => return status,
    };
    let value = match unsafe { string_from_ptr(value) } {
        Ok(value) => value,
        Err(status) => return status,
    };
    // SAFETY: The caller owns the mutable document handle on one thread.
    let document = unsafe { &mut *document };
    match document.config.set_string(&path, &value) {
        Ok(()) => {
            document.set_warnings();
            FfiStatus::Ok
        }
        Err(error) => {
            document.set_error(error);
            FfiStatus::UnknownPath
        }
    }
}

/// Puts a post shader into the player's chain or takes it out ([`ConfigDocument::set_shader_in_chain`]).
/// The next save writes it.
///
/// # Safety
/// `document` must be null or an open document, and `name` null or a NUL-terminated string.
pub unsafe fn set_shader_in_chain(document: *mut FfiDocument, name: *const c_char, wanted: bool) -> FfiStatus {
    if document.is_null() {
        return FfiStatus::InvalidArgument;
    }
    // SAFETY: Forwarding the documented pointer contracts.
    let name = match unsafe { string_from_ptr(name) } {
        Ok(name) if !name.is_empty() => name,
        Ok(_) => return FfiStatus::InvalidArgument,
        Err(status) => return status,
    };
    // SAFETY: The caller owns the mutable document handle on one thread.
    let document = unsafe { &mut *document };
    match document.config.set_shader_in_chain(&name, wanted) {
        Ok(_) => FfiStatus::Ok,
        Err(error) => {
            document.set_error(error);
            FfiStatus::InvalidArgument
        }
    }
}

/// Renders a legacy double-NUL-terminated line buffer without truncation.
///
/// # Safety
/// All pointers obey their C ABI contracts for the duration of the call.
pub unsafe fn get_lines(
    document: *const FfiDocument,
    path: *const c_char,
    output: *mut c_char,
    capacity: usize,
) -> FfiStatus {
    if document.is_null() || output.is_null() || capacity == 0 {
        return FfiStatus::InvalidArgument;
    }
    // SAFETY: Forwarding the documented pointer contracts.
    let path = match unsafe { string_from_ptr(path) } {
        Ok(path) => path,
        Err(status) => return status,
    };
    // SAFETY: The caller retains a live immutable document handle.
    let document = unsafe { &*document };
    let Some(lines) = document.config.get_lines(&path) else {
        return FfiStatus::UnknownPath;
    };
    let content_bytes = lines.iter().map(|line| line.len() + 1).sum::<usize>();
    let required = content_bytes + if content_bytes == 0 { 2 } else { 1 };
    if required > capacity {
        return FfiStatus::BufferTooSmall;
    }
    let mut cursor = 0;
    for line in lines {
        // SAFETY: required was checked and line bytes do not overlap output.
        unsafe {
            ptr::copy_nonoverlapping(line.as_ptr(), output.add(cursor).cast::<u8>(), line.len());
            cursor += line.len();
            *output.add(cursor) = 0;
            cursor += 1;
        }
    }
    // SAFETY: required includes this final terminator.
    unsafe {
        *output.add(cursor) = 0;
        if cursor == 0 {
            *output.add(1) = 0;
        }
    };
    FfiStatus::Ok
}

/// Writes the setup program's switch of the automatic distances (`gui.auto_distances`, 1 for
/// on) and its mode (`gui.auto_distance_mode`, at most 2) as the document holds them. The
/// game menu shows them and reads no other `gui.*` key, so `get_number` does not cover them.
/// Nothing is written on a failure.
///
/// # Safety
/// `document` is null or a live document handle; `out_enabled` and `out_mode` are null or
/// writable for one `u32` each.
pub unsafe fn auto_distance_state(document: *const FfiDocument, out_enabled: *mut u32, out_mode: *mut u32) -> FfiStatus {
    if document.is_null() || out_enabled.is_null() || out_mode.is_null() {
        return FfiStatus::InvalidArgument;
    }
    // SAFETY: The caller retains a live immutable document handle.
    let gui = &unsafe { &*document }.config.settings().gui;
    // SAFETY: Both output pointers were checked above.
    unsafe {
        *out_enabled = u32::from(gui.auto_distances);
        *out_mode = u32::from(gui.auto_distance_mode.min(2));
    }
    FfiStatus::Ok
}

/// `render.pbr_materials`, for the plugin (`MGE_PbrMaterials` of d3d8). False without a document.
///
/// # Safety
/// `document` is null or a live document handle.
pub unsafe fn pbr_materials(document: *const FfiDocument) -> bool {
    // SAFETY: The caller retains a live immutable document handle, or gives null.
    unsafe { document.as_ref() }.is_some_and(|document| document.config.settings().render.pbr_materials)
}

/// The id of `runtime.custom_camera` in the game menu's `MGE_MenuSettingGet` and
/// `MGE_MenuSettingSet` (d3d8 apiffi.cpp).
pub const MENU_SETTING_CUSTOM_CAMERA: u32 = 0;
/// The id of `distant_land.grass.interior_wind` in the same pair.
pub const MENU_SETTING_INTERIOR_WIND: u32 = 1;
/// The id of `distant_land.shadows.cast_characters` in the same pair.
pub const MENU_SETTING_SHADOW_CAST_CHARACTERS: u32 = 2;
/// The id of `distant_land.shadows.cast_objects` in the same pair.
pub const MENU_SETTING_SHADOW_CAST_OBJECTS: u32 = 3;
/// The id of `distant_land.shadows.cast_terrain` in the same pair.
pub const MENU_SETTING_SHADOW_CAST_TERRAIN: u32 = 4;
/// The id of `distant_land.shadows.actor_distance` in the same pair.
pub const MENU_SETTING_SHADOW_ACTOR_DISTANCE: u32 = 5;
/// The id of `distant_land.per_pixel_light_fade` in the same pair.
pub const MENU_SETTING_PER_PIXEL_LIGHT_FADE: u32 = 6;
/// The id of `distant_land.per_pixel_light_fade_radius` in the same pair.
pub const MENU_SETTING_PER_PIXEL_LIGHT_FADE_RADIUS: u32 = 7;
/// The id of `render.tone_curve` in the same pair.
pub const MENU_SETTING_TONE_CURVE: u32 = 8;
/// The id of `distant_land.water.dynamic_ripples` in the same pair.
pub const MENU_SETTING_DYNAMIC_RIPPLES: u32 = 9;
/// The id of `distant_land.water.blur_contact_hardening` in the same pair.
pub const MENU_SETTING_BLUR_CONTACT_HARDENING: u32 = 10;
/// The id of `distant_land.water.volume_reflection_cells` in the same pair.
pub const MENU_SETTING_VOLUME_REFLECTION_CELLS: u32 = 11;
/// The id of `distant_land.water.volume_shadows` in the same pair.
pub const MENU_SETTING_VOLUME_SHADOWS: u32 = 12;
/// The id of `distant_land.water.volume_point_lights` in the same pair.
pub const MENU_SETTING_VOLUME_POINT_LIGHTS: u32 = 13;
/// The id of `distant_land.water.volume_caustics` in the same pair.
pub const MENU_SETTING_VOLUME_CAUSTICS: u32 = 14;
/// The id of `distant_land.grass.distance` in the same pair.
pub const MENU_SETTING_GRASS_DISTANCE: u32 = 15;
/// The id of `render.bloom_ignores_weather` in the same pair.
pub const MENU_SETTING_BLOOM_IGNORES_WEATHER: u32 = 16;
/// The id of `distant_land.grass.clearance` in the same pair. 17 is for `runtime.skip_door_fade`.
pub const MENU_SETTING_GRASS_CLEARANCE: u32 = 18;
/// The id of `distant_land.grass.clearance_variation` in the same pair.
pub const MENU_SETTING_GRASS_CLEARANCE_VARIATION: u32 = 19;

/// The value that the game menu may set for the setting `id`, from the value it asks for: 0 or
/// 1 for a switch (on for any value but 0), a number clamped to its schema range, and the number
/// of a tone curve. `None` for an unknown id, an unknown curve or a value that is not a number; the
/// setting then keeps its value.
pub fn menu_setting_value(id: u32, value: f32) -> Option<f32> {
    if value.is_nan() {
        return None;
    }
    match id {
        MENU_SETTING_CUSTOM_CAMERA
        | MENU_SETTING_SHADOW_CAST_CHARACTERS
        | MENU_SETTING_SHADOW_CAST_OBJECTS
        | MENU_SETTING_SHADOW_CAST_TERRAIN
        | MENU_SETTING_PER_PIXEL_LIGHT_FADE
        | MENU_SETTING_DYNAMIC_RIPPLES
        | MENU_SETTING_BLUR_CONTACT_HARDENING
        | MENU_SETTING_VOLUME_SHADOWS
        | MENU_SETTING_VOLUME_POINT_LIGHTS
        | MENU_SETTING_VOLUME_CAUSTICS
        | MENU_SETTING_BLOOM_IGNORES_WEATHER => Some(if value != 0.0 { 1.0 } else { 0.0 }),
        MENU_SETTING_INTERIOR_WIND => {
            let (min, max) = crate::GRASS_INTERIOR_WIND_RANGE;
            Some(value.clamp(min, max))
        }
        MENU_SETTING_GRASS_DISTANCE => {
            let (min, max) = crate::GRASS_DISTANCE_RANGE;
            Some(value.clamp(min, max))
        }
        MENU_SETTING_GRASS_CLEARANCE => {
            let (min, max) = crate::GRASS_CLEARANCE_RANGE;
            Some(value.clamp(min, max))
        }
        MENU_SETTING_GRASS_CLEARANCE_VARIATION => {
            let (min, max) = crate::GRASS_CLEARANCE_VARIATION_RANGE;
            Some(value.clamp(min, max))
        }
        MENU_SETTING_SHADOW_ACTOR_DISTANCE => {
            let (min, max) = crate::SHADOW_ACTOR_DISTANCE_RANGE;
            Some(value.clamp(min, max))
        }
        MENU_SETTING_PER_PIXEL_LIGHT_FADE_RADIUS => {
            let (min, max) = crate::PER_PIXEL_LIGHT_FADE_RADIUS_RANGE;
            Some(value.clamp(min, max))
        }
        MENU_SETTING_VOLUME_REFLECTION_CELLS => {
            let (min, max) = crate::VOLUME_REFLECTION_CELLS_RANGE;
            Some(value.clamp(min, max))
        }
        MENU_SETTING_TONE_CURVE => (value >= 0.0 && value.fract() == 0.0)
            .then_some(value)
            .filter(|value| crate::ToneCurve::from_runtime(*value as u32).is_some()),
        _ => None,
    }
}

/// Transactionally reloads a repaired/changed live document.
///
/// # Safety
/// `document` is a live mutable handle owned by the calling thread.
pub unsafe fn reload(document: *mut FfiDocument) -> FfiStatus {
    if document.is_null() {
        return FfiStatus::InvalidArgument;
    }
    // SAFETY: The caller owns the mutable document handle on one thread.
    let document = unsafe { &mut *document };
    match document.config.reload() {
        Ok(()) => {
            document.set_warnings();
            FfiStatus::Ok
        }
        Err(error) => {
            document.set_error(error);
            FfiStatus::ReloadFailed
        }
    }
}

/// Saves runtime-owned forced paths, refusing a stale document revision.
///
/// # Safety
/// `document` is a live mutable handle owned by the calling thread.
pub unsafe fn save(document: *mut FfiDocument) -> FfiStatus {
    if document.is_null() {
        return FfiStatus::InvalidArgument;
    }
    // SAFETY: The caller owns the mutable document handle on one thread.
    let document = unsafe { &mut *document };
    match document.config.save() {
        Ok(()) => {
            document.set_warnings();
            FfiStatus::Ok
        }
        Err(error) => {
            document.set_error(error);
            FfiStatus::SaveFailed
        }
    }
}

/// Returns 1 only while first-run creation is still permitted.
///
/// # Safety
/// `document` is a live immutable handle.
pub unsafe fn needs_creation(document: *const FfiDocument) -> u32 {
    if document.is_null() {
        return 0;
    }
    // SAFETY: The caller retains a live immutable document handle.
    u32::from(unsafe { &*document }.config.needs_creation())
}

/// Writes the automatic distances of `mode` (the value of `gui.auto_distance_mode`) for the
/// player's inputs to `out_values`. It reads no document and sets nothing else. `out_values`
/// is not changed on a failure.
///
/// # Safety
/// `out_values` is null or writable for one `AutoDistances`.
pub unsafe fn auto_distances(
    mode: u32,
    draw_distance: f32,
    above_water_fog_start: f32,
    above_water_fog_end: f32,
    out_values: *mut AutoDistances,
) -> FfiStatus {
    let inputs = [draw_distance, above_water_fog_start, above_water_fog_end];
    if out_values.is_null() || !inputs.iter().all(|input| input.is_finite()) {
        return FfiStatus::InvalidArgument;
    }
    let Some(mode) = AutoDistanceMode::from_index(mode) else {
        return FfiStatus::InvalidArgument;
    };
    let mut distant = DistantLandSettings::default();
    distant.draw_distance = draw_distance;
    distant.fog.above_water_start = above_water_fog_start;
    distant.fog.above_water_end = above_water_fog_end;
    // SAFETY: out_values was checked above.
    unsafe { *out_values = AutoDistances::derive(mode, &distant) };
    FfiStatus::Ok
}

/// Copies the handle-local diagnostic without truncation.
///
/// # Safety
/// All pointers obey their C ABI contracts for the duration of the call.
pub unsafe fn last_error(document: *const FfiDocument, output: *mut c_char, capacity: usize) -> FfiStatus {
    if document.is_null() {
        return FfiStatus::InvalidArgument;
    }
    // SAFETY: The caller retains a live immutable document handle.
    let document = unsafe { &*document };
    // SAFETY: Forwarding the documented output contract.
    match unsafe { write_bytes(output, capacity, document.last_error.as_bytes()) } {
        Ok(()) => FfiStatus::Ok,
        Err(status) => status,
    }
}
