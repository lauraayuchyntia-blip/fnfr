use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU8, Ordering};

// ---------------------------------------------------------------------------
// 4-Lane Gameplay Hitbox (mengikuti FunkinCrew/Funkin source/funkin/mobile/)
// Layar dibagi 4 kolom transparan penuh lebar: LEFT | DOWN | UP | RIGHT
// ---------------------------------------------------------------------------
pub const LANE_LEFT: u8 = 0;
pub const LANE_DOWN: u8 = 1;
pub const LANE_UP: u8 = 2;
pub const LANE_RIGHT: u8 = 3;
pub const LANE_NONE: u8 = 0xFF;

pub const MASK_LEFT: u8 = 1 << LANE_LEFT;
pub const MASK_DOWN: u8 = 1 << LANE_DOWN;
pub const MASK_UP: u8 = 1 << LANE_UP;
pub const MASK_RIGHT: u8 = 1 << LANE_RIGHT;

// Action codes matching Android MotionEvent masked actions
pub const ACTION_DOWN: i32 = 0;
pub const ACTION_UP: i32 = 1;
pub const ACTION_MOVE: i32 = 2;
pub const ACTION_CANCEL: i32 = 3;

// Menu gesture flags (lock-free bitmask)
pub const GESTURE_TAP_CONFIRM: u8 = 1 << 0;
pub const GESTURE_SWIPE_UP: u8 = 1 << 1;
pub const GESTURE_SWIPE_DOWN: u8 = 1 << 2;
pub const GESTURE_SWIPE_LEFT: u8 = 1 << 3;
pub const GESTURE_SWIPE_RIGHT: u8 = 1 << 4;

const MAX_POINTERS: usize = 10;
const SWIPE_THRESHOLD_NORM: f32 = 0.08;
const TAP_MAX_MOVE_NORM: f32 = 0.03;

/// Slot pointer lock-free agar multi-touch 10 jari tidak pernah memblokir render thread.
struct AtomicPointerSlot {
    pointer_id: AtomicI32,
    lane: AtomicU8,
    start_x_bits: AtomicU32,
    start_y_bits: AtomicU32,
    moved_far: AtomicU8,
}

impl AtomicPointerSlot {
    const fn new() -> Self {
        Self {
            pointer_id: AtomicI32::new(-1),
            lane: AtomicU8::new(LANE_NONE),
            start_x_bits: AtomicU32::new(0),
            start_y_bits: AtomicU32::new(0),
            moved_far: AtomicU8::new(0),
        }
    }

    #[inline]
    fn clear(&self) {
        self.pointer_id.store(-1, Ordering::Release);
        self.lane.store(LANE_NONE, Ordering::Release);
        self.moved_far.store(0, Ordering::Release);
    }
}

static POINTERS: [AtomicPointerSlot; MAX_POINTERS] = [
    AtomicPointerSlot::new(),
    AtomicPointerSlot::new(),
    AtomicPointerSlot::new(),
    AtomicPointerSlot::new(),
    AtomicPointerSlot::new(),
    AtomicPointerSlot::new(),
    AtomicPointerSlot::new(),
    AtomicPointerSlot::new(),
    AtomicPointerSlot::new(),
    AtomicPointerSlot::new(),
];

static LANE_HELD_MASK: AtomicU8 = AtomicU8::new(0);
static LANE_JUST_PRESSED_MASK: AtomicU8 = AtomicU8::new(0);
static LANE_JUST_RELEASED_MASK: AtomicU8 = AtomicU8::new(0);
static PENDING_GESTURES: AtomicU8 = AtomicU8::new(0);

/// Mode hitbox: `false` = full-screen 4 kolom (default V-Slice mobile),
/// `true` = hanya paruh bawah layar (`y >= 0.45`).
static HITBOX_BOTTOM_ONLY: AtomicU8 = AtomicU8::new(0);

#[inline]
pub fn set_hitbox_bottom_only(bottom_only: bool) {
    HITBOX_BOTTOM_ONLY.store(if bottom_only { 1 } else { 0 }, Ordering::Relaxed);
}

#[inline]
fn map_touch_to_lane(norm_x: f32, norm_y: f32) -> u8 {
    if !(0.0..=1.0).contains(&norm_x) || !(0.0..=1.0).contains(&norm_y) {
        return LANE_NONE;
    }
    if HITBOX_BOTTOM_ONLY.load(Ordering::Relaxed) != 0 && norm_y < 0.45 {
        return LANE_NONE;
    }
    if norm_x < 0.25 {
        LANE_LEFT
    } else if norm_x < 0.50 {
        LANE_DOWN
    } else if norm_x < 0.75 {
        LANE_UP
    } else {
        LANE_RIGHT
    }
}

#[inline]
fn rebuild_held_mask(prev_mask: u8) {
    let mut new_mask = 0u8;
    for slot in &POINTERS {
        if slot.pointer_id.load(Ordering::Acquire) >= 0 {
            let lane = slot.lane.load(Ordering::Acquire);
            if lane < 4 {
                new_mask |= 1 << lane;
            }
        }
    }
    LANE_HELD_MASK.store(new_mask, Ordering::Release);

    let pressed = new_mask & !prev_mask;
    let released = prev_mask & !new_mask;
    if pressed != 0 {
        LANE_JUST_PRESSED_MASK.fetch_or(pressed, Ordering::AcqRel);
    }
    if released != 0 {
        LANE_JUST_RELEASED_MASK.fetch_or(released, Ordering::AcqRel);
    }
}

fn find_slot(pointer_id: i32) -> Option<usize> {
    for (i, slot) in POINTERS.iter().enumerate() {
        if slot.pointer_id.load(Ordering::Acquire) == pointer_id {
            return Some(i);
        }
    }
    None
}

fn alloc_slot(pointer_id: i32) -> Option<usize> {
    if let Some(existing) = find_slot(pointer_id) {
        return Some(existing);
    }
    for (i, slot) in POINTERS.iter().enumerate() {
        if slot
            .pointer_id
            .compare_exchange(-1, pointer_id, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            return Some(i);
        }
    }
    None
}

/// Dipanggil langsung dari Android UI thread (lock-free, tanpa memblokir render thread).
/// `norm_x` & `norm_y` sudah dinormalisasi `[0.0, 1.0]` terhadap ukuran layar.
pub fn handle_touch(action: i32, pointer_id: i32, norm_x: f32, norm_y: f32) {
    let x = norm_x.clamp(0.0, 1.0);
    let y = norm_y.clamp(0.0, 1.0);
    let prev_mask = LANE_HELD_MASK.load(Ordering::Acquire);

    match action {
        ACTION_DOWN => {
            if let Some(idx) = alloc_slot(pointer_id) {
                let slot = &POINTERS[idx];
                slot.start_x_bits.store(x.to_bits(), Ordering::Relaxed);
                slot.start_y_bits.store(y.to_bits(), Ordering::Relaxed);
                slot.moved_far.store(0, Ordering::Relaxed);
                slot.lane.store(map_touch_to_lane(x, y), Ordering::Release);
                rebuild_held_mask(prev_mask);
            }
        }
        ACTION_MOVE => {
            if let Some(idx) = find_slot(pointer_id) {
                let slot = &POINTERS[idx];
                let sx = f32::from_bits(slot.start_x_bits.load(Ordering::Relaxed));
                let sy = f32::from_bits(slot.start_y_bits.load(Ordering::Relaxed));
                let dx = x - sx;
                let dy = y - sy;
                if dx.abs() > TAP_MAX_MOVE_NORM || dy.abs() > TAP_MAX_MOVE_NORM {
                    slot.moved_far.store(1, Ordering::Relaxed);
                }

                // Sliding jari antar lane tetap meng-update hitbox secara mulus
                let new_lane = map_touch_to_lane(x, y);
                let old_lane = slot.lane.swap(new_lane, Ordering::AcqRel);
                if old_lane != new_lane {
                    rebuild_held_mask(prev_mask);
                }
            }
        }
        ACTION_UP => {
            if let Some(idx) = find_slot(pointer_id) {
                let slot = &POINTERS[idx];
                let sx = f32::from_bits(slot.start_x_bits.load(Ordering::Relaxed));
                let sy = f32::from_bits(slot.start_y_bits.load(Ordering::Relaxed));
                let moved_far = slot.moved_far.load(Ordering::Relaxed) != 0;
                let dx = x - sx;
                let dy = y - sy;

                if dx.abs() >= SWIPE_THRESHOLD_NORM || dy.abs() >= SWIPE_THRESHOLD_NORM {
                    let g = if dx.abs() > dy.abs() {
                        if dx > 0.0 {
                            GESTURE_SWIPE_RIGHT
                        } else {
                            GESTURE_SWIPE_LEFT
                        }
                    } else if dy > 0.0 {
                        GESTURE_SWIPE_DOWN
                    } else {
                        GESTURE_SWIPE_UP
                    };
                    PENDING_GESTURES.fetch_or(g, Ordering::AcqRel);
                } else if !moved_far {
                    PENDING_GESTURES.fetch_or(GESTURE_TAP_CONFIRM, Ordering::AcqRel);
                }

                slot.clear();
                rebuild_held_mask(prev_mask);
            }
        }
        ACTION_CANCEL => {
            for slot in &POINTERS {
                slot.clear();
            }
            LANE_HELD_MASK.store(0, Ordering::Release);
            if prev_mask != 0 {
                LANE_JUST_RELEASED_MASK.fetch_or(prev_mask, Ordering::AcqRel);
            }
        }
        _ => {}
    }
}

/// Snapshot status lane saat ini untuk gameplay/judgment thread.
#[allow(dead_code)]
#[inline]
pub fn get_held_mask() -> u8 {
    LANE_HELD_MASK.load(Ordering::Acquire)
}

#[allow(dead_code)]
#[inline]
pub fn take_just_pressed_mask() -> u8 {
    LANE_JUST_PRESSED_MASK.swap(0, Ordering::AcqRel)
}

#[allow(dead_code)]
#[inline]
pub fn take_just_released_mask() -> u8 {
    LANE_JUST_RELEASED_MASK.swap(0, Ordering::AcqRel)
}

/// Ambil & reset bitmask gestur menu terbaru tanpa mutex.
#[inline]
pub fn take_gestures() -> u8 {
    PENDING_GESTURES.swap(0, Ordering::AcqRel)
}

/// Bersihkan semua input tertahan (dipanggil saat onPause / pindah layar).
#[inline]
pub fn reset_all() {
    for slot in &POINTERS {
        slot.clear();
    }
    LANE_HELD_MASK.store(0, Ordering::Release);
    LANE_JUST_PRESSED_MASK.store(0, Ordering::Release);
    LANE_JUST_RELEASED_MASK.store(0, Ordering::Release);
    PENDING_GESTURES.store(0, Ordering::Release);
}
