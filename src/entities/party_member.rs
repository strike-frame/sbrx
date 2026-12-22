use crate::audio::AudioManager;
use crate::combat::stats::Stats;
use crate::config::boundaries::{MAX_X, MAX_Y, MIN_X, MIN_Y};
use crate::entities::cpu_entity::CpuEntity;
use crate::game_state::{EntityState, FighterType};
use crate::graphics::fighter_textures::FighterTextures;
use piston_window::*;
use piston_window::graphics::*;
use piston_window::wgpu_graphics::WgpuGraphics as G2d;
use rand::RngExt;

const FOLLOW_SLOT_OFFSETS: [(f64, f64); 2] = [(-80.0, 35.0), (80.0, 35.0)];
const AGGRO_RANGE: f64 = 550.0;
const MELEE_RANGE: f64 = 95.0;
const RANGED_RANGE: f64 = 420.0;
const BASIC_ATTACK_COOLDOWN: f64 = 0.85;
const FOLLOW_STOP_DIST: f64 = 20.0;
const CATCHUP_DIST: f64 = 260.0;
const TELEPORT_DIST: f64 = 1200.0;

pub struct PartyMemberHit {
    pub cpu_index: usize,
    pub damage: f64,
    pub knockback_force: f64,
    pub source_x: f64,
    pub source_y: f64,
}

pub struct PartyMember {
    pub fighter_type: FighterType,
    pub x: f64,
    pub y: f64,
    pub active: bool,
    pub facing_left: bool,
    pub movement_active: bool,
    pub attack_cooldown: f64,
    pub attack_anim_timer: f64,
    pub attack_frame: usize,
    pub ranged_anim_timer: f64,
    pub ranged_target_x: f64,
    pub ranged_target_y: f64,
    pub follow_delay_timer: f64,
    pub was_following: bool,
    pub pending_sfx_name: Option<&'static str>,
    pub pending_sfx_remaining: u8,
    pub pending_sfx_timer: f64,
    pub pending_sfx_interval: f64,
}

impl PartyMember {
    pub fn new(fighter_type: FighterType) -> Self {
        PartyMember {
            fighter_type,
            x: 0.0,
            y: 0.0,
            active: false,
            facing_left: false,
            movement_active: false,
            attack_cooldown: 0.0,
            attack_anim_timer: 0.0,
            attack_frame: 0,
            ranged_anim_timer: 0.0,
            ranged_target_x: 0.0,
            ranged_target_y: 0.0,
            follow_delay_timer: 0.0,
            was_following: false,
            pending_sfx_name: None,
            pending_sfx_remaining: 0,
            pending_sfx_timer: 0.0,
            pending_sfx_interval: 0.0,
        }
    }

    pub fn place_near(&mut self, leader_x: f64, leader_y: f64, slot_index: usize) {
        let (ox, oy) = FOLLOW_SLOT_OFFSETS[slot_index % FOLLOW_SLOT_OFFSETS.len()];
        self.x = (leader_x + ox).clamp(MIN_X, MAX_X);
        self.y = (leader_y + oy).clamp(MIN_Y, MAX_Y);
        self.active = true;
        self.movement_active = false;
        self.follow_delay_timer = 0.0;
        self.was_following = false;
    }

    /// Updates movement (follow leader or engage nearby enemy) and performs basic attacks.
    /// Returns an optional hit if a basic attack landed this frame.
    pub fn update(
        &mut self,
        dt: f64,
        leader_x: f64,
        leader_y: f64,
        slot_index: usize,
        stats: &Stats,
        cpu_entities: &[CpuEntity],
        in_area: bool,
        audio_manager: &AudioManager,
    ) -> Option<PartyMemberHit> {
        if !self.active {
            self.place_near(leader_x, leader_y, slot_index);
        }

        if self.pending_sfx_remaining > 0 {
            self.pending_sfx_timer -= dt;
            if self.pending_sfx_timer <= 0.0 {
                if let Some(sfx) = self.pending_sfx_name {
                    audio_manager.play_sound_effect(sfx).ok();
                }
                self.pending_sfx_remaining -= 1;
                self.pending_sfx_timer = self.pending_sfx_interval;
            }
        }

        if self.attack_cooldown > 0.0 {
            self.attack_cooldown = (self.attack_cooldown - dt).max(0.0);
        }
        if self.attack_anim_timer > 0.0 {
            self.attack_anim_timer = (self.attack_anim_timer - dt).max(0.0);
            self.attack_frame = if self.attack_anim_timer > 0.12 { 0 } else { 1 };
        }
        if self.ranged_anim_timer > 0.0 {
            self.ranged_anim_timer = (self.ranged_anim_timer - dt).max(0.0);
        }

        // If too far from leader (e.g. after bike/jet/rush), snap to formation
        let dx_leader = leader_x - self.x;
        let dy_leader = leader_y - self.y;
        let dist_leader = (dx_leader * dx_leader + dy_leader * dy_leader).sqrt();
        if dist_leader > TELEPORT_DIST {
            self.place_near(leader_x, leader_y, slot_index);
            return None;
        }

        // Find nearest hostile, alive enemy within aggro range of the party member or leader
        let mut nearest_idx: Option<usize> = None;
        let mut nearest_dist = f64::MAX;
        for (i, cpu) in cpu_entities.iter().enumerate() {
            if cpu.is_dead() || cpu.entity_state != EntityState::Hostile {
                continue;
            }
            let d_self = ((cpu.x - self.x).powi(2) + (cpu.y - self.y).powi(2)).sqrt();
            let d_lead = ((cpu.x - leader_x).powi(2) + (cpu.y - leader_y).powi(2)).sqrt();
            if (d_self <= AGGRO_RANGE || d_lead <= AGGRO_RANGE) && d_self < nearest_dist {
                nearest_dist = d_self;
                nearest_idx = Some(i);
            }
        }

        let mut hit: Option<PartyMemberHit> = None;
        self.movement_active = false;

        if let Some(target_idx) = nearest_idx {
            let target = &cpu_entities[target_idx];
            let dx = target.x - self.x;
            let dy = target.y - self.y;
            let dist = (dx * dx + dy * dy).sqrt();
            self.facing_left = dx < 0.0;

            let is_ranged_fighter = self.fighter_type == FighterType::Soldier;
            let attack_range = if is_ranged_fighter {
                RANGED_RANGE
            } else {
                MELEE_RANGE
            };

            if dist > attack_range {
                let move_speed = stats.speed.run_speed.max(150.0);
                let step = (move_speed * dt).min(dist - attack_range * 0.85).max(0.0);
                if dist > 0.0 {
                    self.x += (dx / dist) * step;
                    self.y += (dy / dist) * step;
                    self.movement_active = true;
                }
            } else if self.attack_cooldown <= 0.0 {
                self.attack_cooldown = BASIC_ATTACK_COOLDOWN;
                if is_ranged_fighter && dist > MELEE_RANGE {
                    self.ranged_anim_timer = 0.24;
                    self.ranged_target_x = target.x;
                    self.ranged_target_y = target.y;
                    audio_manager.play_sound_effect("firearm").ok();
                    self.pending_sfx_name = Some("firearm");
                    self.pending_sfx_remaining = 2;
                    self.pending_sfx_interval = 0.08;
                    self.pending_sfx_timer = 0.08;
                    hit = Some(PartyMemberHit {
                        cpu_index: target_idx,
                        damage: stats.attack.ranged_damage,
                        knockback_force: 150.0,
                        source_x: self.x,
                        source_y: self.y,
                    });
                } else {
                    self.attack_anim_timer = 0.25;
                    self.attack_frame = 0;
                    let melee_sfx = match self.fighter_type {
                        FighterType::Raptor => "mantis_attack",
                        _ => "melee",
                    };
                    audio_manager.play_sound_effect(melee_sfx).ok();
                    self.pending_sfx_name = Some(melee_sfx);
                    self.pending_sfx_remaining = 1;
                    self.pending_sfx_interval = 0.12;
                    self.pending_sfx_timer = 0.12;
                    hit = Some(PartyMemberHit {
                        cpu_index: target_idx,
                        damage: stats.attack.melee_damage,
                        knockback_force: 200.0,
                        source_x: self.x,
                        source_y: self.y,
                    });
                }
            }
        } else {
            // Follow leader formation slot
            let (ox, oy) = FOLLOW_SLOT_OFFSETS[slot_index % FOLLOW_SLOT_OFFSETS.len()];
            let goal_x = leader_x + ox;
            let goal_y = leader_y + oy;
            let dx = goal_x - self.x;
            let dy = goal_y - self.y;
            let dist = (dx * dx + dy * dy).sqrt();

            if dist > FOLLOW_STOP_DIST {
                if !self.was_following {
                    self.was_following = true;
                    self.follow_delay_timer = rand::rng().random_range(0.25..=1.00);
                }
                if self.follow_delay_timer > 0.0 {
                    self.follow_delay_timer = (self.follow_delay_timer - dt).max(0.0);
                } else {
                    self.facing_left = dx < 0.0;
                    let follow_speed = if dist > CATCHUP_DIST {
                        stats.speed.run_speed.max(280.0)
                    } else {
                        stats.speed.run_speed.max(180.0)
                    };
                    let step = (follow_speed * dt).min(dist);
                    self.x += (dx / dist) * step;
                    self.y += (dy / dist) * step;
                    self.movement_active = true;
                }
            } else {
                self.was_following = false;
                self.follow_delay_timer = 0.0;
            }
        }

        if !in_area {
            self.x = self.x.clamp(MIN_X, MAX_X);
            self.y = self.y.clamp(MIN_Y, MAX_Y);
        }

        hit
    }

    pub fn draw(
        &self,
        c: Context,
        g: &mut G2d,
        textures: &FighterTextures,
        current_hp: f64,
        max_hp: f64,
    ) {
        if self.ranged_anim_timer > 0.0 {
            let sx = self.x;
            let sy = self.y;
            let ex = self.ranged_target_x;
            let ey = self.ranged_target_y;
            let ldx = ex - sx;
            let ldy = ey - sy;
            let bls = (ldx * ldx + ldy * ldy).sqrt();
            if bls > 0.0 {
                let mut rng = rand::rng();
                for (lm, ofr, col, w) in [
                    (0.7, 5.0, [0.8, 0.8, 1.0, 0.7], 1.0),
                    (1.2, 8.0, [0.7, 0.7, 0.9, 0.6], 1.5),
                ] {
                    let ox = rng.random_range(-ofr..ofr);
                    let oy = rng.random_range(-ofr..ofr);
                    let ndx = ldx / bls;
                    let ndy = ldy / bls;
                    let efx = sx + ndx * bls * lm + ox;
                    let efy = sy + ndy * bls * lm + oy;
                    line(col, w, [sx + ox, sy + oy, efx, efy], c.transform, g);
                }
            }
        }

        let tex = if self.attack_anim_timer > 0.0 {
            let idx = (self.attack_frame + 1).min(textures.strike.len() - 1);
            &textures.strike[idx]
        } else if self.ranged_anim_timer > 0.0 {
            &textures.ranged
        } else if self.movement_active {
            &textures.fwd
        } else {
            &textures.idle
        };

        let tex_w = tex.get_width() as f64;
        let tex_h = tex.get_height() as f64;
        let img_x = self.x - tex_w / 2.0;
        let img_y = self.y - tex_h / 2.0;

        if self.facing_left {
            let flip_transform = c.transform.trans(img_x + tex_w, img_y).scale(-1.0, 1.0);
            image(tex, flip_transform, g);
        } else {
            image(tex, c.transform.trans(img_x, img_y), g);
        }

        // Draw friendly green health bar above party member
        let hp_bar_width = 50.0;
        let hp_bar_height = 5.0;
        let hp_bar_y = self.y - (tex_h / 2.0 + 15.0);

        rectangle(
            [0.5, 0.5, 0.5, 1.0],
            [self.x - hp_bar_width / 2.0, hp_bar_y, hp_bar_width, hp_bar_height],
            c.transform,
            g,
        );

        let ratio = if max_hp > 0.0 {
            (current_hp / max_hp).clamp(0.0, 1.0)
        } else {
            0.0
        };
        rectangle(
            [0.0, 1.0, 0.0, 1.0],
            [
                self.x - hp_bar_width / 2.0,
                hp_bar_y,
                hp_bar_width * ratio,
                hp_bar_height,
            ],
            c.transform,
            g,
        );
    }
}
