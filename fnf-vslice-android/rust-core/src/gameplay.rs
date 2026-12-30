use std::path::Path;

use crate::asset_loader::SongChart;
use crate::audio_engine::AudioEngine;
use crate::input::{self, GESTURE_TAP_CONFIRM};

// ---------------------------------------------------------------------------
// Timing Windows Resmi Friday Night Funkin' (V-Slice) dalam milidetik
// ---------------------------------------------------------------------------
pub const WINDOW_SICK_MS: f64 = 45.0;
pub const WINDOW_GOOD_MS: f64 = 90.0;
pub const WINDOW_BAD_MS: f64 = 135.0;
pub const WINDOW_SHIT_MS: f64 = 160.0;

// Sustain grace window saat tombol dilepas sedikit sebelum ujung tail
const SUSTAIN_RELEASE_GRACE_MS: f64 = 120.0;
const SUSTAIN_SCORE_PER_SEC: f32 = 250.0;
const SUSTAIN_HEALTH_PER_SEC: f32 = 0.04;

// Skor & delta health resmi (skala health 0.0 ..= 2.0)
const SCORE_SICK: i32 = 350;
const SCORE_GOOD: i32 = 200;
const SCORE_BAD: i32 = 100;
const SCORE_SHIT: i32 = 50;
const SCORE_MISS: i32 = -10;

const HEALTH_SICK: f32 = 0.023;
const HEALTH_GOOD: f32 = 0.014;
const HEALTH_BAD: f32 = -0.005;
const HEALTH_SHIT: f32 = -0.025;
const HEALTH_MISS: f32 = -0.0475;

const MAX_POPUPS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judgement {
    Sick,
    Good,
    Bad,
    Shit,
    Miss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamePhase {
    Playing,
    GameOver,
    RetryConfirm,
}

#[derive(Debug, Clone, Copy)]
pub struct RuntimeNote {
    pub time_ms: f64,
    /// 0..3 = Player (LEFT, DOWN, UP, RIGHT), 4..7 = Opponent
    pub direction: u8,
    pub length_ms: f64,
    pub is_player: bool,
    pub hit: bool,
    pub missed: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct ActiveHold {
    pub end_time_ms: f64,
    pub lane: u8,
}

/// Pop-up rating & combo digits (Copy, fixed array = nol alokasi heap di loop 60 FPS).
#[derive(Debug, Clone, Copy)]
pub struct RatingPopup {
    pub active: bool,
    pub judgement: Judgement,
    pub combo: u32,
    pub age: f32,
    pub duration: f32,
    pub y_offset: f32,
    pub vel_y: f32,
}

impl RatingPopup {
    pub const fn empty() -> Self {
        Self {
            active: false,
            judgement: Judgement::Sick,
            combo: 0,
            age: 0.0,
            duration: 0.65,
            y_offset: 0.0,
            vel_y: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SingAnimRequest {
    pub lane: u8,
    pub hold_timer: f32,
}

pub struct GameplayState {
    pub phase: GamePhase,
    pub score: i32,
    pub combo: u32,
    pub max_combo: u32,
    pub misses: u32,
    pub health: f32,
    pub scroll_speed: f32,

    pub notes: Vec<RuntimeNote>,
    pub active_holds: [Option<ActiveHold>; 4],

    // Animasi karakter terakhir yang dipicu note player / opponent
    pub bf_sing: Option<SingAnimRequest>,
    pub opp_sing: Option<SingAnimRequest>,

    // Fixed ring-buffer pop-up rating & combo (zero-alloc)
    pub popups: [RatingPopup; MAX_POPUPS],
    popup_cursor: usize,

    // Path retry Game Over (opsional dari BYOA)
    pub retry_timer: f32,
    pub game_over_elapsed: f32,
    pub game_over_music_started: bool,

    // Cached current song paths untuk retry
    pub last_inst_path: Option<String>,
    pub last_voices_path: Option<String>,
    pub loss_sfx_path: Option<String>,
    pub game_over_music_path: Option<String>,
    pub game_over_end_path: Option<String>,
}

impl Default for GameplayState {
    fn default() -> Self {
        Self::new()
    }
}

impl GameplayState {
    pub fn new() -> Self {
        Self {
            phase: GamePhase::Playing,
            score: 0,
            combo: 0,
            max_combo: 0,
            misses: 0,
            health: 1.0,
            scroll_speed: 2.6,
            notes: Vec::with_capacity(2048),
            active_holds: [None; 4],
            bf_sing: None,
            opp_sing: None,
            popups: [RatingPopup::empty(); MAX_POPUPS],
            popup_cursor: 0,
            retry_timer: 0.0,
            game_over_elapsed: 0.0,
            game_over_music_started: false,
            last_inst_path: None,
            last_voices_path: None,
            loss_sfx_path: None,
            game_over_music_path: None,
            game_over_end_path: None,
        }
    }

    pub fn load_chart(&mut self, chart: &SongChart, difficulty: &str) {
        self.reset_run_stats();
        self.notes.clear();

        if let Some(&speed) = chart.scroll_speed.get(difficulty).or_else(|| chart.scroll_speed.get("default")) {
            self.scroll_speed = speed.clamp(0.5, 6.0);
        }

        if let Some(list) = chart
            .notes
            .get(difficulty)
            .or_else(|| chart.notes.get("normal"))
            .or_else(|| chart.notes.values().next())
        {
            for n in list {
                let dir = (n.direction.max(0) as u8) % 8;
                let is_player = dir < 4;
                self.notes.push(RuntimeNote {
                    time_ms: n.time_ms,
                    direction: dir % 4,
                    length_ms: n.length_ms.max(0.0),
                    is_player,
                    hit: false,
                    missed: false,
                });
            }
            self.notes.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
        }
    }

    pub fn reset_run_stats(&mut self) {
        self.phase = GamePhase::Playing;
        self.score = 0;
        self.combo = 0;
        self.max_combo = 0;
        self.misses = 0;
        self.health = 1.0;
        self.active_holds = [None; 4];
        self.bf_sing = None;
        self.opp_sing = None;
        self.retry_timer = 0.0;
        self.game_over_elapsed = 0.0;
        self.game_over_music_started = false;
        for p in &mut self.popups {
            p.active = false;
        }
        for n in &mut self.notes {
            n.hit = false;
            n.missed = false;
        }
    }

    /// Update inti per frame (60 FPS, bebas alokasi heap).
    pub fn update(&mut self, dt_sec: f32, audio: &mut AudioEngine) {
        self.update_popups(dt_sec);
        self.update_sing_timers(dt_sec);

        match self.phase {
            GamePhase::Playing => {
                let song_pos_ms = audio.get_song_position_ms();
                self.update_opponent_notes(song_pos_ms);
                self.process_player_presses(song_pos_ms, audio);
                self.process_sustain_holds(song_pos_ms, dt_sec, audio);
                self.process_missed_notes(song_pos_ms, audio);

                if self.health <= 0.0 {
                    self.enter_game_over(audio);
                }
            }
            GamePhase::GameOver => {
                self.game_over_elapsed += dt_sec;

                // Setelah SFX blue balls selesai (~2.4s), mulai musik loop Game Over
                if !self.game_over_music_started && self.game_over_elapsed >= 2.4 {
                    self.game_over_music_started = true;
                    if let Some(ref p) = self.game_over_music_path {
                        let _ = audio.play_song(Path::new(p), None);
                    }
                }

                // Tap layar untuk Retry (sesuai alur GameOverSubState resmi)
                let gestures = input::take_gestures();
                if (gestures & GESTURE_TAP_CONFIRM) != 0 && self.game_over_elapsed > 0.5 {
                    self.phase = GamePhase::RetryConfirm;
                    self.retry_timer = 1.2;
                    audio.stop();
                    if let Some(ref p) = self.game_over_end_path {
                        let _ = audio.play_song(Path::new(p), None);
                    }
                }
            }
            GamePhase::RetryConfirm => {
                self.retry_timer -= dt_sec;
                if self.retry_timer <= 0.0 {
                    self.reset_run_stats();
                    if let Some(inst) = self.last_inst_path.clone() {
                        let voices = self.last_voices_path.clone();
                        let _ = audio.play_song(
                            Path::new(&inst),
                            voices.as_deref().map(Path::new),
                        );
                    }
                }
            }
        }
    }

    fn enter_game_over(&mut self, audio: &mut AudioEngine) {
        self.health = 0.0;
        self.phase = GamePhase::GameOver;
        self.game_over_elapsed = 0.0;
        self.game_over_music_started = false;
        self.active_holds = [None; 4];
        audio.stop();
        if let Some(ref sfx) = self.loss_sfx_path {
            let _ = audio.play_song(Path::new(sfx), None);
        }
    }

    fn update_opponent_notes(&mut self, song_pos_ms: f64) {
        for note in &mut self.notes {
            if !note.is_player && !note.hit && song_pos_ms >= note.time_ms {
                note.hit = true;
                self.opp_sing = Some(SingAnimRequest {
                    lane: note.direction,
                    hold_timer: 0.35 + (note.length_ms as f32) * 0.001,
                });
            }
        }
    }

    fn process_player_presses(&mut self, song_pos_ms: f64, audio: &mut AudioEngine) {
        let just_pressed = input::take_just_pressed_mask();
        if just_pressed == 0 {
            return;
        }

        for lane in 0u8..4u8 {
            if (just_pressed & (1 << lane)) == 0 {
                continue;
            }

            // Cari note terdekat pada lane yang masih di dalam window <= 160 ms
            let mut best_idx: Option<usize> = None;
            let mut best_diff = WINDOW_SHIT_MS + 0.001;

            for (i, note) in self.notes.iter().enumerate() {
                if !note.is_player || note.hit || note.missed || note.direction != lane {
                    continue;
                }
                let diff = (note.time_ms - song_pos_ms).abs();
                if diff <= WINDOW_SHIT_MS && diff < best_diff {
                    best_diff = diff;
                    best_idx = Some(i);
                }
                if note.time_ms > song_pos_ms + WINDOW_SHIT_MS {
                    break;
                }
            }

            if let Some(idx) = best_idx {
                let judgement = classify_timing(best_diff);
                let length_ms = self.notes[idx].length_ms;
                self.notes[idx].hit = true;
                self.apply_judgement(judgement, lane, audio);

                if length_ms > 0.0 && judgement != Judgement::Miss {
                    self.active_holds[lane as usize] = Some(ActiveHold {
                        end_time_ms: self.notes[idx].time_ms + length_ms,
                        lane,
                    });
                }
            }
        }
    }

    fn process_sustain_holds(&mut self, song_pos_ms: f64, dt_sec: f32, audio: &mut AudioEngine) {
        let held_mask = input::get_held_mask();

        for lane in 0usize..4usize {
            let hold = match self.active_holds[lane] {
                Some(h) => h,
                None => continue,
            };

            if song_pos_ms >= hold.end_time_ms {
                self.active_holds[lane] = None;
                continue;
            }

            let is_held = (held_mask & (1 << lane)) != 0;
            if is_held {
                // Tahan audio vokal aktif, skor & health bertambah bertahap, animasi tahanan BF aktif
                audio.set_voices_volume(1.0);
                self.score += (SUSTAIN_SCORE_PER_SEC * dt_sec) as i32;
                self.health = (self.health + SUSTAIN_HEALTH_PER_SEC * dt_sec).clamp(0.0, 2.0);
                self.bf_sing = Some(SingAnimRequest {
                    lane: hold.lane,
                    hold_timer: 0.18,
                });
            } else if song_pos_ms + SUSTAIN_RELEASE_GRACE_MS < hold.end_time_ms {
                // Dilepas terlalu cepat: potong audio vokal & beri penalti miss
                self.active_holds[lane] = None;
                audio.set_voices_volume(0.0);
                self.misses += 1;
                self.combo = 0;
                self.score += SCORE_MISS;
                self.health = (self.health + HEALTH_MISS).clamp(0.0, 2.0);
                self.spawn_popup(Judgement::Miss, 0);
            }
        }
    }

    fn process_missed_notes(&mut self, song_pos_ms: f64, audio: &mut AudioEngine) {
        let len = self.notes.len();
        for i in 0..len {
            let (is_player, hit, missed, time_ms, direction) = {
                let n = &self.notes[i];
                (n.is_player, n.hit, n.missed, n.time_ms, n.direction)
            };
            if !is_player || hit || missed {
                continue;
            }
            if song_pos_ms > time_ms + WINDOW_SHIT_MS {
                self.notes[i].missed = true;
                self.apply_judgement(Judgement::Miss, direction, audio);
            } else if time_ms > song_pos_ms {
                break;
            }
        }
    }

    fn apply_judgement(&mut self, j: Judgement, lane: u8, audio: &mut AudioEngine) {
        match j {
            Judgement::Sick => {
                self.score += SCORE_SICK;
                self.health = (self.health + HEALTH_SICK).clamp(0.0, 2.0);
                self.combo += 1;
                self.max_combo = self.max_combo.max(self.combo);
                audio.set_voices_volume(1.0);
                self.bf_sing = Some(SingAnimRequest { lane, hold_timer: 0.35 });
            }
            Judgement::Good => {
                self.score += SCORE_GOOD;
                self.health = (self.health + HEALTH_GOOD).clamp(0.0, 2.0);
                self.combo += 1;
                self.max_combo = self.max_combo.max(self.combo);
                audio.set_voices_volume(1.0);
                self.bf_sing = Some(SingAnimRequest { lane, hold_timer: 0.35 });
            }
            Judgement::Bad => {
                self.score += SCORE_BAD;
                self.health = (self.health + HEALTH_BAD).clamp(0.0, 2.0);
                self.combo = 0;
                audio.set_voices_volume(1.0);
                self.bf_sing = Some(SingAnimRequest { lane, hold_timer: 0.30 });
            }
            Judgement::Shit => {
                self.score += SCORE_SHIT;
                self.health = (self.health + HEALTH_SHIT).clamp(0.0, 2.0);
                self.combo = 0;
                audio.set_voices_volume(0.0);
                self.bf_sing = Some(SingAnimRequest { lane, hold_timer: 0.25 });
            }
            Judgement::Miss => {
                self.score += SCORE_MISS;
                self.health = (self.health + HEALTH_MISS).clamp(0.0, 2.0);
                self.combo = 0;
                self.misses += 1;
                audio.set_voices_volume(0.0);
            }
        }
        self.spawn_popup(j, self.combo);
    }

    fn spawn_popup(&mut self, judgement: Judgement, combo: u32) {
        let slot = &mut self.popups[self.popup_cursor];
        *slot = RatingPopup {
            active: true,
            judgement,
            combo,
            age: 0.0,
            duration: 0.65,
            y_offset: 0.0,
            vel_y: -180.0,
        };
        self.popup_cursor = (self.popup_cursor + 1) % MAX_POPUPS;
    }

    fn update_popups(&mut self, dt_sec: f32) {
        for p in &mut self.popups {
            if !p.active {
                continue;
            }
            p.age += dt_sec;
            if p.age >= p.duration {
                p.active = false;
                continue;
            }
            p.vel_y += 550.0 * dt_sec;
            p.y_offset += p.vel_y * dt_sec;
        }
    }

    fn update_sing_timers(&mut self, dt_sec: f32) {
        if let Some(ref mut s) = self.bf_sing {
            s.hold_timer -= dt_sec;
            if s.hold_timer <= 0.0 {
                self.bf_sing = None;
            }
        }
        if let Some(ref mut s) = self.opp_sing {
            s.hold_timer -= dt_sec;
            if s.hold_timer <= 0.0 {
                self.opp_sing = None;
            }
        }
    }
}

#[inline]
pub fn classify_timing(abs_diff_ms: f64) -> Judgement {
    if abs_diff_ms <= WINDOW_SICK_MS {
        Judgement::Sick
    } else if abs_diff_ms <= WINDOW_GOOD_MS {
        Judgement::Good
    } else if abs_diff_ms <= WINDOW_BAD_MS {
        Judgement::Bad
    } else if abs_diff_ms <= WINDOW_SHIT_MS {
        Judgement::Shit
    } else {
        Judgement::Miss
    }
}
