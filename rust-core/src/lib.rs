mod asset_loader;
mod audio_engine;
mod gameplay;
mod input;
mod logger;
mod renderer;

use std::ffi::CString;
use std::os::raw::{c_char, c_int};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jdouble, jfloat, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;

use asset_loader::{AssetLoader, AssetScanSummary, ModMetadata};
use audio_engine::AudioEngine;
use gameplay::GameplayState;
use input::{
    GESTURE_SWIPE_DOWN, GESTURE_SWIPE_LEFT, GESTURE_SWIPE_RIGHT, GESTURE_SWIPE_UP,
    GESTURE_TAP_CONFIRM,
};
use renderer::{Renderer, ScreenState};

const ANDROID_LOG_INFO: c_int = 4;

#[link(name = "log")]
extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

fn log_info(msg: &str) {
    if let (Ok(tag), Ok(text)) = (CString::new("fnf_core"), CString::new(msg)) {
        unsafe {
            __android_log_write(ANDROID_LOG_INFO, tag.as_ptr(), text.as_ptr());
        }
    }
}

struct EngineState {
    paused: bool,
    frame_count: u64,
    last_frame_instant: Instant,
    assets_dir: Option<PathBuf>,
    mods_dir: Option<PathBuf>,
    discovered_mods: Vec<ModMetadata>,
    active_mods: Vec<String>,
    last_scan: Option<AssetScanSummary>,
    audio: AudioEngine,
    gameplay: GameplayState,
    renderer: Renderer,
}

static ENGINE_STATE: Mutex<Option<EngineState>> = Mutex::new(None);

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeInit(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if guard.is_none() {
            *guard = Some(EngineState {
                paused: false,
                frame_count: 0,
                last_frame_instant: Instant::now(),
                assets_dir: None,
                mods_dir: None,
                discovered_mods: Vec::new(),
                active_mods: Vec::new(),
                last_scan: None,
                audio: AudioEngine::new(),
                gameplay: GameplayState::new(),
                renderer: Renderer::new(),
            });
            log_info("Rust core initialized (GLES 3.0 + BYOA + Audio + Input + Gameplay)");
        } else {
            log_info("Rust core already alive in RAM");
        }
    }

    let message = "fnf_core ready (Gameplay V-Slice + 60 FPS)";
    match env.new_string(message) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeOnTouch(
    _env: JNIEnv,
    _class: JClass,
    action: jint,
    pointer_id: jint,
    norm_x: jfloat,
    norm_y: jfloat,
) {
    input::handle_touch(action, pointer_id, norm_x, norm_y);
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeSetHitboxBottomOnly(
    _env: JNIEnv,
    _class: JClass,
    bottom_only: jboolean,
) {
    input::set_hitbox_bottom_only(bottom_only == JNI_TRUE);
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeSetAssetsDir(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) {
    let dir: String = match env.get_string(&path) {
        Ok(s) => s.into(),
        Err(e) => {
            asset_loader::log_error(&format!("Gagal membaca path aset dari Kotlin: {}", e));
            return;
        }
    };

    log_info(&format!("BYOA assets path set: {}", dir));
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            let base = PathBuf::from(&dir);
            // Siapkan path audio Game Over resmi bila tersedia di BYOA
            state.gameplay.loss_sfx_path = Some(base.join("sounds/fnf_loss_sfx.ogg").to_string_lossy().into_owned());
            state.gameplay.game_over_music_path = Some(base.join("music/gameOver.ogg").to_string_lossy().into_owned());
            state.gameplay.game_over_end_path = Some(base.join("music/gameOverEnd.ogg").to_string_lossy().into_owned());
            state.assets_dir = Some(base);
        }
    }
}


#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeClearApkSources(
    _env: JNIEnv,
    _class: JClass,
) {
    asset_loader::clear_apk_sources();
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeAddApkPath(
    mut env: JNIEnv,
    _class: JClass,
    apk_path: JString,
) -> jboolean {
    let path: String = match env.get_string(&apk_path) {
        Ok(s) => s.into(),
        Err(_) => return JNI_FALSE,
    };
    match asset_loader::add_apk_path(&path) {
        Ok(_) => JNI_TRUE,
        Err(e) => {
            asset_loader::log_error(&format!("nativeAddApkPath gagal: {}", e));
            JNI_FALSE
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeAddApkFd(
    mut env: JNIEnv,
    _class: JClass,
    fd: jint,
    label: JString,
) -> jboolean {
    let lbl: String = env
        .get_string(&label)
        .ok()
        .map(|s| s.into())
        .unwrap_or_else(|| format!("fd:{}", fd));
    #[cfg(unix)]
    {
        match asset_loader::add_apk_fd(fd as std::os::unix::io::RawFd, &lbl) {
            Ok(_) => JNI_TRUE,
            Err(e) => {
                asset_loader::log_error(&format!("nativeAddApkFd gagal: {}", e));
                JNI_FALSE
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (fd, lbl);
        JNI_FALSE
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeGetApkSourcesSummary(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let summary = asset_loader::apk_sources_summary();
    env.new_string(summary)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeScanAssets(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let assets_dir = ENGINE_STATE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|s| s.assets_dir.clone()));

    let dir = match assets_dir {
        Some(d) => d,
        None if asset_loader::has_apk_sources() => PathBuf::new(),
        None => {
            let msg = "BYOA assets path/APK belum di-set oleh Kotlin";
            asset_loader::log_error(msg);
            return env
                .new_string(msg)
                .map(|s| s.into_raw())
                .unwrap_or(std::ptr::null_mut());
        }
    };

    let loader = AssetLoader::new(&dir);
    let reply = match loader.scan() {
        Ok(summary) => {
            let text = format!(
                "BYOA OK: json={}, xml={}, png={}",
                summary.json_count, summary.xml_count, summary.png_count
            );
            if let Ok(mut guard) = ENGINE_STATE.lock() {
                if let Some(state) = guard.as_mut() {
                    state.last_scan = Some(summary);
                }
            }
            text
        }
        Err(e) => format!("BYOA ERROR: {}", e),
    };

    env.new_string(reply)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeLoadChartAndPlay(
    mut env: JNIEnv,
    _class: JClass,
    chart_rel_path: JString,
    difficulty: JString,
    inst_path: JString,
    voices_path: JString,
) -> jboolean {
    let chart_rel: String = match env.get_string(&chart_rel_path) {
        Ok(s) => s.into(),
        Err(_) => return JNI_FALSE,
    };
    let diff: String = env
        .get_string(&difficulty)
        .ok()
        .map(|s| s.into())
        .unwrap_or_else(|| "normal".to_string());
    let inst_str: String = match env.get_string(&inst_path) {
        Ok(s) => s.into(),
        Err(_) => return JNI_FALSE,
    };
    let voices_str: Option<String> = if voices_path.is_null() {
        None
    } else {
        env.get_string(&voices_path)
            .ok()
            .map(|s| {
                let v: String = s.into();
                v
            })
            .filter(|v| !v.is_empty())
    };

    let mut ok = false;
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            if let Some(ref root) = state.assets_dir {
                let loader = AssetLoader::with_mods(root, state.mods_dir.as_deref(), &state.active_mods);
                if let Ok(chart) = loader.load_song_chart(&chart_rel) {
                    state.gameplay.load_chart(&chart, &diff);
                }
            }
            state.gameplay.last_inst_path = Some(inst_str.clone());
            state.gameplay.last_voices_path = voices_str.clone();
            state.renderer.request_screen_and_week(ScreenState::Gameplay, state.renderer.active_week);
            if state
                .audio
                .play_song(Path::new(&inst_str), voices_str.as_deref().map(Path::new))
                .is_ok()
            {
                ok = true;
            }
        }
    }

    if ok { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeSetScreen(
    _env: JNIEnv,
    _class: JClass,
    screen_index: jint,
) {
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            let next = ScreenState::from_int(screen_index);
            let week = state.renderer.active_week;
            state.renderer.request_screen_and_week(next, week);
            state.renderer.menu_selected = 0;
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeSetActiveWeek(
    _env: JNIEnv,
    _class: JClass,
    week_id: jint,
) {
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            let next_week = week_id.max(0) as u32;
            let screen = state.renderer.screen;
            state.renderer.request_screen_and_week(screen, next_week);
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeGetPerfStats(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let text = ENGINE_STATE
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref().map(|s| {
                format!(
                    "draws={}, quads={}, tex={}, vram_kb={}, score={}, combo={}, miss={}",
                    s.renderer.last_draw_calls,
                    s.renderer.last_quads,
                    s.renderer.cached_texture_count(),
                    s.renderer.vram_used_kb(),
                    s.gameplay.score,
                    s.gameplay.combo,
                    s.gameplay.misses
                )
            })
        })
        .unwrap_or_else(|| "unavailable".to_string());

    env.new_string(text)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeSetHealth(
    _env: JNIEnv,
    _class: JClass,
    health: jfloat,
) {
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            let h = health.clamp(0.0, 2.0);
            state.gameplay.health = h;
            state.renderer.health = h;
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeSetDownscroll(
    _env: JNIEnv,
    _class: JClass,
    enabled: jboolean,
) {
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.renderer.downscroll = enabled == JNI_TRUE;
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativePlaySong(
    mut env: JNIEnv,
    _class: JClass,
    inst_path: JString,
    voices_path: JString,
) -> jboolean {
    let inst_str: String = match env.get_string(&inst_path) {
        Ok(s) => s.into(),
        Err(_) => return JNI_FALSE,
    };

    let voices_str: Option<String> = if voices_path.is_null() {
        None
    } else {
        env.get_string(&voices_path)
            .ok()
            .map(|s| {
                let v: String = s.into();
                v
            })
            .filter(|v| !v.is_empty())
    };

    let mut ok = false;
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.gameplay.last_inst_path = Some(inst_str.clone());
            state.gameplay.last_voices_path = voices_str.clone();
            match state.audio.play_song(
                Path::new(&inst_str),
                voices_str.as_deref().map(Path::new),
            ) {
                Ok(()) => ok = true,
                Err(e) => asset_loader::log_error(&format!("Audio play_song error: {}", e)),
            }
        }
    }

    if ok { JNI_TRUE } else { JNI_FALSE }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativePauseSong(
    _env: JNIEnv,
    _class: JClass,
) {
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.audio.pause();
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeResumeSong(
    _env: JNIEnv,
    _class: JClass,
) {
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.audio.resume();
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeStopSong(
    _env: JNIEnv,
    _class: JClass,
) {
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.audio.stop();
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeGetSongPositionMs(
    _env: JNIEnv,
    _class: JClass,
) -> jdouble {
    ENGINE_STATE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.audio.get_song_position_ms()))
        .unwrap_or(0.0)
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeOnSurfaceCreated(
    _env: JNIEnv,
    _class: JClass,
) {
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.renderer.init_gl();
            state.last_frame_instant = Instant::now();
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeOnSurfaceChanged(
    _env: JNIEnv,
    _class: JClass,
    width: jint,
    height: jint,
) {
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.renderer.resize(width, height);
        }
    }
    log_info(&format!("Surface changed: {}x{}", width, height));
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeOnDrawFrame(
    _env: JNIEnv,
    _class: JClass,
) {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Ok(mut guard) = ENGINE_STATE.lock() {
            if let Some(state) = guard.as_mut() {
                let now = Instant::now();
                let dt = now
                    .duration_since(state.last_frame_instant)
                    .as_secs_f32()
                    .clamp(0.0, 0.1);
                state.last_frame_instant = now;

                if !state.paused {
                    state.frame_count = state.frame_count.saturating_add(1);
                    if state.renderer.screen == ScreenState::Gameplay {
                        state.gameplay.update(dt, &mut state.audio);
                        state.renderer.health = state.gameplay.health;
                    } else {
                        process_menu_gestures(&mut state.renderer);
                    }
                }

                let song_pos_ms = state.audio.get_song_position_ms();
                let gp_ref = if state.renderer.screen == ScreenState::Gameplay {
                    Some(&state.gameplay)
                } else {
                    None
                };
                state.renderer.render_frame(
                    dt,
                    state.assets_dir.as_deref(),
                    state.mods_dir.as_deref(),
                    &state.active_mods,
                    gp_ref,
                    song_pos_ms,
                );
            }
        }
    }));

    if result.is_err() {
        logger::log_error("Frame panic tertangkap oleh catch_unwind (cek crash_log.txt)");
    }
}

fn process_menu_gestures(renderer: &mut Renderer) {
    let g = input::take_gestures();
    if g == 0 {
        return;
    }

    match renderer.screen {
        ScreenState::Title => {
            if (g & GESTURE_TAP_CONFIRM) != 0 {
                renderer.unload_unused_for_screen(ScreenState::MainMenu, renderer.active_week);
                renderer.menu_selected = 0;
            }
        }
        ScreenState::MainMenu => {
            let max_items = 4usize;
            if (g & GESTURE_SWIPE_UP) != 0 {
                renderer.menu_selected = (renderer.menu_selected + max_items - 1) % max_items;
            } else if (g & GESTURE_SWIPE_DOWN) != 0 {
                renderer.menu_selected = (renderer.menu_selected + 1) % max_items;
            } else if (g & GESTURE_TAP_CONFIRM) != 0 {
                let next = match renderer.menu_selected {
                    0 => ScreenState::StoryMode,
                    1 => ScreenState::Freeplay,
                    _ => ScreenState::MainMenu,
                };
                if next != renderer.screen {
                    renderer.unload_unused_for_screen(next, renderer.active_week);
                    renderer.menu_selected = 0;
                }
            }
        }
        ScreenState::StoryMode => {
            let max_weeks = 3usize;
            if (g & GESTURE_SWIPE_LEFT) != 0 {
                renderer.unload_unused_for_screen(ScreenState::MainMenu, renderer.active_week);
                renderer.menu_selected = 0;
            } else if (g & GESTURE_SWIPE_UP) != 0 {
                renderer.menu_selected = (renderer.menu_selected + max_weeks - 1) % max_weeks;
            } else if (g & GESTURE_SWIPE_DOWN) != 0 {
                renderer.menu_selected = (renderer.menu_selected + 1) % max_weeks;
            } else if (g & GESTURE_TAP_CONFIRM) != 0 {
                let week = renderer.menu_selected as u32;
                renderer.unload_unused_for_screen(ScreenState::Gameplay, week);
            }
        }
        ScreenState::Freeplay => {
            let max_songs = 4usize;
            if (g & GESTURE_SWIPE_LEFT) != 0 {
                renderer.unload_unused_for_screen(ScreenState::MainMenu, renderer.active_week);
                renderer.menu_selected = 0;
            } else if (g & GESTURE_SWIPE_UP) != 0 {
                renderer.menu_selected = (renderer.menu_selected + max_songs - 1) % max_songs;
            } else if (g & GESTURE_SWIPE_DOWN) != 0 {
                renderer.menu_selected = (renderer.menu_selected + 1) % max_songs;
            } else if (g & GESTURE_TAP_CONFIRM) != 0 || (g & GESTURE_SWIPE_RIGHT) != 0 {
                let week = renderer.menu_selected as u32;
                renderer.unload_unused_for_screen(ScreenState::Gameplay, week);
            }
        }
        ScreenState::Mods => {
            if (g & GESTURE_SWIPE_LEFT) != 0 {
                renderer.unload_unused_for_screen(ScreenState::MainMenu, renderer.active_week);
                renderer.menu_selected = 0;
            } else if (g & GESTURE_SWIPE_UP) != 0 && renderer.menu_selected > 0 {
                renderer.menu_selected -= 1;
            } else if (g & GESTURE_SWIPE_DOWN) != 0 {
                renderer.menu_selected += 1;
            }
        }
        ScreenState::Gameplay => {}
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeOnPause(
    _env: JNIEnv,
    _class: JClass,
) {
    input::reset_all();
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.paused = true;
            state.audio.pause();
            log_info(&format!(
                "Paused (state kept in RAM, frame_count={}, song_pos_ms={:.2}, vram_kb={})",
                state.frame_count,
                state.audio.get_song_position_ms(),
                state.renderer.vram_used_kb()
            ));
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeOnResume(
    _env: JNIEnv,
    _class: JClass,
) {
    input::reset_all();
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.paused = false;
            state.last_frame_instant = Instant::now();
            state.audio.resume();
            log_info(&format!(
                "Resumed (frame_count={}, song_pos_ms={:.2}, vram_kb={})",
                state.frame_count,
                state.audio.get_song_position_ms(),
                state.renderer.vram_used_kb()
            ));
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeGetFrameCount(
    _env: JNIEnv,
    _class: JClass,
) -> jlong {
    ENGINE_STATE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.frame_count as jlong))
        .unwrap_or(0)
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeOnDestroy(
    _env: JNIEnv,
    _class: JClass,
) {
    input::reset_all();
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(mut state) = guard.take() {
            state.audio.stop();
            state.renderer.destroy_gl();
        }
        log_info("Rust core state destroyed (activity finishing)");
    }
}


#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeSetModsDir(
    mut env: JNIEnv,
    _class: JClass,
    path: JString,
) {
    let dir: String = match env.get_string(&path) {
        Ok(s) => s.into(),
        Err(e) => {
            asset_loader::log_error(&format!("Gagal membaca path mods dari Kotlin: {}", e));
            return;
        }
    };
    log_info(&format!("BYOA mods path set: {}", dir));
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.mods_dir = Some(PathBuf::from(dir));
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeScanMods(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let summary = ENGINE_STATE
        .lock()
        .ok()
        .and_then(|mut g| {
            g.as_mut().map(|s| {
                let assets_ref = s.assets_dir.as_deref().unwrap_or_else(|| Path::new(""));
                let loader = AssetLoader::with_mods(
                    assets_ref,
                    s.mods_dir.as_deref(),
                    &s.active_mods,
                );
                let mods = loader.scan_mods();
                let count = mods.len();
                let titles: Vec<String> = mods
                    .iter()
                    .map(|m| format!("{} ({})", m.title, m.mod_version))
                    .collect();
                s.discovered_mods = mods;
                format!("MODS ({}): {}", count, titles.join(", "))
            })
        })
        .unwrap_or_else(|| "MODS: unavailable".to_string());

    env.new_string(summary)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeSetModEnabled(
    mut env: JNIEnv,
    _class: JClass,
    folder_name: JString,
    enabled: jboolean,
) {
    let name: String = match env.get_string(&folder_name) {
        Ok(s) => s.into(),
        Err(_) => return,
    };
    let is_on = enabled == JNI_TRUE;
    if let Ok(mut guard) = ENGINE_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.active_mods.retain(|m| m != &name);
            if is_on {
                state.active_mods.push(name.clone());
            }
            for m in &mut state.discovered_mods {
                if m.folder_name == name {
                    m.enabled = is_on;
                }
            }
            // Jadwalkan reload cache tekstur aman di GL thread
            let screen = state.renderer.screen;
            let week = state.renderer.active_week;
            state.renderer.request_screen_and_week(screen, week);
            log_info(&format!("Mod '{}' enabled={}", name, is_on));
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeResolveAssetPath(
    mut env: JNIEnv,
    _class: JClass,
    rel_path: JString,
) -> jstring {
    let rel: String = match env.get_string(&rel_path) {
        Ok(s) => s.into(),
        Err(_) => return std::ptr::null_mut(),
    };
    let resolved = ENGINE_STATE
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref().and_then(|s| {
                s.assets_dir.as_deref().map(|root| {
                    let loader = AssetLoader::with_mods(
                        root,
                        s.mods_dir.as_deref(),
                        &s.active_mods,
                    );
                    let p = loader.resolve(&rel);
                    if p.is_file() {
                        p.to_string_lossy().into_owned()
                    } else if asset_loader::has_apk_asset(&rel) {
                        format!("apk://{}", rel)
                    } else {
                        p.to_string_lossy().into_owned()
                    }
                })
            })
        })
        .unwrap_or_default();

    env.new_string(resolved)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}


#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeInitLogger(
    mut env: JNIEnv,
    _class: JClass,
    log_file_path: JString,
) {
    let path: String = match env.get_string(&log_file_path) {
        Ok(s) => s.into(),
        Err(_) => return,
    };
    logger::init(PathBuf::from(path));
}

#[no_mangle]
pub extern "system" fn Java_com_funkin_vslice_NativeBridge_nativeTakeFatalError(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    match logger::take_fatal_error() {
        Some(msg) => env
            .new_string(msg)
            .map(|s| s.into_raw())
            .unwrap_or(std::ptr::null_mut()),
        None => std::ptr::null_mut(),
    }
}
