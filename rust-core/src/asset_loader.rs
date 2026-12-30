use std::collections::HashMap;
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::os::raw::{c_char, c_int, c_uint, c_void};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};


use png::{ColorType, Decoder, Transformations};
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use serde_json::Value;

// ---------------------------------------------------------------------------
// Android logcat helper
// ---------------------------------------------------------------------------
const ANDROID_LOG_INFO: c_int = 4;
const ANDROID_LOG_WARN: c_int = 5;
const ANDROID_LOG_ERROR: c_int = 6;

#[link(name = "log")]
extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

fn log_msg(prio: c_int, msg: &str) {
    if let (Ok(tag), Ok(text)) = (CString::new("fnf_assets"), CString::new(msg)) {
        unsafe {
            __android_log_write(prio, tag.as_ptr(), text.as_ptr());
        }
    }
}

pub fn log_info(msg: &str) {
    log_msg(ANDROID_LOG_INFO, msg);
}

pub fn log_warn(msg: &str) {
    log_msg(ANDROID_LOG_WARN, msg);
    crate::logger::log_warn(msg);
}

pub fn log_error(msg: &str) {
    log_msg(ANDROID_LOG_ERROR, msg);
    crate::logger::log_error(msg);
}

// ---------------------------------------------------------------------------
// OpenGL ES 3.0 FFI for staged/streaming VRAM texture uploads
// ---------------------------------------------------------------------------
const GL_TEXTURE_2D: c_uint = 0x0DE1;
const GL_UNPACK_ALIGNMENT: c_uint = 0x0CF5;
const GL_RGBA: c_uint = 0x1908;
const GL_UNSIGNED_BYTE: c_uint = 0x1401;
const GL_UNSIGNED_SHORT_4_4_4_4: c_uint = 0x8033;
const GL_TEXTURE_MIN_FILTER: c_uint = 0x2801;
const GL_TEXTURE_MAG_FILTER: c_uint = 0x2800;
const GL_TEXTURE_WRAP_S: c_uint = 0x2802;
const GL_TEXTURE_WRAP_T: c_uint = 0x2803;
const GL_LINEAR: c_int = 0x2601;
const GL_CLAMP_TO_EDGE: c_int = 0x812F;

#[link(name = "GLESv3")]
extern "C" {
    fn glGenTextures(n: c_int, textures: *mut c_uint);
    fn glDeleteTextures(n: c_int, textures: *const c_uint);
    fn glBindTexture(target: c_uint, texture: c_uint);
    fn glPixelStorei(pname: c_uint, param: c_int);
    fn glTexParameteri(target: c_uint, pname: c_uint, param: c_int);
    fn glTexImage2D(
        target: c_uint,
        level: c_int,
        internal_format: c_int,
        width: c_int,
        height: c_int,
        border: c_int,
        format: c_uint,
        type_: c_uint,
        pixels: *const c_void,
    );
    fn glTexSubImage2D(
        target: c_uint,
        level: c_int,
        xoffset: c_int,
        yoffset: c_int,
        width: c_int,
        height: c_int,
        format: c_uint,
        type_: c_uint,
        pixels: *const c_void,
    );
}

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------
#[derive(Debug)]
pub enum AssetError {
    MissingAssetsDir(PathBuf),
    Io(std::io::Error),
    Json(serde_json::Error),
    Xml(String),
    Png(String),
}

impl std::fmt::Display for AssetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AssetError::MissingAssetsDir(p) => {
                write!(f, "Folder aset BYOA tidak ditemukan: {}", p.display())
            }
            AssetError::Io(e) => write!(f, "IO error: {}", e),
            AssetError::Json(e) => write!(f, "JSON parse error: {}", e),
            AssetError::Xml(e) => write!(f, "XML Sparrow parse error: {}", e),
            AssetError::Png(e) => write!(f, "PNG decode error: {}", e),
        }
    }
}

impl From<std::io::Error> for AssetError {
    fn from(e: std::io::Error) -> Self {
        AssetError::Io(e)
    }
}

impl From<serde_json::Error> for AssetError {
    fn from(e: serde_json::Error) -> Self {
        AssetError::Json(e)
    }
}

// ---------------------------------------------------------------------------
// Polymod Mod Metadata (_polymod_meta.json)
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Deserialize, Serialize)]
struct RawPolymodMeta {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub contributors: Option<Vec<Value>>,
    #[serde(default)]
    pub api_version: Option<String>,
    #[serde(default)]
    pub mod_version: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ModMetadata {
    pub folder_name: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub mod_version: String,
    pub api_version: String,
    pub enabled: bool,
}

// ---------------------------------------------------------------------------
// FNF V-Slice JSON Data Models
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChartNote {
    #[serde(alias = "t", default)]
    pub time_ms: f64,
    #[serde(alias = "d", default)]
    pub direction: i32,
    #[serde(alias = "l", default)]
    pub length_ms: f64,
    #[serde(alias = "k", default)]
    pub kind: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChartEvent {
    #[serde(alias = "t", default)]
    pub time_ms: f64,
    #[serde(alias = "e", default)]
    pub event_kind: String,
    #[serde(alias = "v", default)]
    pub value: Value,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SongChart {
    #[serde(default)]
    pub version: Option<String>,
    #[serde(alias = "scrollSpeed", default)]
    pub scroll_speed: HashMap<String, f32>,
    #[serde(default)]
    pub events: Vec<ChartEvent>,
    #[serde(default)]
    pub notes: HashMap<String, Vec<ChartNote>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CharacterAnimation {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub offsets: Vec<f32>,
    #[serde(alias = "frameRate", default)]
    pub frame_rate: Option<f32>,
    #[serde(default)]
    pub looped: Option<bool>,
    #[serde(alias = "flipX", default)]
    pub flip_x: Option<bool>,
    #[serde(alias = "flipY", default)]
    pub flip_y: Option<bool>,
    #[serde(alias = "frameIndices", default)]
    pub frame_indices: Option<Vec<i32>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CharacterData {
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(alias = "renderType", default)]
    pub render_type: Option<String>,
    #[serde(alias = "assetPath", default)]
    pub asset_path: String,
    #[serde(default)]
    pub scale: Option<f32>,
    #[serde(alias = "healthIcon", default)]
    pub health_icon: Option<Value>,
    #[serde(alias = "flipX", default)]
    pub flip_x: Option<bool>,
    #[serde(default)]
    pub offsets: Option<Vec<f32>>,
    #[serde(alias = "cameraOffsets", default)]
    pub camera_offsets: Option<Vec<f32>>,
    #[serde(default)]
    pub animations: Vec<CharacterAnimation>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct StageProp {
    #[serde(default)]
    pub name: String,
    #[serde(alias = "assetPath", default)]
    pub asset_path: String,
    #[serde(default)]
    pub position: Vec<f32>,
    #[serde(alias = "zIndex", default)]
    pub z_index: Option<i32>,
    #[serde(default)]
    pub scale: Option<Value>,
    #[serde(default)]
    pub scroll: Option<Vec<f32>>,
    #[serde(default)]
    pub alpha: Option<f32>,
    #[serde(default)]
    pub animations: Option<Vec<CharacterAnimation>>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct StageData {
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(alias = "cameraZoom", default)]
    pub camera_zoom: Option<f32>,
    #[serde(default)]
    pub directory: Option<String>,
    #[serde(default)]
    pub props: Vec<StageProp>,
    #[serde(default)]
    pub characters: Option<Value>,
}

// ---------------------------------------------------------------------------
// Sparrow XML Atlas Models
// ---------------------------------------------------------------------------
#[derive(Debug, Clone)]
pub struct SubTexture {
    pub name: String,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub frame_x: i32,
    pub frame_y: i32,
    pub frame_width: Option<u32>,
    pub frame_height: Option<u32>,
    pub rotated: bool,
}

#[derive(Debug, Clone)]
pub struct SparrowAtlas {
    pub image_path: String,
    pub sub_textures: Vec<SubTexture>,
}

// ---------------------------------------------------------------------------
// OpenGL ES 3.0 Texture Handle & Upload Options
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Copy)]
pub enum PixelFormat {
    #[allow(dead_code)]
    Rgba8,
    Rgba4444,
}

#[derive(Debug, Clone, Copy)]
pub struct TextureUploadConfig {
    pub max_dimension: u32,
    pub band_rows: u32,
    pub format: PixelFormat,
}

impl Default for TextureUploadConfig {
    fn default() -> Self {
        Self {
            max_dimension: 1536,
            band_rows: 64,
            format: PixelFormat::Rgba4444,
        }
    }
}

#[derive(Debug, Clone)]
pub struct GlTexture {
    pub id: c_uint,
    #[allow(dead_code)]
    pub width: u32,
    #[allow(dead_code)]
    pub height: u32,
    pub original_width: u32,
    pub original_height: u32,
    pub approx_vram_bytes: usize,
}

impl GlTexture {
    pub fn release(&mut self) {
        if self.id != 0 {
            let tex_id = self.id;
            unsafe {
                glDeleteTextures(1, &tex_id);
            }
            self.id = 0;
        }
    }
}

// ---------------------------------------------------------------------------
// Asset Scan Summary
// ---------------------------------------------------------------------------
#[derive(Debug, Default, Clone)]
pub struct AssetScanSummary {
    pub exists: bool,
    pub json_count: usize,
    pub xml_count: usize,
    pub png_count: usize,
    pub sample_chart: Option<String>,
    pub sample_character: Option<String>,
    pub sample_stage: Option<String>,
    pub sample_atlas: Option<String>,
}

// ---------------------------------------------------------------------------
// Android NDK AAssetManager (streaming langsung dari assets/ internal APK)
// ---------------------------------------------------------------------------
#[repr(C)]
struct AAssetManager {
    _private: [u8; 0],
}

#[repr(C)]
struct AAsset {
    _private: [u8; 0],
}

#[repr(C)]
struct AAssetDir {
    _private: [u8; 0],
}

#[allow(dead_code)]
const AASSET_MODE_STREAMING: c_int = 2;

#[cfg(target_os = "android")]
#[link(name = "android")]
extern "C" {
    fn AAssetManager_fromJava(env: *mut c_void, asset_manager: *mut c_void) -> *mut AAssetManager;
    fn AAssetManager_open(
        mgr: *mut AAssetManager,
        filename: *const c_char,
        mode: c_int,
    ) -> *mut AAsset;
    fn AAssetManager_openDir(mgr: *mut AAssetManager, dir_name: *const c_char) -> *mut AAssetDir;
    fn AAsset_read(asset: *mut AAsset, buf: *mut c_void, count: usize) -> c_int;
    fn AAsset_close(asset: *mut AAsset);
    fn AAssetDir_getNextFileName(asset_dir: *mut AAssetDir) -> *const c_char;
    fn AAssetDir_close(asset_dir: *mut AAssetDir);
}

struct StoredAssetManager {
    _global_ref: jni::objects::GlobalRef,
    raw_ptr: usize,
}

static ASSET_MANAGER: OnceLock<Mutex<Option<StoredAssetManager>>> = OnceLock::new();

fn am_store() -> &'static Mutex<Option<StoredAssetManager>> {
    ASSET_MANAGER.get_or_init(|| Mutex::new(None))
}

/// Simpan GlobalRef ke android.content.res.AssetManager dan konversi via NDK AAssetManager_fromJava.
pub fn set_asset_manager(
    env: &mut jni::JNIEnv,
    asset_manager: jni::objects::JObject,
) -> Result<(), String> {
    if asset_manager.is_null() {
        return Err("AssetManager null dari Kotlin".to_string());
    }
    let global_ref = env
        .new_global_ref(&asset_manager)
        .map_err(|e| format!("Gagal membuat GlobalRef AssetManager: {}", e))?;

    #[cfg(target_os = "android")]
    let raw_ptr = unsafe {
        let mgr = AAssetManager_fromJava(
            env.get_raw() as *mut c_void,
            global_ref.as_obj().as_raw() as *mut c_void,
        );
        if mgr.is_null() {
            return Err("AAssetManager_fromJava mengembalikan null".to_string());
        }
        mgr as usize
    };
    #[cfg(not(target_os = "android"))]
    let raw_ptr = 0usize;

    if let Ok(mut guard) = am_store().lock() {
        *guard = Some(StoredAssetManager {
            _global_ref: global_ref,
            raw_ptr,
        });
    }
    log_info("NDK AAssetManager initialized (internal APK assets/ ready)");
    crate::logger::log_info("NDK AAssetManager initialized OK");
    Ok(())
}

pub fn has_aasset_manager() -> bool {
    am_store()
        .lock()
        .map(|g| g.as_ref().map(|s| s.raw_ptr != 0).unwrap_or(false))
        .unwrap_or(false)
}

fn raw_asset_manager() -> *mut AAssetManager {
    am_store()
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.raw_ptr as *mut AAssetManager))
        .unwrap_or(std::ptr::null_mut())
}

fn normalize_rel_key(raw: &str) -> String {
    let mut s = raw.replace('\\', "/");
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    while let Some(rest) = s.strip_prefix('/') {
        s = rest.to_string();
    }
    while let Some(rest) = s.strip_prefix("assets/") {
        s = rest.to_string();
    }
    s
}

fn candidate_aasset_keys(rel_path: &str) -> Vec<String> {
    let norm = normalize_rel_key(rel_path);
    let mut keys = Vec::with_capacity(6);
    keys.push(norm.clone());
    if !norm.starts_with("preload/") {
        keys.push(format!("preload/{}", norm));
    }
    if !norm.starts_with("shared/") {
        keys.push(format!("shared/{}", norm));
    }
    if !norm.starts_with("ui/") {
        keys.push(format!("ui/{}", norm));
    }
    if !norm.starts_with("gameplay/") {
        keys.push(format!("gameplay/{}", norm));
    }
    keys.push(format!("assets/{}", norm));
    keys
}

/// Reader streaming langsung dari AAsset (zero-copy seluruh file ke RAM).
pub struct NdkAssetReader {
    asset: *mut AAsset,
}

impl Read for NdkAssetReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.asset.is_null() || buf.is_empty() {
            return Ok(0);
        }
        #[cfg(target_os = "android")]
        {
            let n = unsafe {
                AAsset_read(self.asset, buf.as_mut_ptr() as *mut c_void, buf.len())
            };
            if n < 0 {
                Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "AAsset_read failed",
                ))
            } else {
                Ok(n as usize)
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            Ok(0)
        }
    }
}

impl Drop for NdkAssetReader {
    fn drop(&mut self) {
        #[cfg(target_os = "android")]
        if !self.asset.is_null() {
            unsafe { AAsset_close(self.asset) };
            self.asset = std::ptr::null_mut();
        }
    }
}

#[cfg(target_os = "android")]
fn open_raw_aasset(rel_path: &str) -> Option<*mut AAsset> {
    let mgr = raw_asset_manager();
    if mgr.is_null() {
        return None;
    }
    for key in candidate_aasset_keys(rel_path) {
        if let Ok(c_key) = CString::new(key) {
            let asset = unsafe { AAssetManager_open(mgr, c_key.as_ptr(), AASSET_MODE_STREAMING) };
            if !asset.is_null() {
                return Some(asset);
            }
        }
    }
    None
}

#[cfg(not(target_os = "android"))]
fn open_raw_aasset(_rel_path: &str) -> Option<*mut AAsset> {
    None
}

pub fn has_aasset(rel_path: &str) -> bool {
    if let Some(asset) = open_raw_aasset(rel_path) {
        #[cfg(target_os = "android")]
        unsafe { AAsset_close(asset) };
        let _ = asset;
        true
    } else {
        false
    }
}

pub fn open_aasset_reader(rel_path: &str) -> Option<NdkAssetReader> {
    open_raw_aasset(rel_path).map(|asset| NdkAssetReader { asset })
}

pub fn read_aasset_bytes(rel_path: &str) -> Option<Vec<u8>> {
    let mut reader = open_aasset_reader(rel_path)?;
    let mut buf = Vec::new();
    match reader.read_to_end(&mut buf) {
        Ok(_) => Some(buf),
        Err(e) => {
            log_error(&format!("Gagal baca AAsset '{}': {}", rel_path, e));
            None
        }
    }
}

fn scan_aasset_dir_summary(summary: &mut AssetScanSummary) {
    #[cfg(target_os = "android")]
    {
        let mgr = raw_asset_manager();
        if mgr.is_null() {
            return;
        }
        let dirs = [
            "images",
            "images/characters",
            "images/mainmenu",
            "data",
            "shared/images",
            "preload/images",
            "ui",
            "gameplay",
            "",
        ];
        for dir in dirs {
            let c_dir = match CString::new(dir) {
                Ok(c) => c,
                Err(_) => continue,
            };
            let ad = unsafe { AAssetManager_openDir(mgr, c_dir.as_ptr()) };
            if ad.is_null() {
                continue;
            }
            loop {
                let name_ptr = unsafe { AAssetDir_getNextFileName(ad) };
                if name_ptr.is_null() {
                    break;
                }
                let name = unsafe { std::ffi::CStr::from_ptr(name_ptr) }
                    .to_string_lossy()
                    .to_ascii_lowercase();
                if name.ends_with(".json") {
                    summary.json_count += 1;
                } else if name.ends_with(".xml") {
                    summary.xml_count += 1;
                } else if name.ends_with(".png") {
                    summary.png_count += 1;
                }
            }
            unsafe { AAssetDir_close(ad) };
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = summary;
}

// ---------------------------------------------------------------------------
// Polymod-Aware AssetLoader
// ---------------------------------------------------------------------------
pub struct AssetLoader<'a> {
    pub root_dir: &'a Path,
    pub mods_dir: Option<&'a Path>,
    pub active_mods: &'a [String],
    pub upload_config: TextureUploadConfig,
}

impl<'a> AssetLoader<'a> {
    pub fn new(root_dir: &'a Path) -> Self {
        Self {
            root_dir,
            mods_dir: None,
            active_mods: &[],
            upload_config: TextureUploadConfig::default(),
        }
    }

    pub fn with_mods(
        root_dir: &'a Path,
        mods_dir: Option<&'a Path>,
        active_mods: &'a [String],
    ) -> Self {
        Self {
            root_dir,
            mods_dir,
            active_mods,
            upload_config: TextureUploadConfig::default(),
        }
    }

    pub fn exists(&self) -> bool {
        has_aasset_manager() || self.root_dir.is_dir()
    }

    pub fn ensure_exists(&self) -> Result<(), AssetError> {
        if !self.exists() {
            let err = AssetError::MissingAssetsDir(self.root_dir.to_path_buf());
            log_error(&format!("{}", err));
            return Err(err);
        }
        Ok(())
    }

    /// Resolusi prioritas Polymod: cek `mods/<mod_aktif>/<rel_path>` terlebih dahulu,
    /// lalu fallback ke `assets/<rel_path>`.
    pub fn resolve<P: AsRef<Path>>(&self, rel_path: P) -> PathBuf {
        let rel = rel_path.as_ref();
        if let Some(mods_root) = self.mods_dir {
            for mod_name in self.active_mods {
                let candidate = mods_root.join(mod_name).join(rel);
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
        self.root_dir.join(rel)
    }

    /// Daftar kandidat file berurutan dari mod berprioritas tertinggi hingga `assets/` bawaan.
    /// Dipakai oleh parser & uploader agar jika file mod rusak/korup otomatis fallback.
    pub fn resolve_candidates<P: AsRef<Path>>(&self, rel_path: P) -> Vec<PathBuf> {
        let rel = rel_path.as_ref();
        let mut out = Vec::with_capacity(self.active_mods.len() + 1);
        if let Some(mods_root) = self.mods_dir {
            for mod_name in self.active_mods {
                let candidate = mods_root.join(mod_name).join(rel);
                if candidate.is_file() {
                    out.push(candidate);
                }
            }
        }
        let base = self.root_dir.join(rel);
        if base.is_file() {
            out.push(base);
        }
        out
    }

    /// Pindai folder `Android/data/<package>/files/mods/` dan baca `_polymod_meta.json`.
    pub fn scan_mods(&self) -> Vec<ModMetadata> {
        let mut list = Vec::new();
        let mods_root = match self.mods_dir {
            Some(p) if p.is_dir() => p,
            _ => {
                log_info("Folder mods BYOA belum ada (melanjutkan tanpa mod)");
                return list;
            }
        };

        let entries = match fs::read_dir(mods_root) {
            Ok(e) => e,
            Err(e) => {
                log_warn(&format!("Gagal membaca folder mods: {}", e));
                return list;
            }
        };

        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let folder_name = match path.file_name().and_then(|n| n.to_str()) {
                Some(n) if !n.starts_with('.') => n.to_string(),
                _ => continue,
            };

            let meta_path = path.join("_polymod_meta.json");
            let meta = if meta_path.is_file() {
                match File::open(&meta_path)
                    .ok()
                    .and_then(|f| serde_json::from_reader::<_, RawPolymodMeta>(BufReader::new(f)).ok())
                {
                    Some(raw) => {
                        let author = raw.author.unwrap_or_else(|| {
                            raw.contributors
                                .as_ref()
                                .and_then(|arr| arr.first())
                                .and_then(|v| v.get("name"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("Unknown")
                                .to_string()
                        });
                        ModMetadata {
                            title: raw.title.unwrap_or_else(|| folder_name.clone()),
                            description: raw.description.unwrap_or_default(),
                            author,
                            mod_version: raw.mod_version.unwrap_or_else(|| "1.0.0".to_string()),
                            api_version: raw.api_version.unwrap_or_else(|| "0.8.0".to_string()),
                            enabled: self.active_mods.iter().any(|m| m == &folder_name),
                            folder_name,
                        }
                    }
                    None => {
                        log_warn(&format!(
                            "_polymod_meta.json rusak di mod '{}', memakai fallback nama folder",
                            folder_name
                        ));
                        ModMetadata {
                            title: folder_name.clone(),
                            description: "Metadata tidak valid (mode aman)".to_string(),
                            author: "Unknown".to_string(),
                            mod_version: "?".to_string(),
                            api_version: "?".to_string(),
                            enabled: self.active_mods.iter().any(|m| m == &folder_name),
                            folder_name,
                        }
                    }
                }
            } else {
                ModMetadata {
                    title: folder_name.clone(),
                    description: String::new(),
                    author: "Unknown".to_string(),
                    mod_version: "1.0.0".to_string(),
                    api_version: "0.8.0".to_string(),
                    enabled: self.active_mods.iter().any(|m| m == &folder_name),
                    folder_name,
                }
            };

            list.push(meta);
        }

        list.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        log_info(&format!("Discovered {} Polymod mods", list.len()));
        list
    }

    pub fn scan(&self) -> Result<AssetScanSummary, AssetError> {
        self.ensure_exists()?;
        let mut summary = AssetScanSummary {
            exists: true,
            ..Default::default()
        };
        if has_aasset_manager() {
            scan_aasset_dir_summary(&mut summary);
        }
        if self.root_dir.is_dir() {
            Self::walk_dir(self.root_dir, self.root_dir, &mut summary);
        }
        let scan_msg = format!(
            "BYOA scan OK (apk={}, dir={}): json={}, xml={}, png={}",
            (if has_aasset_manager() { "AAssetManager(internal)" } else { "none" }),
            self.root_dir.display(),
            summary.json_count,
            summary.xml_count,
            summary.png_count
        );
        log_info(&scan_msg);
        crate::logger::log_info(&scan_msg);
        Ok(summary)
    }

    fn walk_dir(root: &Path, current: &Path, summary: &mut AssetScanSummary) {
        let entries = match fs::read_dir(current) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                Self::walk_dir(root, &path, summary);
                continue;
            }
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase());
            let rel = path
                .strip_prefix(root)
                .ok()
                .and_then(|p| p.to_str())
                .map(|s| s.to_string());
            match ext.as_deref() {
                Some("json") => {
                    summary.json_count += 1;
                    if let Some(ref r) = rel {
                        let lower = r.to_ascii_lowercase();
                        if summary.sample_chart.is_none() && lower.contains("chart") {
                            summary.sample_chart = Some(r.clone());
                        } else if summary.sample_character.is_none() && lower.contains("character") {
                            summary.sample_character = Some(r.clone());
                        } else if summary.sample_stage.is_none() && lower.contains("stage") {
                            summary.sample_stage = Some(r.clone());
                        }
                    }
                }
                Some("xml") => {
                    summary.xml_count += 1;
                    if summary.sample_atlas.is_none() {
                        summary.sample_atlas = rel;
                    }
                }
                Some("png") => {
                    summary.png_count += 1;
                }
                _ => {}
            }
        }
    }

    fn resolve_mod_candidates<P: AsRef<Path>>(&self, rel_path: P) -> Vec<PathBuf> {
        let rel = rel_path.as_ref();
        let mut out = Vec::with_capacity(self.active_mods.len());
        if let Some(mods_root) = self.mods_dir {
            for mod_name in self.active_mods {
                let candidate = mods_root.join(mod_name).join(rel);
                if candidate.is_file() {
                    out.push(candidate);
                }
            }
        }
        out
    }

    /// Cek cepat ketersediaan aset di mods/, APK/Split-APK (O(1) HashMap), atau disk lokal.
    pub fn has_asset<P: AsRef<Path>>(&self, rel_path: P) -> bool {
        let rel = rel_path.as_ref();
        if let Some(mods_root) = self.mods_dir {
            for mod_name in self.active_mods {
                if mods_root.join(mod_name).join(rel).is_file() {
                    return true;
                }
            }
        }
        let rel_str = rel.to_string_lossy();
        if has_aasset(&rel_str) {
            return true;
        }
        self.root_dir.join(rel).is_file()
    }

    /// Baca file aset dengan prioritas: mods/ -> APK/Split-APK -> folder assets/ lokal.
    #[allow(dead_code)]
    pub fn read_asset_bytes<P: AsRef<Path>>(&self, rel_path: P) -> Result<Vec<u8>, AssetError> {
        let rel = rel_path.as_ref();
        let rel_str = rel.to_string_lossy();
        for path in self.resolve_mod_candidates(rel) {
            if let Ok(bytes) = fs::read(&path) {
                return Ok(bytes);
            }
        }
        if let Some(bytes) = read_aasset_bytes(&rel_str) {
            return Ok(bytes);
        }
        let disk = self.root_dir.join(rel);
        fs::read(&disk).map_err(|e| {
            log_warn(&format!("Aset tidak ditemukan '{}': {}", rel_str, e));
            AssetError::Io(e)
        })
    }

    // -----------------------------------------------------------------------
    // JSON Parsers dengan Auto-Fallback jika file mod rusak/tidak lengkap
    // -----------------------------------------------------------------------
    pub fn load_song_chart<P: AsRef<Path>>(&self, rel_path: P) -> Result<SongChart, AssetError> {
        let rel = rel_path.as_ref();
        let rel_str = rel.to_string_lossy();
        let mut last_err = None;
        for path in self.resolve_mod_candidates(rel) {
            match File::open(&path)
                .map_err(AssetError::Io)
                .and_then(|f| serde_json::from_reader::<_, SongChart>(BufReader::new(f)).map_err(AssetError::Json))
            {
                Ok(chart) => {
                    log_info(&format!("Parsed mod chart '{}'", path.display()));
                    return Ok(chart);
                }
                Err(e) => {
                    log_warn(&format!("Chart mod gagal/rusak '{}', fallback: {}", path.display(), e));
                    last_err = Some(e);
                }
            }
        }
        if let Some(reader) = open_aasset_reader(&rel_str) {
            match serde_json::from_reader::<_, SongChart>(BufReader::new(reader)).map_err(AssetError::Json) {
                Ok(chart) => {
                    log_info(&format!("Parsed APK chart '{}'", rel_str));
                    return Ok(chart);
                }
                Err(e) => {
                    log_error(&format!("Chart APK rusak '{}': {}", rel_str, e));
                    last_err = Some(e);
                }
            }
        }
        let disk = self.root_dir.join(rel);
        if disk.is_file() {
            match File::open(&disk)
                .map_err(AssetError::Io)
                .and_then(|f| serde_json::from_reader::<_, SongChart>(BufReader::new(f)).map_err(AssetError::Json))
            {
                Ok(chart) => {
                    log_info(&format!("Parsed disk chart '{}'", disk.display()));
                    return Ok(chart);
                }
                Err(e) => {
                    log_warn(&format!("Chart disk gagal '{}': {}", disk.display(), e));
                    last_err = Some(e);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| AssetError::MissingAssetsDir(disk)))
    }

    #[allow(dead_code)]
    pub fn load_character<P: AsRef<Path>>(&self, rel_path: P) -> Result<CharacterData, AssetError> {
        let rel = rel_path.as_ref();
        let rel_str = rel.to_string_lossy();
        let mut last_err = None;
        for path in self.resolve_mod_candidates(rel) {
            match File::open(&path)
                .map_err(AssetError::Io)
                .and_then(|f| serde_json::from_reader::<_, CharacterData>(BufReader::new(f)).map_err(AssetError::Json))
            {
                Ok(character) => return Ok(character),
                Err(e) => {
                    log_warn(&format!("Character mod gagal '{}', fallback: {}", path.display(), e));
                    last_err = Some(e);
                }
            }
        }
        if let Some(reader) = open_aasset_reader(&rel_str) {
            match serde_json::from_reader::<_, CharacterData>(BufReader::new(reader)).map_err(AssetError::Json) {
                Ok(character) => return Ok(character),
                Err(e) => {
                    log_error(&format!("Character APK rusak '{}': {}", rel_str, e));
                    last_err = Some(e);
                }
            }
        }
        let disk = self.root_dir.join(rel);
        if disk.is_file() {
            match File::open(&disk)
                .map_err(AssetError::Io)
                .and_then(|f| serde_json::from_reader::<_, CharacterData>(BufReader::new(f)).map_err(AssetError::Json))
            {
                Ok(character) => return Ok(character),
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| AssetError::MissingAssetsDir(disk)))
    }

    #[allow(dead_code)]
    pub fn load_stage<P: AsRef<Path>>(&self, rel_path: P) -> Result<StageData, AssetError> {
        let rel = rel_path.as_ref();
        let rel_str = rel.to_string_lossy();
        let mut last_err = None;
        for path in self.resolve_mod_candidates(rel) {
            match File::open(&path)
                .map_err(AssetError::Io)
                .and_then(|f| serde_json::from_reader::<_, StageData>(BufReader::new(f)).map_err(AssetError::Json))
            {
                Ok(stage) => return Ok(stage),
                Err(e) => {
                    log_warn(&format!("Stage mod gagal '{}', fallback: {}", path.display(), e));
                    last_err = Some(e);
                }
            }
        }
        if let Some(reader) = open_aasset_reader(&rel_str) {
            match serde_json::from_reader::<_, StageData>(BufReader::new(reader)).map_err(AssetError::Json) {
                Ok(stage) => return Ok(stage),
                Err(e) => {
                    log_error(&format!("Stage APK rusak '{}': {}", rel_str, e));
                    last_err = Some(e);
                }
            }
        }
        let disk = self.root_dir.join(rel);
        if disk.is_file() {
            match File::open(&disk)
                .map_err(AssetError::Io)
                .and_then(|f| serde_json::from_reader::<_, StageData>(BufReader::new(f)).map_err(AssetError::Json))
            {
                Ok(stage) => return Ok(stage),
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| AssetError::MissingAssetsDir(disk)))
    }

    // -----------------------------------------------------------------------
    // Sparrow XML Atlas Parser dengan Auto-Fallback
    // -----------------------------------------------------------------------
    pub fn load_sparrow_atlas<P: AsRef<Path>>(
        &self,
        rel_path: P,
    ) -> Result<SparrowAtlas, AssetError> {
        let rel = rel_path.as_ref();
        let rel_str = rel.to_string_lossy();
        let mut last_err = None;
        for path in self.resolve_mod_candidates(rel) {
            match Self::parse_sparrow_file(&path) {
                Ok(atlas) => return Ok(atlas),
                Err(e) => {
                    log_warn(&format!("Atlas XML mod gagal '{}', fallback: {}", path.display(), e));
                    last_err = Some(e);
                }
            }
        }
        if let Some(reader) = open_aasset_reader(&rel_str) {
            match Self::parse_sparrow_reader(BufReader::new(reader)) {
                Ok(atlas) => return Ok(atlas),
                Err(e) => {
                    log_error(&format!("Atlas XML internal rusak '{}': {}", rel_str, e));
                    last_err = Some(e);
                }
            }
        }
        let disk = self.root_dir.join(rel);
        if disk.is_file() {
            match Self::parse_sparrow_file(&disk) {
                Ok(atlas) => return Ok(atlas),
                Err(e) => {
                    log_warn(&format!("Atlas XML disk gagal '{}': {}", disk.display(), e));
                    last_err = Some(e);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| AssetError::MissingAssetsDir(disk)))
    }

    fn parse_sparrow_file(path: &Path) -> Result<SparrowAtlas, AssetError> {
        let file = File::open(path)?;
        Self::parse_sparrow_reader(BufReader::new(file))
    }

    fn parse_sparrow_reader<R: std::io::BufRead>(input: R) -> Result<SparrowAtlas, AssetError> {
        let mut reader = Reader::from_reader(input);
        reader.trim_text(true);

        let mut buf = Vec::with_capacity(4096);
        let mut image_path = String::new();
        let mut sub_textures = Vec::new();

        loop {
            match reader.read_event_into(&mut buf) {
                Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                    let tag_name = e.name();
                    if tag_name.as_ref() == b"TextureAtlas" {
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == b"imagePath" {
                                image_path = attr
                                    .unescape_value()
                                    .map_err(|err| AssetError::Xml(err.to_string()))?
                                    .into_owned();
                            }
                        }
                    } else if tag_name.as_ref() == b"SubTexture" {
                        let mut name = String::new();
                        let mut x = 0u32;
                        let mut y = 0u32;
                        let mut width = 0u32;
                        let mut height = 0u32;
                        let mut frame_x = 0i32;
                        let mut frame_y = 0i32;
                        let mut frame_width = None;
                        let mut frame_height = None;
                        let mut rotated = false;

                        for attr in e.attributes().flatten() {
                            let val = attr
                                .unescape_value()
                                .map_err(|err| AssetError::Xml(err.to_string()))?;
                            match attr.key.as_ref() {
                                b"name" => name = val.into_owned(),
                                b"x" => x = val.parse().unwrap_or(0),
                                b"y" => y = val.parse().unwrap_or(0),
                                b"width" => width = val.parse().unwrap_or(0),
                                b"height" => height = val.parse().unwrap_or(0),
                                b"frameX" => frame_x = val.parse().unwrap_or(0),
                                b"frameY" => frame_y = val.parse().unwrap_or(0),
                                b"frameWidth" => frame_width = val.parse().ok(),
                                b"frameHeight" => frame_height = val.parse().ok(),
                                b"rotated" => rotated = val.eq_ignore_ascii_case("true"),
                                _ => {}
                            }
                        }

                        if !name.is_empty() {
                            sub_textures.push(SubTexture {
                                name,
                                x,
                                y,
                                width,
                                height,
                                frame_x,
                                frame_y,
                                frame_width,
                                frame_height,
                                rotated,
                            });
                        }
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(AssetError::Xml(e.to_string())),
                _ => {}
            }
            buf.clear();
        }

        if sub_textures.is_empty() {
            return Err(AssetError::Xml("Tidak ada SubTexture valid".to_string()));
        }

        Ok(SparrowAtlas {
            image_path,
            sub_textures,
        })
    }

    // -----------------------------------------------------------------------
    // Staged PNG -> OpenGL ES 3.0 Uploader dengan Auto-Fallback
    // -----------------------------------------------------------------------
    pub fn load_png_texture_gl<P: AsRef<Path>>(
        &self,
        rel_path: P,
    ) -> Result<GlTexture, AssetError> {
        let rel = rel_path.as_ref();
        let rel_str = rel.to_string_lossy();
        let mut last_err = None;
        for path in self.resolve_mod_candidates(rel) {
            match self.upload_png_file_gl(&path) {
                Ok(tex) => return Ok(tex),
                Err(e) => {
                    log_warn(&format!("Tekstur PNG mod gagal '{}', fallback: {}", path.display(), e));
                    last_err = Some(e);
                }
            }
        }
        if let Some(reader) = open_aasset_reader(&rel_str) {
            match self.upload_png_reader_gl(reader) {
                Ok(tex) => return Ok(tex),
                Err(e) => {
                    log_error(&format!("Tekstur PNG internal rusak '{}': {}", rel_str, e));
                    last_err = Some(e);
                }
            }
        }
        let disk = self.root_dir.join(rel);
        if disk.is_file() {
            match self.upload_png_file_gl(&disk) {
                Ok(tex) => return Ok(tex),
                Err(e) => {
                    log_warn(&format!("Tekstur PNG disk gagal '{}': {}", disk.display(), e));
                    last_err = Some(e);
                }
            }
        }
        Err(last_err.unwrap_or_else(|| AssetError::MissingAssetsDir(disk)))
    }

    fn upload_png_file_gl(&self, path: &Path) -> Result<GlTexture, AssetError> {
        let file = File::open(path)?;
        self.upload_png_reader_gl(file)
    }

    fn upload_png_reader_gl<R: Read>(&self, input: R) -> Result<GlTexture, AssetError> {
        let mut decoder = Decoder::new(BufReader::new(input));
        decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
        let mut reader = decoder
            .read_info()
            .map_err(|e| AssetError::Png(e.to_string()))?;

        let info = reader.info();
        let orig_w = info.width;
        let orig_h = info.height;
        let color_type = info.color_type;

        let max_dim = self.upload_config.max_dimension.max(64);
        let (dst_w, dst_h) = compute_capped_size(orig_w, orig_h, max_dim);
        let band_rows = self.upload_config.band_rows.max(8);

        let (gl_type, bpp) = match self.upload_config.format {
            PixelFormat::Rgba8 => (GL_UNSIGNED_BYTE, 4usize),
            PixelFormat::Rgba4444 => (GL_UNSIGNED_SHORT_4_4_4_4, 2usize),
        };

        let mut tex_id: c_uint = 0;
        unsafe {
            glGenTextures(1, &mut tex_id);
            glBindTexture(GL_TEXTURE_2D, tex_id);
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);

            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGBA as c_int,
                dst_w as c_int,
                dst_h as c_int,
                0,
                GL_RGBA,
                gl_type,
                std::ptr::null(),
            );
        }

        let mut src_rgba_row = vec![0u8; (orig_w as usize) * 4];
        let mut band_buf = Vec::<u8>::with_capacity((dst_w as usize) * (band_rows as usize) * bpp);
        let mut band_start_y = 0u32;
        let mut band_row_count = 0u32;

        let mut next_dst_y = 0u32;
        let mut next_src_y = if dst_h > 0 {
            ((next_dst_y as u64) * (orig_h as u64) / (dst_h as u64)) as u32
        } else {
            0
        };

        for src_y in 0..orig_h {
            let row = match reader.next_row() {
                Ok(Some(r)) => r,
                Ok(None) => break,
                Err(e) => {
                    let mut tex = GlTexture {
                        id: tex_id,
                        width: dst_w,
                        height: dst_h,
                        original_width: orig_w,
                        original_height: orig_h,
                        approx_vram_bytes: 0,
                    };
                    tex.release();
                    return Err(AssetError::Png(e.to_string()));
                }
            };

            if src_y != next_src_y {
                continue;
            }

            convert_row_to_rgba8(row.data(), color_type, orig_w as usize, &mut src_rgba_row);

            while next_dst_y < dst_h {
                let target_src_y = ((next_dst_y as u64) * (orig_h as u64) / (dst_h as u64)) as u32;
                if target_src_y != src_y {
                    next_src_y = target_src_y;
                    break;
                }

                append_scaled_row(
                    &src_rgba_row,
                    orig_w,
                    dst_w,
                    self.upload_config.format,
                    &mut band_buf,
                );
                band_row_count += 1;
                next_dst_y += 1;

                if band_row_count >= band_rows {
                    upload_band(band_start_y, dst_w, band_row_count, gl_type, &band_buf);
                    band_buf.clear();
                    band_start_y = next_dst_y;
                    band_row_count = 0;
                }
            }
        }

        if band_row_count > 0 {
            upload_band(band_start_y, dst_w, band_row_count, gl_type, &band_buf);
            band_buf.clear();
        }

        let approx_vram_bytes = (dst_w as usize) * (dst_h as usize) * bpp;
        Ok(GlTexture {
            id: tex_id,
            width: dst_w,
            height: dst_h,
            original_width: orig_w,
            original_height: orig_h,
            approx_vram_bytes,
        })
    }
}

fn compute_capped_size(w: u32, h: u32, max_dim: u32) -> (u32, u32) {
    if w <= max_dim && h <= max_dim {
        return (w.max(1), h.max(1));
    }
    if w >= h {
        let new_w = max_dim;
        let new_h = ((h as u64) * (max_dim as u64) / (w as u64)).max(1) as u32;
        (new_w, new_h)
    } else {
        let new_h = max_dim;
        let new_w = ((w as u64) * (max_dim as u64) / (h as u64)).max(1) as u32;
        (new_w, new_h)
    }
}

fn convert_row_to_rgba8(src: &[u8], color_type: ColorType, width: usize, out: &mut [u8]) {
    match color_type {
        ColorType::Rgba => {
            let n = (width * 4).min(src.len()).min(out.len());
            out[..n].copy_from_slice(&src[..n]);
        }
        ColorType::Rgb => {
            for x in 0..width {
                let si = x * 3;
                let di = x * 4;
                if si + 2 < src.len() && di + 3 < out.len() {
                    out[di] = src[si];
                    out[di + 1] = src[si + 1];
                    out[di + 2] = src[si + 2];
                    out[di + 3] = 255;
                }
            }
        }
        ColorType::GrayscaleAlpha => {
            for x in 0..width {
                let si = x * 2;
                let di = x * 4;
                if si + 1 < src.len() && di + 3 < out.len() {
                    let g = src[si];
                    out[di] = g;
                    out[di + 1] = g;
                    out[di + 2] = g;
                    out[di + 3] = src[si + 1];
                }
            }
        }
        ColorType::Grayscale => {
            for x in 0..width {
                let di = x * 4;
                if x < src.len() && di + 3 < out.len() {
                    let g = src[x];
                    out[di] = g;
                    out[di + 1] = g;
                    out[di + 2] = g;
                    out[di + 3] = 255;
                }
            }
        }
        ColorType::Indexed => {
            let n = (width * 4).min(src.len()).min(out.len());
            out[..n].copy_from_slice(&src[..n]);
        }
    }
}

fn append_scaled_row(
    src_rgba: &[u8],
    orig_w: u32,
    dst_w: u32,
    format: PixelFormat,
    band_buf: &mut Vec<u8>,
) {
    for dx in 0..dst_w {
        let sx = ((dx as u64) * (orig_w as u64) / (dst_w as u64)) as usize;
        let si = sx * 4;
        let r = src_rgba.get(si).copied().unwrap_or(0);
        let g = src_rgba.get(si + 1).copied().unwrap_or(0);
        let b = src_rgba.get(si + 2).copied().unwrap_or(0);
        let a = src_rgba.get(si + 3).copied().unwrap_or(255);

        match format {
            PixelFormat::Rgba8 => {
                band_buf.extend_from_slice(&[r, g, b, a]);
            }
            PixelFormat::Rgba4444 => {
                let packed: u16 = (((r >> 4) as u16) << 12)
                    | (((g >> 4) as u16) << 8)
                    | (((b >> 4) as u16) << 4)
                    | ((a >> 4) as u16);
                band_buf.extend_from_slice(&packed.to_ne_bytes());
            }
        }
    }
}

fn upload_band(y_offset: u32, width: u32, rows: u32, gl_type: c_uint, pixels: &[u8]) {
    if rows == 0 || pixels.is_empty() {
        return;
    }
    unsafe {
        glTexSubImage2D(
            GL_TEXTURE_2D,
            0,
            0,
            y_offset as c_int,
            width as c_int,
            rows as c_int,
            GL_RGBA,
            gl_type,
            pixels.as_ptr() as *const c_void,
        );
    }
}
