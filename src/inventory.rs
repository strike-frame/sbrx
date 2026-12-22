use crate::SbrxFieldId;
use piston_window::*;
use piston_window::graphics::*;
use piston_window::wgpu_graphics::WgpuGraphics as G2d;
use rand::RngExt;
use std::collections::BTreeMap;

pub const ITEM_DROP_CHANCE: f64 = 0.10;

pub const ITEM_POOL: &[&str] = &[
    "dagger",
    "short sword",
    "combat knife",
    "long sword",
    "plasma blade",
    "steel buckler",
];

pub struct Inventory {
    pub open: bool,
    pub auto_close_timer: f64,
    pub items: BTreeMap<String, u32>,
    pub equipped: Option<String>,
}

impl Inventory {
    pub fn new() -> Self {
        Inventory {
            open: false,
            auto_close_timer: 0.0,
            items: BTreeMap::new(),
            equipped: None,
        }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            self.auto_close_timer = 3.0;
        } else {
            self.auto_close_timer = 0.0;
        }
    }

    pub fn update(&mut self, dt: f64) {
        if self.open {
            self.auto_close_timer -= dt;
            if self.auto_close_timer <= 0.0 {
                self.open = false;
                self.auto_close_timer = 0.0;
            }
        }
    }

    pub fn add_item(&mut self, name: &str) {
        *self.items.entry(name.to_string()).or_insert(0) += 1;
        self.open = true;
        self.auto_close_timer = 3.0;
    }

    pub fn toggle_equip(&mut self, name: &str) {
        if self.equipped.as_deref() == Some(name) {
            self.equipped = None;
        } else if self.items.contains_key(name) {
            self.equipped = Some(name.to_string());
        }
    }

    /// Handles a left-click in screen coordinates when the inventory is open.
    /// Returns true if the click hit the inventory panel.
    pub fn handle_click(&mut self, mouse_x: f64, mouse_y: f64, screen_width: f64) -> bool {
        if !self.open {
            return false;
        }

        let (panel_x, panel_y, panel_w, row_h, header_h, padding) =
            Self::layout(screen_width, self.items.len());
        let total_h = padding * 2.0 + header_h + (self.items.len().max(1) as f64) * row_h;

        if mouse_x < panel_x
            || mouse_x > panel_x + panel_w
            || mouse_y < panel_y
            || mouse_y > panel_y + total_h
        {
            return false;
        }

        let rows_top = panel_y + padding + header_h;
        if mouse_y >= rows_top {
            let row_idx = ((mouse_y - rows_top) / row_h) as usize;
            if let Some((name, _)) = self.items.iter().nth(row_idx) {
                let name_clone = name.clone();
                self.toggle_equip(&name_clone);
            }
        }
        self.auto_close_timer = 3.0;
        true
    }

    fn layout(screen_width: f64, _item_count: usize) -> (f64, f64, f64, f64, f64, f64) {
        let panel_w = 260.0;
        let panel_x = (screen_width - panel_w - 25.0).max(20.0);
        let panel_y = 80.0;
        let row_h = 22.0;
        let header_h = 26.0;
        let padding = 10.0;
        (panel_x, panel_y, panel_w, row_h, header_h, padding)
    }

    pub fn draw(&self, oc: Context, g: &mut G2d, glyphs: &mut Glyphs, screen_width: f64) {
        if !self.open {
            return;
        }

        let (panel_x, panel_y, panel_w, row_h, header_h, padding) =
            Self::layout(screen_width, self.items.len());
        let row_count = self.items.len().max(1);
        let panel_h = padding * 2.0 + header_h + (row_count as f64) * row_h;

        rectangle(
            [0.06, 0.06, 0.06, 0.90],
            [panel_x, panel_y, panel_w, panel_h],
            oc.transform,
            g,
        );
        rectangle(
            [0.45, 0.45, 0.45, 0.90],
            [panel_x, panel_y, panel_w, 1.0],
            oc.transform,
            g,
        );

        let font_size = 15;
        let header_color = [0.0, 1.0, 0.0, 1.0];
        let text_x = panel_x + padding;
        let mut cursor_y = panel_y + padding + font_size as f64;

        text::Text::new_color(header_color, font_size)
            .draw(
                "INVENTORY",
                glyphs,
                &oc.draw_state,
                oc.transform.trans(text_x, cursor_y),
                g,
            )
            .ok();

        cursor_y += header_h;

        if self.items.is_empty() {
            text::Text::new_color([0.5, 0.5, 0.5, 0.5], font_size)
                .draw(
                    " 0| (empty)",
                    glyphs,
                    &oc.draw_state,
                    oc.transform.trans(text_x, cursor_y),
                    g,
                )
                .ok();
            return;
        }

        for (name, count) in &self.items {
            let is_equipped = self.equipped.as_deref() == Some(name.as_str());
            let row_text = if is_equipped {
                format!("{}| {} [E]", count, name)
            } else {
                format!("{}| {}", count, name)
            };
            let color = if is_equipped {
                [0.2, 1.0, 0.2, 1.0]
            } else {
                [1.0, 1.0, 1.0, 1.0]
            };
            text::Text::new_color(color, font_size)
                .draw(
                    &row_text,
                    glyphs,
                    &oc.draw_state,
                    oc.transform.trans(text_x, cursor_y),
                    g,
                )
                .ok();
            cursor_y += row_h;
        }
    }
}

pub struct ItemDrop {
    pub item_name: String,
    pub x: f64,
    pub y: f64,
    pub drop_offset_y: f64,
    pub drop_vel_y: f64,
    pub flicker_timer: f64,
    pub field_id: SbrxFieldId,
}

impl ItemDrop {
    pub fn roll_random_drop(x: f64, y: f64, field_id: SbrxFieldId) -> Option<Self> {
        let mut rng = rand::rng();
        if rng.random_range(0.0..1.0) >= ITEM_DROP_CHANCE {
            return None;
        }
        let idx = rng.random_range(0..ITEM_POOL.len());
        Some(ItemDrop {
            item_name: ITEM_POOL[idx].to_string(),
            x,
            y,
            drop_offset_y: -40.0,
            drop_vel_y: -80.0,
            flicker_timer: 0.0,
            field_id,
        })
    }

    pub fn update(&mut self, dt: f64) {
        self.flicker_timer += dt;
        if self.drop_offset_y < 0.0 || self.drop_vel_y < 0.0 {
            self.drop_vel_y += 700.0 * dt;
            self.drop_offset_y += self.drop_vel_y * dt;
            if self.drop_offset_y >= 0.0 {
                self.drop_offset_y = 0.0;
                self.drop_vel_y = 0.0;
            }
        }
    }

    pub fn draw(&self, tc: Context, g: &mut G2d) {
        let is_white = ((self.flicker_timer * 14.0) as u64) % 2 == 0;
        let color = if is_white {
            [1.0, 1.0, 1.0, 1.0]
        } else {
            [0.0, 0.0, 0.0, 1.0]
        };
        let py = self.y + self.drop_offset_y;
        rectangle(color, [self.x - 1.5, py - 1.5, 3.0, 3.0], tc.transform, g);
    }

    pub fn is_hovered(&self, world_mouse_x: f64, world_mouse_y: f64) -> bool {
        let py = self.y + self.drop_offset_y;
        let dx = world_mouse_x - self.x;
        let dy = world_mouse_y - py;
        (dx * dx + dy * dy).sqrt() <= 20.0
    }

    pub fn draw_hover_label(&self, tc: Context, g: &mut G2d, glyphs: &mut Glyphs) {
        let label = format!("[{}]", self.item_name);
        let font_size = 14;
        let py = self.y + self.drop_offset_y;
        let text_w = glyphs.width(font_size, &label).unwrap_or(60.0);
        let pad = 3.0;
        let lx = self.x - text_w / 2.0;
        let ly = py - 12.0;
        rectangle(
            [0.0, 0.0, 0.0, 0.8],
            [
                lx - pad,
                ly - font_size as f64 - pad,
                text_w + pad * 2.0,
                font_size as f64 + pad * 2.0,
            ],
            tc.transform,
            g,
        );
        text::Text::new_color([1.0, 1.0, 1.0, 1.0], font_size)
            .draw(
                &label,
                glyphs,
                &tc.draw_state,
                tc.transform.trans(lx, ly),
                g,
            )
            .ok();
    }
}
