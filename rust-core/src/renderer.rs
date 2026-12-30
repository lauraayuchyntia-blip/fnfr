use std::collections::HashMap;
use std::ffi::CString;
use std::os::raw::{c_char, c_float, c_int, c_uint, c_void};
use std::path::Path;

use crate::asset_loader::{AssetLoader, GlTexture, SparrowAtlas};
use crate::gameplay::{GamePhase, GameplayState, Judgement};

// ---------------------------------------------------------------------------
// Virtual resolution matching FunkinCrew/Funkin (FlxG.width x FlxG.height)
// ---------------------------------------------------------------------------
pub const VIRTUAL_WIDTH: f32 = 1280.0;
pub const VIRTUAL_HEIGHT: f32 = 720.0;

// Batas VRAM aman untuk Android 10 RAM 4 GB / GPU PowerVR GE8320 (96 MB)
const VRAM_BUDGET_BYTES: usize = 96 * 1024 * 1024;
const MAX_QUADS_PER_BATCH: usize = 512;

// Authentic FunkinCrew/Funkin HUD & Strumline layout constants
const NOTE_SPACING: f32 = 112.0;
const NOTE_RENDER_SIZE: f32 = 109.0;
const OPPONENT_STRUM_X: f32 = 48.0;
const PLAYER_STRUM_X: f32 = 736.0;
const STRUMLINE_Y_UPSCROLL: f32 = 50.0;
const STRUMLINE_Y_DOWNSCROLL: f32 = 570.0;

const HEALTH_BAR_WIDTH: f32 = 601.0;
const HEALTH_BAR_HEIGHT: f32 = 19.0;
const HEALTH_BAR_X: f32 = (VIRTUAL_WIDTH - HEALTH_BAR_WIDTH) * 0.5;
const HEALTH_BAR_Y_UPSCROLL: f32 = VIRTUAL_HEIGHT * 0.89;
const HEALTH_BAR_Y_DOWNSCROLL: f32 = VIRTUAL_HEIGHT * 0.11;
const ICON_SIZE: f32 = 150.0;
const ICON_OFFSET: f32 = 26.0;

// Static asset tables (nol alokasi String di loop 60 FPS)
const MAIN_MENU_ITEMS: [(&str, &str, &str, &str); 4] = [
    (
        "images/mainmenu/menu_story_mode.xml",
        "images/mainmenu/menu_story_mode.png",
        "story_mode basic",
        "story_mode white",
    ),
    (
        "images/mainmenu/menu_freeplay.xml",
        "images/mainmenu/menu_freeplay.png",
        "freeplay basic",
        "freeplay white",
    ),
    (
        "images/mainmenu/menu_options.xml",
        "images/mainmenu/menu_options.png",
        "options basic",
        "options white",
    ),
    (
        "images/mainmenu/menu_credits.xml",
        "images/mainmenu/menu_credits.png",
        "credits basic",
        "credits white",
    ),
];

const STORY_WEEK_PATHS: [&str; 3] = [
    "images/storymenu/titles/tutorial.png",
    "images/storymenu/titles/week1.png",
    "images/storymenu/titles/week2.png",
];

const RECEPTOR_PREFIXES: [&str; 4] = ["arrowLEFT", "arrowDOWN", "arrowUP", "arrowRIGHT"];
const NOTE_PREFIXES: [&str; 4] = ["purple0", "blue0", "green0", "red0"];
const DIGIT_PATHS: [&str; 10] = [
    "images/num0.png", "images/num1.png", "images/num2.png", "images/num3.png", "images/num4.png",
    "images/num5.png", "images/num6.png", "images/num7.png", "images/num8.png", "images/num9.png",
];

// ---------------------------------------------------------------------------
// OpenGL ES 3.0 FFI bindings
// ---------------------------------------------------------------------------
const GL_COLOR_BUFFER_BIT: c_uint = 0x0000_4000;
const GL_TRIANGLES: c_uint = 0x0004;
const GL_UNSIGNED_SHORT: c_uint = 0x1403;
const GL_FLOAT: c_uint = 0x1406;
const GL_ARRAY_BUFFER: c_uint = 0x8892;
const GL_ELEMENT_ARRAY_BUFFER: c_uint = 0x8893;
const GL_STATIC_DRAW: c_uint = 0x88E4;
const GL_DYNAMIC_DRAW: c_uint = 0x88E8;
const GL_FRAGMENT_SHADER: c_uint = 0x8B30;
const GL_VERTEX_SHADER: c_uint = 0x8B31;
const GL_COMPILE_STATUS: c_uint = 0x8B81;
const GL_LINK_STATUS: c_uint = 0x8B82;
const GL_BLEND: c_uint = 0x0BE2;
const GL_SRC_ALPHA: c_uint = 0x0302;
const GL_ONE_MINUS_SRC_ALPHA: c_uint = 0x0303;
const GL_TEXTURE0: c_uint = 0x84C0;
const GL_TEXTURE_2D: c_uint = 0x0DE1;
const GL_RGBA: c_uint = 0x1908;
const GL_UNSIGNED_BYTE: c_uint = 0x1401;
const GL_NEAREST: c_int = 0x2600;
const GL_TEXTURE_MIN_FILTER: c_uint = 0x2801;
const GL_TEXTURE_MAG_FILTER: c_uint = 0x2800;

const ANDROID_LOG_INFO: c_int = 4;
const ANDROID_LOG_WARN: c_int = 5;
const ANDROID_LOG_ERROR: c_int = 6;

#[link(name = "log")]
extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

#[link(name = "GLESv3")]
extern "C" {
    fn glViewport(x: c_int, y: c_int, width: c_int, height: c_int);
    fn glClearColor(red: c_float, green: c_float, blue: c_float, alpha: c_float);
    fn glClear(mask: c_uint);
    fn glEnable(cap: c_uint);
    fn glBlendFunc(sfactor: c_uint, dfactor: c_uint);

    fn glCreateShader(shader_type: c_uint) -> c_uint;
    fn glShaderSource(
        shader: c_uint,
        count: c_int,
        string: *const *const c_char,
        length: *const c_int,
    );
    fn glCompileShader(shader: c_uint);
    fn glGetShaderiv(shader: c_uint, pname: c_uint, params: *mut c_int);
    fn glGetShaderInfoLog(
        shader: c_uint,
        buf_size: c_int,
        length: *mut c_int,
        info_log: *mut c_char,
    );
    fn glDeleteShader(shader: c_uint);

    fn glCreateProgram() -> c_uint;
    fn glAttachShader(program: c_uint, shader: c_uint);
    fn glLinkProgram(program: c_uint);
    fn glGetProgramiv(program: c_uint, pname: c_uint, params: *mut c_int);
    fn glUseProgram(program: c_uint);
    fn glDeleteProgram(program: c_uint);
    fn glGetUniformLocation(program: c_uint, name: *const c_char) -> c_int;
    fn glUniform1i(location: c_int, v0: c_int);
    fn glUniformMatrix4fv(location: c_int, count: c_int, transpose: u8, value: *const c_float);

    fn glGenVertexArrays(n: c_int, arrays: *mut c_uint);
    fn glBindVertexArray(array: c_uint);
    fn glDeleteVertexArrays(n: c_int, arrays: *const c_uint);

    fn glGenBuffers(n: c_int, buffers: *mut c_uint);
    fn glBindBuffer(target: c_uint, buffer: c_uint);
    fn glBufferData(target: c_uint, size: isize, data: *const c_void, usage: c_uint);
    fn glBufferSubData(target: c_uint, offset: isize, size: isize, data: *const c_void);
    fn glDeleteBuffers(n: c_int, buffers: *const c_uint);

    fn glEnableVertexAttribArray(index: c_uint);
    fn glVertexAttribPointer(
        index: c_uint,
        size: c_int,
        type_: c_uint,
        normalized: u8,
        stride: c_int,
        pointer: *const c_void,
    );

    fn glActiveTexture(texture: c_uint);
    fn glBindTexture(target: c_uint, texture: c_uint);
    fn glGenTextures(n: c_int, textures: *mut c_uint);
    fn glDeleteTextures(n: c_int, textures: *const c_uint);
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

    fn glDrawElements(mode: c_uint, count: c_int, type_: c_uint, indices: *const c_void);
}

fn log_msg(prio: c_int, msg: &str) {
    if let (Ok(tag), Ok(text)) = (CString::new("fnf_renderer"), CString::new(msg)) {
        unsafe {
            __android_log_write(prio, tag.as_ptr(), text.as_ptr());
        }
    }
}

fn log_info(msg: &str) {
    log_msg(ANDROID_LOG_INFO, msg);
}

fn log_warn(msg: &str) {
    log_msg(ANDROID_LOG_WARN, msg);
    crate::logger::log_warn(msg);
}

fn log_error(msg: &str) {
    log_msg(ANDROID_LOG_ERROR, msg);
    crate::logger::log_error(msg);
}

// ---------------------------------------------------------------------------
// Shaders (#version 300 es — optimal di PowerVR GE8320)
// ---------------------------------------------------------------------------
const VERT_SHADER_SRC: &str = r#"#version 300 es
precision mediump float;
layout(location = 0) in vec2 a_pos;
layout(location = 1) in vec2 a_uv;
layout(location = 2) in vec4 a_color;

uniform mat4 u_proj;

out vec2 v_uv;
out vec4 v_color;

void main() {
    gl_Position = u_proj * vec4(a_pos, 0.0, 1.0);
    v_uv = a_uv;
    v_color = a_color;
}
"#;

const FRAG_SHADER_SRC: &str = r#"#version 300 es
precision mediump float;
in vec2 v_uv;
in vec4 v_color;

uniform sampler2D u_tex;

out vec4 frag_color;

void main() {
    frag_color = texture(u_tex, v_uv) * v_color;
}
"#;

// ---------------------------------------------------------------------------
// Screen State & Cache Scope (Auto-unload tekstur week/lagu tidak terpakai)
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenState {
    Title = 0,
    MainMenu = 1,
    StoryMode = 2,
    Freeplay = 3,
    Gameplay = 4,
    Mods = 5,
}

impl ScreenState {
    pub fn from_int(v: i32) -> Self {
        match v {
            0 => ScreenState::Title,
            1 => ScreenState::MainMenu,
            2 => ScreenState::StoryMode,
            3 => ScreenState::Freeplay,
            4 => ScreenState::Gameplay,
            5 => ScreenState::Mods,
            _ => ScreenState::Title,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheScope {
    Global,
    Title,
    Menu,
    Week(u32),
}

struct CachedTexture {
    tex: GlTexture,
    scope: CacheScope,
    last_used_frame: u64,
}

/// Frame Sparrow yang sudah dipra-hitung (Copy, zero heap alloc saat render loop).
#[derive(Debug, Clone, Copy)]
struct CachedFrame {
    width: f32,
    height: f32,
    frame_x: f32,
    frame_y: f32,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    rotated: bool,
}

struct CachedAtlas {
    scope: CacheScope,
    last_used_frame: u64,
    /// Map prefix animasi -> daftar index frame siap pakai (O(1) lookup di 60 FPS loop).
    frames: Vec<CachedFrame>,
    raw_names: Vec<String>,
    prefix_cache: HashMap<&'static str, Vec<usize>>,
}

impl CachedAtlas {
    fn from_sparrow(atlas: SparrowAtlas, orig_w: f32, orig_h: f32, scope: CacheScope, frame: u64) -> Self {
        let mut frames = Vec::with_capacity(atlas.sub_textures.len());
        let mut raw_names = Vec::with_capacity(atlas.sub_textures.len());
        let inv_w = 1.0 / orig_w.max(1.0);
        let inv_h = 1.0 / orig_h.max(1.0);

        for st in atlas.sub_textures {
            raw_names.push(st.name);
            frames.push(CachedFrame {
                width: st.width as f32,
                height: st.height as f32,
                frame_x: st.frame_x as f32,
                frame_y: st.frame_y as f32,
                u0: (st.x as f32) * inv_w,
                v0: (st.y as f32) * inv_h,
                u1: ((st.x + st.width) as f32) * inv_w,
                v1: ((st.y + st.height) as f32) * inv_h,
                rotated: st.rotated,
            });
        }

        Self {
            scope,
            last_used_frame: frame,
            frames,
            raw_names,
            prefix_cache: HashMap::new(),
        }
    }

    /// Pre-index prefix sekali (cold path) supaya loop 60 FPS hanya indexing Vec<usize>.
    fn ensure_prefix(&mut self, prefix: &'static str) {
        if self.prefix_cache.contains_key(prefix) {
            return;
        }
        let mut indices = Vec::new();
        for (i, name) in self.raw_names.iter().enumerate() {
            if name.starts_with(prefix) {
                indices.push(i);
            }
        }
        self.prefix_cache.insert(prefix, indices);
    }

    #[inline]
    fn get_frame(&self, prefix: &'static str, anim_index: usize) -> Option<CachedFrame> {
        if let Some(indices) = self.prefix_cache.get(prefix) {
            if !indices.is_empty() {
                let idx = indices[anim_index % indices.len()];
                return self.frames.get(idx).copied();
            }
        }
        self.frames.first().copied()
    }
}

// ---------------------------------------------------------------------------
// Zero-allocation SpriteAnimator (memakai &'static str)
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Copy)]
pub struct SpriteAnimator {
    pub atlas_key: &'static str,
    pub texture_key: &'static str,
    pub current_prefix: &'static str,
    pub frame_rate: f32,
    pub elapsed: f32,
    pub flip_x: bool,
}

impl SpriteAnimator {
    pub const fn new(
        atlas_key: &'static str,
        texture_key: &'static str,
        prefix: &'static str,
        fps: f32,
        flip_x: bool,
    ) -> Self {
        Self {
            atlas_key,
            texture_key,
            current_prefix: prefix,
            frame_rate: fps,
            elapsed: 0.0,
            flip_x,
        }
    }

    #[inline]
    pub fn update(&mut self, dt: f32) {
        self.elapsed += dt.max(0.0);
    }

    #[inline]
    pub fn frame_index(&self) -> usize {
        (self.elapsed * self.frame_rate.max(1.0)) as usize
    }
}

// ---------------------------------------------------------------------------
// Vertex, Color, Stats & Zero-Alloc Draw Buffer
// ---------------------------------------------------------------------------
#[repr(C)]
#[derive(Clone, Copy)]
struct Vertex {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

#[derive(Clone, Copy)]
struct Color {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

impl Color {
    const WHITE: Self = Self { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    const BLACK: Self = Self { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    const FNF_YELLOW: Self = Self { r: 0.976, g: 0.812, b: 0.318, a: 1.0 };
    const HEALTH_RED: Self = Self { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
    const HEALTH_GREEN: Self = Self { r: 0.4, g: 1.0, b: 0.2, a: 1.0 };
    const FREEPLAY_TINT: Self = Self { r: 0.573, g: 0.443, b: 0.992, a: 1.0 };
}

#[derive(Clone, Copy)]
struct QueuedQuad {
    tex_id: c_uint,
    v: [Vertex; 4],
}

// ---------------------------------------------------------------------------
// Main Optimized GLES 3.0 Renderer
// ---------------------------------------------------------------------------
pub struct Renderer {
    program: c_uint,
    vao: c_uint,
    vbo: c_uint,
    ebo: c_uint,
    u_proj: c_int,
    u_tex: c_int,
    white_tex: c_uint,

    screen_width: i32,
    screen_height: i32,
    initialized: bool,
    frame_tick: u64,

    // Texture & Atlas LRU Cache dengan anggaran VRAM 96 MB
    textures: HashMap<&'static str, CachedTexture>,
    atlases: HashMap<&'static str, CachedAtlas>,
    vram_used_bytes: usize,
    missing_assets_warned: bool,

    // Projection cache (hanya dihitung ulang saat ukuran layar berubah)
    cached_proj: [f32; 16],
    proj_dirty: bool,

    // State
    pub screen: ScreenState,
    pub active_week: u32,
    pending_unload: bool,
    pub health: f32,
    pub downscroll: bool,
    pub menu_selected: usize,

    // Animators (Copy, zero heap alloc)
    pub anim_gf_title: SpriteAnimator,
    pub anim_logo_bumpin: SpriteAnimator,
    pub anim_title_enter: SpriteAnimator,
    pub anim_bf: SpriteAnimator,
    pub anim_gf: SpriteAnimator,
    pub anim_dad: SpriteAnimator,

    // Pre-allocated batch buffers (direset dengan .clear(), tidak pernah realokasi)
    vertices: Vec<Vertex>,
    arrow_batch: Vec<QueuedQuad>,
    current_tex: c_uint,
    last_bound_tex: c_uint,

    // Profiling stats
    pub last_draw_calls: u32,
    pub last_quads: u32,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    pub fn new() -> Self {
        Self {
            program: 0,
            vao: 0,
            vbo: 0,
            ebo: 0,
            u_proj: -1,
            u_tex: -1,
            white_tex: 0,
            screen_width: 1280,
            screen_height: 720,
            initialized: false,
            frame_tick: 0,
            textures: HashMap::with_capacity(48),
            atlases: HashMap::with_capacity(24),
            vram_used_bytes: 0,
            missing_assets_warned: false,
            cached_proj: compute_letterbox_ortho(1280.0, 720.0),
            proj_dirty: true,
            screen: ScreenState::Title,
            active_week: 1,
            pending_unload: false,
            health: 1.0,
            downscroll: false,
            menu_selected: 0,
            anim_gf_title: SpriteAnimator::new(
                "images/gfDanceTitle.xml",
                "images/gfDanceTitle.png",
                "gfDance",
                24.0,
                false,
            ),
            anim_logo_bumpin: SpriteAnimator::new(
                "images/logoBumpin.xml",
                "images/logoBumpin.png",
                "logo bumpin",
                24.0,
                false,
            ),
            anim_title_enter: SpriteAnimator::new(
                "images/titleEnter.xml",
                "images/titleEnter.png",
                "Press Enter to Begin",
                24.0,
                false,
            ),
            anim_bf: SpriteAnimator::new(
                "images/characters/BOYFRIEND.xml",
                "images/characters/BOYFRIEND.png",
                "BF idle dance",
                24.0,
                false,
            ),
            anim_gf: SpriteAnimator::new(
                "images/characters/GF_assets.xml",
                "images/characters/GF_assets.png",
                "GF Dancing Beat",
                24.0,
                false,
            ),
            anim_dad: SpriteAnimator::new(
                "images/characters/DADDY_DEAREST.xml",
                "images/characters/DADDY_DEAREST.png",
                "Dad idle dance",
                24.0,
                false,
            ),
            vertices: Vec::with_capacity(MAX_QUADS_PER_BATCH * 4),
            arrow_batch: Vec::with_capacity(64),
            current_tex: 0,
            last_bound_tex: 0,
            last_draw_calls: 0,
            last_quads: 0,
        }
    }

    pub fn vram_used_kb(&self) -> usize {
        self.vram_used_bytes / 1024
    }

    pub fn cached_texture_count(&self) -> usize {
        self.textures.len()
    }

    /// Hapus otomatis tekstur & atlas week/screen yang tidak sedang aktif.
    /// Jadwalkan unload tekstur aman pada GL thread (dipanggil dari UI/JNI thread).
    pub fn request_screen_and_week(&mut self, next_screen: ScreenState, next_week: u32) {
        self.screen = next_screen;
        self.active_week = next_week;
        self.pending_unload = true;
    }

    pub fn unload_unused_for_screen(&mut self, next_screen: ScreenState, next_week: u32) {
        let keep_scope = match next_screen {
            ScreenState::Title => CacheScope::Title,
            ScreenState::MainMenu | ScreenState::StoryMode | ScreenState::Freeplay | ScreenState::Mods => {
                CacheScope::Menu
            }
            ScreenState::Gameplay => CacheScope::Week(next_week),
        };

        let mut freed_bytes = 0usize;
        let mut freed_count = 0usize;

        self.textures.retain(|_, entry| {
            let keep = entry.scope == CacheScope::Global || entry.scope == keep_scope;
            if !keep {
                freed_bytes += entry.tex.approx_vram_bytes;
                freed_count += 1;
                let mut t = entry.tex.clone();
                t.release();
            }
            keep
        });

        self.atlases.retain(|_, entry| {
            entry.scope == CacheScope::Global || entry.scope == keep_scope
        });

        self.vram_used_bytes = self.vram_used_bytes.saturating_sub(freed_bytes);
        if freed_count > 0 {
            log_info(&format!(
                "Auto-unloaded {} unused textures (~{} KB freed, VRAM now {} KB)",
                freed_count,
                freed_bytes / 1024,
                self.vram_used_bytes / 1024
            ));
        }

        self.screen = next_screen;
        self.active_week = next_week;
    }

    /// Eviksi LRU otomatis jika total VRAM mendekati batas 96 MB.
    fn enforce_vram_budget(&mut self, incoming_bytes: usize) {
        while self.vram_used_bytes + incoming_bytes > VRAM_BUDGET_BYTES && !self.textures.is_empty() {
            let oldest_key = self
                .textures
                .iter()
                .filter(|(_, e)| e.scope != CacheScope::Global && e.last_used_frame < self.frame_tick)
                .min_by_key(|(_, e)| e.last_used_frame)
                .map(|(k, _)| *k);

            let key = match oldest_key {
                Some(k) => k,
                None => break,
            };

            if let Some(mut removed) = self.textures.remove(key) {
                let bytes = removed.tex.approx_vram_bytes;
                removed.tex.release();
                self.vram_used_bytes = self.vram_used_bytes.saturating_sub(bytes);
                log_info(&format!(
                    "LRU evicted texture '{}' (~{} KB freed)",
                    key,
                    bytes / 1024
                ));
            }
        }
    }

    pub fn init_gl(&mut self) {
        self.destroy_gl();

        let vs = compile_shader(GL_VERTEX_SHADER, VERT_SHADER_SRC);
        let fs = compile_shader(GL_FRAGMENT_SHADER, FRAG_SHADER_SRC);
        if vs == 0 || fs == 0 {
            log_error("Shader compile failed");
            return;
        }

        let program = unsafe { glCreateProgram() };
        unsafe {
            glAttachShader(program, vs);
            glAttachShader(program, fs);
            glLinkProgram(program);
            glDeleteShader(vs);
            glDeleteShader(fs);
        }

        let mut linked: c_int = 0;
        unsafe { glGetProgramiv(program, GL_LINK_STATUS, &mut linked) };
        if linked == 0 {
            log_error("Program link failed");
            unsafe { glDeleteProgram(program) };
            return;
        }

        let u_proj_name = CString::new("u_proj").unwrap();
        let u_tex_name = CString::new("u_tex").unwrap();
        let u_proj = unsafe { glGetUniformLocation(program, u_proj_name.as_ptr()) };
        let u_tex = unsafe { glGetUniformLocation(program, u_tex_name.as_ptr()) };

        let mut indices: Vec<u16> = Vec::with_capacity(MAX_QUADS_PER_BATCH * 6);
        for i in 0..MAX_QUADS_PER_BATCH {
            let base = (i * 4) as u16;
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }

        let mut vao: c_uint = 0;
        let mut vbo: c_uint = 0;
        let mut ebo: c_uint = 0;
        unsafe {
            glGenVertexArrays(1, &mut vao);
            glGenBuffers(1, &mut vbo);
            glGenBuffers(1, &mut ebo);

            glBindVertexArray(vao);
            glBindBuffer(GL_ARRAY_BUFFER, vbo);
            glBufferData(
                GL_ARRAY_BUFFER,
                (MAX_QUADS_PER_BATCH * 4 * std::mem::size_of::<Vertex>()) as isize,
                std::ptr::null(),
                GL_DYNAMIC_DRAW,
            );

            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ebo);
            glBufferData(
                GL_ELEMENT_ARRAY_BUFFER,
                (indices.len() * std::mem::size_of::<u16>()) as isize,
                indices.as_ptr() as *const c_void,
                GL_STATIC_DRAW,
            );

            let stride = std::mem::size_of::<Vertex>() as c_int;
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 2, GL_FLOAT, 0, stride, std::ptr::null());
            glEnableVertexAttribArray(1);
            glVertexAttribPointer(
                1,
                2,
                GL_FLOAT,
                0,
                stride,
                (2 * std::mem::size_of::<f32>()) as *const c_void,
            );
            glEnableVertexAttribArray(2);
            glVertexAttribPointer(
                2,
                4,
                GL_FLOAT,
                0,
                stride,
                (4 * std::mem::size_of::<f32>()) as *const c_void,
            );

            glBindVertexArray(0);
        }

        let mut white_tex: c_uint = 0;
        let white_pixel: [u8; 4] = [255, 255, 255, 255];
        unsafe {
            glGenTextures(1, &mut white_tex);
            glBindTexture(GL_TEXTURE_2D, white_tex);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGBA as c_int,
                1,
                1,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                white_pixel.as_ptr() as *const c_void,
            );
        }

        self.program = program;
        self.vao = vao;
        self.vbo = vbo;
        self.ebo = ebo;
        self.u_proj = u_proj;
        self.u_tex = u_tex;
        self.white_tex = white_tex;
        self.proj_dirty = true;
        self.initialized = true;

        unsafe {
            glEnable(GL_BLEND);
            glBlendFunc(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            glClearColor(0.0, 0.0, 0.0, 1.0);
        }

        log_info("GLES 3.0 optimized renderer initialized (96 MB LRU VRAM cap, 512-quad batch)");
        crate::logger::log_info("GLES 3.0 renderer initialized OK");
    }

    pub fn resize(&mut self, width: i32, height: i32) {
        self.screen_width = width.max(1);
        self.screen_height = height.max(1);
        self.proj_dirty = true;
        unsafe {
            glViewport(0, 0, self.screen_width, self.screen_height);
        }
    }

    pub fn destroy_gl(&mut self) {
        for (_, entry) in self.textures.iter_mut() {
            entry.tex.release();
        }
        self.textures.clear();
        self.atlases.clear();
        self.vram_used_bytes = 0;

        unsafe {
            if self.white_tex != 0 {
                glDeleteTextures(1, &self.white_tex);
                self.white_tex = 0;
            }
            if self.vbo != 0 {
                glDeleteBuffers(1, &self.vbo);
                self.vbo = 0;
            }
            if self.ebo != 0 {
                glDeleteBuffers(1, &self.ebo);
                self.ebo = 0;
            }
            if self.vao != 0 {
                glDeleteVertexArrays(1, &self.vao);
                self.vao = 0;
            }
            if self.program != 0 {
                glDeleteProgram(self.program);
                self.program = 0;
            }
        }
        self.initialized = false;
    }

    /// Loop render utama 60 FPS — bebas alokasi heap baru (zero String/Vec reallocation).
    pub fn render_frame(
        &mut self,
        dt_sec: f32,
        assets_dir: Option<&Path>,
        mods_dir: Option<&Path>,
        active_mods: &[String],
        gameplay: Option<&GameplayState>,
        song_pos_ms: f64,
    ) {
        if !self.initialized {
            return;
        }

        if self.pending_unload {
            self.pending_unload = false;
            let s = self.screen;
            let w = self.active_week;
            self.unload_unused_for_screen(s, w);
        }

        self.frame_tick = self.frame_tick.wrapping_add(1);
        self.last_draw_calls = 0;
        self.last_quads = 0;
        self.last_bound_tex = 0;

        unsafe {
            glClearColor(0.0, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
        }

        let has_apk = crate::asset_loader::has_apk_sources();
        let dir = match assets_dir {
            Some(d) if d.is_dir() || has_apk => d,
            _ if has_apk => Path::new(""),
            _ => {
                if !self.missing_assets_warned {
                    log_warn("BYOA assets/APK belum tersedia; renderer menjaga layar hitam aman.");
                    self.missing_assets_warned = true;
                }
                return;
            }
        };

        self.anim_gf_title.update(dt_sec);
        self.anim_logo_bumpin.update(dt_sec);
        self.anim_title_enter.update(dt_sec);
        self.anim_bf.update(dt_sec);
        self.anim_gf.update(dt_sec);
        self.anim_dad.update(dt_sec);

        if self.proj_dirty {
            self.cached_proj =
                compute_letterbox_ortho(self.screen_width as f32, self.screen_height as f32);
            self.proj_dirty = false;
        }

        unsafe {
            glUseProgram(self.program);
            glUniformMatrix4fv(self.u_proj, 1, 0, self.cached_proj.as_ptr());
            glActiveTexture(GL_TEXTURE0);
            glUniform1i(self.u_tex, 0);
            glBindVertexArray(self.vao);
        }

        self.vertices.clear();
        self.arrow_batch.clear();
        self.current_tex = 0;

        let loader = AssetLoader::with_mods(dir, mods_dir, active_mods);

        match self.screen {
            ScreenState::Title => self.draw_title_screen(&loader),
            ScreenState::MainMenu => self.draw_main_menu(&loader),
            ScreenState::StoryMode => self.draw_story_mode(&loader),
            ScreenState::Freeplay => self.draw_freeplay(&loader),
            ScreenState::Mods => self.draw_mods_menu(&loader, active_mods.len()),
            ScreenState::Gameplay => self.draw_gameplay(&loader, gameplay, song_pos_ms),
        }

        self.flush();

        unsafe {
            glBindVertexArray(0);
        }
    }

    fn draw_title_screen(&mut self, loader: &AssetLoader) {
        let gf = self.anim_gf_title;
        let logo = self.anim_logo_bumpin;
        let enter = self.anim_title_enter;
        self.draw_animator(loader, CacheScope::Title, &gf, 512.0, 40.0, 1.0);
        self.draw_animator(loader, CacheScope::Title, &logo, -150.0, -100.0, 1.0);
        self.draw_animator(loader, CacheScope::Title, &enter, 100.0, 576.0, 1.0);
    }

    fn draw_main_menu(&mut self, loader: &AssetLoader) {
        let bg_w = VIRTUAL_WIDTH * 1.175;
        let bg_h = VIRTUAL_HEIGHT * 1.175;
        self.draw_texture_rect(
            loader,
            CacheScope::Menu,
            "images/menuBG.png",
            (VIRTUAL_WIDTH - bg_w) * 0.5,
            (VIRTUAL_HEIGHT - bg_h) * 0.5,
            bg_w,
            bg_h,
            Color::WHITE,
        );

        let total_h = (MAIN_MENU_ITEMS.len() as f32) * 140.0;
        let start_y = (VIRTUAL_HEIGHT - total_h) * 0.5;
        for (i, &(xml_p, png_p, basic_prefix, white_prefix)) in MAIN_MENU_ITEMS.iter().enumerate() {
            let prefix = if i == self.menu_selected {
                white_prefix
            } else {
                basic_prefix
            };
            let anim = SpriteAnimator::new(xml_p, png_p, prefix, 24.0, false);
            let y = start_y + (i as f32) * 140.0;
            self.draw_animator(loader, CacheScope::Menu, &anim, 420.0, y, 1.0);
        }
    }

    fn draw_story_mode(&mut self, loader: &AssetLoader) {
        // Group solid rects bersama agar 1 draw call saja
        self.draw_solid_rect(0.0, 0.0, VIRTUAL_WIDTH, 56.0, Color::BLACK);
        self.draw_solid_rect(0.0, 56.0, VIRTUAL_WIDTH, 400.0, Color::FNF_YELLOW);

        let dad = self.anim_dad;
        let bf = self.anim_bf;
        let gf = self.anim_gf;
        self.draw_animator(loader, CacheScope::Menu, &dad, 120.0, 70.0, 0.5);
        self.draw_animator(loader, CacheScope::Menu, &bf, 500.0, 120.0, 0.5);
        self.draw_animator(loader, CacheScope::Menu, &gf, 880.0, 80.0, 0.5);

        for (i, &wpath) in STORY_WEEK_PATHS.iter().enumerate() {
            let y = 472.0 + (i as f32) * 116.0;
            let tint = if i == self.menu_selected {
                Color::WHITE
            } else {
                Color { r: 1.0, g: 1.0, b: 1.0, a: 0.6 }
            };
            self.draw_texture_rect(loader, CacheScope::Menu, wpath, 440.0, y, 400.0, 96.0, tint);
        }
    }

    fn draw_freeplay(&mut self, loader: &AssetLoader) {
        self.draw_texture_rect(
            loader,
            CacheScope::Menu,
            "images/menuDesat.png",
            0.0,
            0.0,
            VIRTUAL_WIDTH,
            VIRTUAL_HEIGHT,
            Color::FREEPLAY_TINT,
        );

        for i in 0..4usize {
            let offset = (i as f32) - (self.menu_selected as f32);
            let x = 90.0 + offset * 20.0;
            let y = 320.0 + offset * 156.0;
            let alpha = if i == self.menu_selected { 1.0 } else { 0.6 };
            self.draw_texture_rect(
                loader,
                CacheScope::Menu,
                "images/freeplay/freeplayCapsule/capsule/freeplayCapsule.png",
                x,
                y,
                520.0,
                110.0,
                Color { r: 1.0, g: 1.0, b: 1.0, a: alpha },
            );
        }
    }

    fn draw_mods_menu(&mut self, loader: &AssetLoader, enabled_count: usize) {
        self.draw_texture_rect(
            loader,
            CacheScope::Menu,
            "images/menuDesat.png",
            0.0,
            0.0,
            VIRTUAL_WIDTH,
            VIRTUAL_HEIGHT,
            Color { r: 0.25, g: 0.28, b: 0.55, a: 1.0 },
        );
        // Header & indikator slot daftar mod (digerakkan oleh _polymod_meta.json)
        self.draw_solid_rect(80.0, 60.0, 1120.0, 72.0, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.65 });
        let visible_slots = enabled_count.max(1).min(5);
        for i in 0..visible_slots {
            let y = 160.0 + (i as f32) * 96.0;
            let bar_color = if i == self.menu_selected {
                Color { r: 0.976, g: 0.812, b: 0.318, a: 0.85 }
            } else {
                Color { r: 0.0, g: 0.0, b: 0.0, a: 0.55 }
            };
            self.draw_solid_rect(100.0, y, 1080.0, 78.0, bar_color);
        }
    }

    fn draw_gameplay(&mut self, loader: &AssetLoader, gameplay: Option<&GameplayState>, song_pos_ms: f64) {
        let week_scope = CacheScope::Week(self.active_week);

        // Jika Game Over, tampilkan layar hitam + animasi Boyfriend blue balls resmi
        if let Some(gp) = gameplay {
            if gp.phase != GamePhase::Playing {
                let prefix = match gp.phase {
                    GamePhase::GameOver if gp.game_over_elapsed < 2.2 => "BF dies",
                    GamePhase::GameOver => "BF Dead Loop",
                    GamePhase::RetryConfirm => "BF Dead confirm",
                    GamePhase::Playing => "BF dies",
                };
                let anim = SpriteAnimator::new(
                    "images/characters/BOYFRIEND_DEAD.xml",
                    "images/characters/BOYFRIEND_DEAD.png",
                    prefix,
                    24.0,
                    false,
                );
                self.draw_animator(loader, week_scope, &anim, 480.0, 220.0, 1.0);
                return;
            }
        }

        // 1. Stage background
        self.draw_texture_rect(loader, week_scope, "images/stageback.png", -600.0, -200.0, 2560.0, 1400.0, Color::WHITE);
        self.draw_texture_rect(loader, week_scope, "images/stagefront.png", -650.0, 600.0, 2560.0, 500.0, Color::WHITE);
        self.draw_texture_rect(loader, week_scope, "images/stagecurtains.png", -500.0, -300.0, 2300.0, 1300.0, Color::WHITE);

        // 2. Characters (GF, Dad, BF)
        let gf = self.anim_gf;
        let dad = self.anim_dad;
        let bf = self.anim_bf;
        self.draw_animator(loader, week_scope, &gf, 400.0, 130.0, 1.0);
        self.draw_animator(loader, week_scope, &dad, 100.0, 100.0, 1.0);
        self.draw_animator(loader, week_scope, &bf, 770.0, 450.0, 1.0);

        // 3. Batch seluruh 8 panah strumline dalam 1 draw call (Global scope)
        let strum_y = if self.downscroll {
            STRUMLINE_Y_DOWNSCROLL
        } else {
            STRUMLINE_Y_UPSCROLL
        };
        self.arrow_batch.clear();
        for (i, &prefix) in RECEPTOR_PREFIXES.iter().enumerate() {
            let opp_x = OPPONENT_STRUM_X + (i as f32) * NOTE_SPACING;
            let plr_x = PLAYER_STRUM_X + (i as f32) * NOTE_SPACING;
            self.queue_static_atlas_quad(
                loader,
                CacheScope::Global,
                "images/NOTE_assets.xml",
                "images/NOTE_assets.png",
                prefix,
                opp_x,
                strum_y,
                NOTE_RENDER_SIZE,
                NOTE_RENDER_SIZE,
            );
            self.queue_static_atlas_quad(
                loader,
                CacheScope::Global,
                "images/NOTE_assets.xml",
                "images/NOTE_assets.png",
                prefix,
                plr_x,
                strum_y,
                NOTE_RENDER_SIZE,
                NOTE_RENDER_SIZE,
            );
        }
        // Flush seluruh batch panah sekaligus (1 draw call untuk semua 8 panah!)
        for i in 0..self.arrow_batch.len() {
            let q = self.arrow_batch[i];
            self.push_prebaked_quad(q.tex_id, &q.v);
        }

        // 4. Health bar (semua 3 solid rect otomatis digabung jadi 1 draw call!)
        let hb_y = if self.downscroll {
            HEALTH_BAR_Y_DOWNSCROLL
        } else {
            HEALTH_BAR_Y_UPSCROLL
        };
        let clamped_health = self.health.clamp(0.0, 2.0);
        let player_ratio = clamped_health * 0.5;
        let opp_ratio = 1.0 - player_ratio;
        let inner_w = HEALTH_BAR_WIDTH - 8.0;
        let inner_h = HEALTH_BAR_HEIGHT - 8.0;

        self.draw_solid_rect(HEALTH_BAR_X, hb_y, HEALTH_BAR_WIDTH, HEALTH_BAR_HEIGHT, Color::BLACK);
        self.draw_solid_rect(HEALTH_BAR_X + 4.0, hb_y + 4.0, inner_w * opp_ratio, inner_h, Color::HEALTH_RED);
        self.draw_solid_rect(
            HEALTH_BAR_X + 4.0 + inner_w * opp_ratio,
            hb_y + 4.0,
            inner_w * player_ratio,
            inner_h,
            Color::HEALTH_GREEN,
        );

        let split_x = HEALTH_BAR_X + HEALTH_BAR_WIDTH * opp_ratio;
        let icon_y = hb_y + HEALTH_BAR_HEIGHT * 0.5 - ICON_SIZE * 0.5;
        self.draw_icon_frame(loader, week_scope, "images/icons/icon-dad.png", split_x - ICON_SIZE + ICON_OFFSET, icon_y, ICON_SIZE, false);
        self.draw_icon_frame(loader, week_scope, "images/icons/icon-bf.png", split_x - ICON_OFFSET, icon_y, ICON_SIZE, true);

        // 5. Render note jatuh & pop-up rating/combo dari sprite asli BYOA
        if let Some(gp) = gameplay {
            let speed_px_per_ms = 0.45 * gp.scroll_speed;
            self.arrow_batch.clear();
            for note in &gp.notes {
                if note.hit || note.missed {
                    continue;
                }
                let dt_ms = note.time_ms - song_pos_ms;
                if dt_ms < -180.0 {
                    continue;
                }
                if dt_ms > 1800.0 {
                    break;
                }
                let base_x = if note.is_player { PLAYER_STRUM_X } else { OPPONENT_STRUM_X };
                let x = base_x + (note.direction as f32) * NOTE_SPACING;
                let y = if self.downscroll {
                    strum_y - (dt_ms as f32) * speed_px_per_ms
                } else {
                    strum_y + (dt_ms as f32) * speed_px_per_ms
                };
                self.queue_static_atlas_quad(
                    loader,
                    CacheScope::Global,
                    "images/NOTE_assets.xml",
                    "images/NOTE_assets.png",
                    NOTE_PREFIXES[(note.direction as usize) % 4],
                    x,
                    y,
                    NOTE_RENDER_SIZE,
                    NOTE_RENDER_SIZE,
                );
            }
            for i in 0..self.arrow_batch.len() {
                let q = self.arrow_batch[i];
                self.push_prebaked_quad(q.tex_id, &q.v);
            }

            // Pop-up rating (Sick/Good/Bad/Shit) + digit combo (num0..num9)
            for p in &gp.popups {
                if !p.active {
                    continue;
                }
                let alpha = (1.0 - (p.age / p.duration)).clamp(0.0, 1.0);
                let color = Color { r: 1.0, g: 1.0, b: 1.0, a: alpha };
                let rating_path = match p.judgement {
                    Judgement::Sick => "images/sick.png",
                    Judgement::Good => "images/good.png",
                    Judgement::Bad => "images/bad.png",
                    Judgement::Shit => "images/shit.png",
                    Judgement::Miss => continue,
                };
                self.draw_texture_rect(loader, CacheScope::Global, rating_path, 520.0, 260.0 + p.y_offset, 240.0, 90.0, color);

                if p.combo >= 1 {
                    let mut digits = [0usize; 4];
                    let mut count = 0usize;
                    let mut val = p.combo;
                    while val > 0 && count < 4 {
                        digits[count] = (val % 10) as usize;
                        val /= 10;
                        count += 1;
                    }
                    let start_x = 580.0 - (count as f32) * 18.0;
                    for d in 0..count {
                        let digit = digits[count - 1 - d];
                        self.draw_texture_rect(
                            loader,
                            CacheScope::Global,
                            DIGIT_PATHS[digit],
                            start_x + (d as f32) * 42.0,
                            350.0 + p.y_offset,
                            40.0,
                            48.0,
                            color,
                        );
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Cache Helpers (Cold Path on Miss, Zero-Alloc Fast Path on Hit)
    // -----------------------------------------------------------------------
    fn ensure_texture(
        &mut self,
        loader: &AssetLoader,
        scope: CacheScope,
        rel_path: &'static str,
    ) -> Option<(c_uint, f32, f32)> {
        if let Some(entry) = self.textures.get_mut(rel_path) {
            entry.last_used_frame = self.frame_tick;
            return Some((
                entry.tex.id,
                entry.tex.original_width as f32,
                entry.tex.original_height as f32,
            ));
        }

        if !loader.resolve(rel_path).is_file() {
            return None;
        }

        match loader.load_png_texture_gl(rel_path) {
            Ok(tex) => {
                self.enforce_vram_budget(tex.approx_vram_bytes);
                let out = (tex.id, tex.original_width as f32, tex.original_height as f32);
                self.vram_used_bytes += tex.approx_vram_bytes;
                self.textures.insert(
                    rel_path,
                    CachedTexture {
                        tex,
                        scope,
                        last_used_frame: self.frame_tick,
                    },
                );
                Some(out)
            }
            Err(e) => {
                log_warn(&format!("Gagal memuat tekstur '{}': {}", rel_path, e));
                None
            }
        }
    }

    fn ensure_atlas_frame(
        &mut self,
        loader: &AssetLoader,
        scope: CacheScope,
        xml_path: &'static str,
        orig_w: f32,
        orig_h: f32,
        prefix: &'static str,
        anim_index: usize,
    ) -> Option<CachedFrame> {
        if let Some(entry) = self.atlases.get_mut(xml_path) {
            entry.last_used_frame = self.frame_tick;
            entry.ensure_prefix(prefix);
            return entry.get_frame(prefix, anim_index);
        }

        if !loader.resolve(xml_path).is_file() {
            return None;
        }

        match loader.load_sparrow_atlas(xml_path) {
            Ok(sparrow) => {
                let mut cached = CachedAtlas::from_sparrow(sparrow, orig_w, orig_h, scope, self.frame_tick);
                cached.ensure_prefix(prefix);
                let frame = cached.get_frame(prefix, anim_index);
                self.atlases.insert(xml_path, cached);
                frame
            }
            Err(e) => {
                log_warn(&format!("Gagal memuat atlas '{}': {}", xml_path, e));
                None
            }
        }
    }

    fn draw_animator(
        &mut self,
        loader: &AssetLoader,
        scope: CacheScope,
        anim: &SpriteAnimator,
        x: f32,
        y: f32,
        scale: f32,
    ) {
        let (tex_id, orig_w, orig_h) = match self.ensure_texture(loader, scope, anim.texture_key) {
            Some(v) => v,
            None => return,
        };
        let frame = match self.ensure_atlas_frame(
            loader,
            scope,
            anim.atlas_key,
            orig_w,
            orig_h,
            anim.current_prefix,
            anim.frame_index(),
        ) {
            Some(f) => f,
            None => return,
        };

        let draw_x = x - frame.frame_x * scale;
        let draw_y = y - frame.frame_y * scale;
        let draw_w = frame.width * scale;
        let draw_h = frame.height * scale;

        let (u0, u1) = if anim.flip_x {
            (frame.u1, frame.u0)
        } else {
            (frame.u0, frame.u1)
        };
        if frame.rotated {
            self.push_quad_uv4(
                tex_id,
                draw_x,
                draw_y,
                draw_h,
                draw_w,
                (u1, frame.v0),
                (u1, frame.v1),
                (u0, frame.v1),
                (u0, frame.v0),
                Color::WHITE,
            );
        } else {
            self.push_quad(tex_id, draw_x, draw_y, draw_w, draw_h, u0, frame.v0, u1, frame.v1, Color::WHITE);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn queue_static_atlas_quad(
        &mut self,
        loader: &AssetLoader,
        scope: CacheScope,
        xml_path: &'static str,
        png_path: &'static str,
        prefix: &'static str,
        x: f32,
        y: f32,
        dst_w: f32,
        dst_h: f32,
    ) {
        let (tex_id, orig_w, orig_h) = match self.ensure_texture(loader, scope, png_path) {
            Some(v) => v,
            None => return,
        };
        let frame = match self.ensure_atlas_frame(loader, scope, xml_path, orig_w, orig_h, prefix, 0) {
            Some(f) => f,
            None => return,
        };
        let c = Color::WHITE;
        self.arrow_batch.push(QueuedQuad {
            tex_id,
            v: [
                Vertex { x, y, u: frame.u0, v: frame.v0, r: c.r, g: c.g, b: c.b, a: c.a },
                Vertex { x: x + dst_w, y, u: frame.u1, v: frame.v0, r: c.r, g: c.g, b: c.b, a: c.a },
                Vertex { x: x + dst_w, y: y + dst_h, u: frame.u1, v: frame.v1, r: c.r, g: c.g, b: c.b, a: c.a },
                Vertex { x, y: y + dst_h, u: frame.u0, v: frame.v1, r: c.r, g: c.g, b: c.b, a: c.a },
            ],
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_icon_frame(
        &mut self,
        loader: &AssetLoader,
        scope: CacheScope,
        png_path: &'static str,
        x: f32,
        y: f32,
        size: f32,
        flip_x: bool,
    ) {
        let (tex_id, _, _) = match self.ensure_texture(loader, scope, png_path) {
            Some(v) => v,
            None => return,
        };
        let (u0, u1) = if flip_x { (0.5, 0.0) } else { (0.0, 0.5) };
        self.push_quad(tex_id, x, y, size, size, u0, 0.0, u1, 1.0, Color::WHITE);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_texture_rect(
        &mut self,
        loader: &AssetLoader,
        scope: CacheScope,
        rel_path: &'static str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: Color,
    ) {
        let (tex_id, _, _) = match self.ensure_texture(loader, scope, rel_path) {
            Some(v) => v,
            None => return,
        };
        self.push_quad(tex_id, x, y, w, h, 0.0, 0.0, 1.0, 1.0, color);
    }

    #[inline]
    fn draw_solid_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        self.push_quad(self.white_tex, x, y, w, h, 0.0, 0.0, 1.0, 1.0, color);
    }

    #[inline]
    fn push_prebaked_quad(&mut self, tex_id: c_uint, v: &[Vertex; 4]) {
        if tex_id == 0 {
            return;
        }
        if self.current_tex != tex_id || self.vertices.len() + 4 > MAX_QUADS_PER_BATCH * 4 {
            self.flush();
            self.current_tex = tex_id;
        }
        self.vertices.extend_from_slice(v);
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn push_quad(
        &mut self,
        tex_id: c_uint,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        color: Color,
    ) {
        self.push_quad_uv4(tex_id, x, y, w, h, (u0, v0), (u1, v0), (u1, v1), (u0, v1), color);
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn push_quad_uv4(
        &mut self,
        tex_id: c_uint,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        uv0: (f32, f32),
        uv1: (f32, f32),
        uv2: (f32, f32),
        uv3: (f32, f32),
        c: Color,
    ) {
        let verts = [
            Vertex { x, y, u: uv0.0, v: uv0.1, r: c.r, g: c.g, b: c.b, a: c.a },
            Vertex { x: x + w, y, u: uv1.0, v: uv1.1, r: c.r, g: c.g, b: c.b, a: c.a },
            Vertex { x: x + w, y: y + h, u: uv2.0, v: uv2.1, r: c.r, g: c.g, b: c.b, a: c.a },
            Vertex { x, y: y + h, u: uv3.0, v: uv3.1, r: c.r, g: c.g, b: c.b, a: c.a },
        ];
        self.push_prebaked_quad(tex_id, &verts);
    }

    fn flush(&mut self) {
        let quad_count = self.vertices.len() / 4;
        if quad_count == 0 || self.current_tex == 0 {
            self.vertices.clear();
            return;
        }
        unsafe {
            if self.last_bound_tex != self.current_tex {
                glBindTexture(GL_TEXTURE_2D, self.current_tex);
                self.last_bound_tex = self.current_tex;
            }
            glBindBuffer(GL_ARRAY_BUFFER, self.vbo);
            glBufferSubData(
                GL_ARRAY_BUFFER,
                0,
                (self.vertices.len() * std::mem::size_of::<Vertex>()) as isize,
                self.vertices.as_ptr() as *const c_void,
            );
            glDrawElements(
                GL_TRIANGLES,
                (quad_count * 6) as c_int,
                GL_UNSIGNED_SHORT,
                std::ptr::null(),
            );
        }
        self.last_draw_calls += 1;
        self.last_quads += quad_count as u32;
        self.vertices.clear();
    }
}

fn compile_shader(shader_type: c_uint, source: &str) -> c_uint {
    let shader = unsafe { glCreateShader(shader_type) };
    let c_str = match CString::new(source) {
        Ok(s) => s,
        Err(_) => return 0,
    };
    let ptr = c_str.as_ptr();
    unsafe {
        glShaderSource(shader, 1, &ptr, std::ptr::null());
        glCompileShader(shader);
    }
    let mut ok: c_int = 0;
    unsafe { glGetShaderiv(shader, GL_COMPILE_STATUS, &mut ok) };
    if ok == 0 {
        let mut log_buf = vec![0u8; 512];
        let mut len: c_int = 0;
        unsafe {
            glGetShaderInfoLog(
                shader,
                log_buf.len() as c_int,
                &mut len,
                log_buf.as_mut_ptr() as *mut c_char,
            );
            glDeleteShader(shader);
        }
        let msg = String::from_utf8_lossy(&log_buf[..(len.max(0) as usize)]);
        log_error(&format!("Shader error: {}", msg));
        return 0;
    }
    shader
}

fn compute_letterbox_ortho(view_w: f32, view_h: f32) -> [f32; 16] {
    let target_aspect = VIRTUAL_WIDTH / VIRTUAL_HEIGHT;
    let view_aspect = (view_w / view_h.max(1.0)).max(0.01);

    let (left, right, top, bottom) = if view_aspect > target_aspect {
        let scaled_w = VIRTUAL_HEIGHT * view_aspect;
        let pad = (scaled_w - VIRTUAL_WIDTH) * 0.5;
        (-pad, VIRTUAL_WIDTH + pad, 0.0, VIRTUAL_HEIGHT)
    } else {
        let scaled_h = VIRTUAL_WIDTH / view_aspect;
        let pad = (scaled_h - VIRTUAL_HEIGHT) * 0.5;
        (0.0, VIRTUAL_WIDTH, -pad, VIRTUAL_HEIGHT + pad)
    };

    let rl = right - left;
    let tb = top - bottom;
    [
        2.0 / rl, 0.0, 0.0, 0.0,
        0.0, 2.0 / tb, 0.0, 0.0,
        0.0, 0.0, -1.0, 0.0,
        -(right + left) / rl, -(top + bottom) / tb, 0.0, 1.0,
    ]
}
