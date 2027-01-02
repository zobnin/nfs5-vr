//! Touch navigation uses the original game's pointer, profile editor, selectable
//! widgets, confirmation dialogs and pause menu. No separate campaign state.
use crate::*;

const ROWS: [&str; 4] = ["1234567890", "QWERTYUIOP", "ASDFGHJKL-", "ZXCVBNM .<"];
const KEY_W: f32 = 45.0;
const KEY_H: f32 = 34.0;
const KEY_X: f32 = (640.0 - KEY_W * 10.0) / 2.0;
const KEY_Y: f32 = 10.0;
// Fit the four rows between the save dialog's title strip and name field.
const REPLAY_KEY_Y: f32 = BILLBOARD.1 + 30.0;

#[derive(Clone, Copy)]
enum Keyboard {
    Text,
    Numbers,
}

impl Keyboard {
    fn dialog(d: &nfs_game::dialog::Dialog) -> Option<Self> {
        let field = d.field.as_ref()?;
        d.up.then_some(if field.digits { Self::Numbers } else { Self::Text })
    }

    fn rows(self) -> &'static [&'static str] {
        match self {
            Self::Numbers => &["1234567890<"],
            Self::Text => &ROWS,
        }
    }

    fn key_at(self, point: (f32, f32)) -> Option<char> {
        keyboard_hit(point, KEY_Y, self.rows())
    }
}

fn row_left(keys: &str) -> f32 {
    (640.0 - KEY_W * keys.len() as f32) / 2.0
}

fn keyboard_hit((x, y): (f32, f32), top: f32, rows: &[&str]) -> Option<char> {
    let row = (y - top) / KEY_H;
    if !(0.0..rows.len() as f32).contains(&row) {
        return None;
    }
    let keys = rows[row as usize];
    let col = (x - row_left(keys)) / KEY_W;
    (0.0..keys.len() as f32).contains(&col).then(|| keys.as_bytes()[col as usize] as char)
}

#[cfg(any(target_os = "android", test))]
fn dialog_key(d: &mut nfs_game::dialog::Dialog, c: char) -> Option<u8> {
    if c == '<' { d.backspace() } else { d.type_char(c) }
}

fn key_label(key: char) -> String {
    match key {
        '<' => "DEL".into(),
        ' ' => "SP".into(),
        c => c.to_string(),
    }
}

// Use OpenXR button edges for actions, so holding A to enter cannot take a picture.
#[cfg(any(target_os = "android", test))]
fn photo_pad(sticks: [[f32; 2]; 2], axes: [f32; 3], held: [bool; 6], pressed: [bool; 6], menu: bool) -> nfs_input::gamepad::PhotoPad {
    use nfs_input::gamepad::{PhotoPad, photo_deadzone};
    let [left, right] = sticks.map(|[x, y]| (photo_deadzone(x), photo_deadzone(y)));
    PhotoPad {
        left,
        right,
        trigger_left: axes[2],
        trigger_right: axes[1],
        dpad_down: held[0],
        dpad_up: held[2],
        south: pressed[3],
        east: pressed[4] || menu,
        north: pressed[1],
        ..Default::default()
    }
}

// The race HUD uses centred logical pixels, not the front end's
// letterboxed coordinates. Invert Hud::place for the entire panel.
#[cfg(any(target_os = "android", test))]
fn replay_point([u, v]: [f32; 2]) -> (f32, f32) {
    let (w, h) = Hud::screen();
    let (ox, oy) = Hud::origin();
    (u * w - ox, v * h - oy)
}

#[cfg(any(target_os = "android", test))]
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum ReplayHit {
    Key(char),
    Save(usize),
    Overwrite(usize),
    Retry,
    Page(u8),
}

#[cfg(any(target_os = "android", test))]
impl ReplayHit {
    fn save_at(point: (f32, f32), overwrite: bool) -> Option<Self> {
        let buttons = if overwrite { Hud::yes_no_buttons() } else { Hud::replay_save_buttons() };
        if let Some(i) = buttons.into_iter().position(|b| Hud::over_button(b, Some(point))) {
            return Some(if overwrite { Self::Overwrite(i) } else { Self::Save(i) });
        }
        if overwrite { None } else { keyboard_hit(point, REPLAY_KEY_Y, &ROWS).map(Self::Key) }
    }

    // A trigger released off the panel, over a different item, or over
    // a newly opened dialog must not answer the original press.
    fn release(pressed: &mut Option<Self>, over: Option<Self>) -> Option<Self> {
        pressed.take().filter(|hit| Some(*hit) == over)
    }
}

impl App {
    fn quest_keyboard_target(&self) -> Option<Keyboard> {
        if let Some((dialog, _)) = &self.fe.dialog {
            return Keyboard::dialog(dialog);
        }
        if !self.fe.layout_name.as_deref()?.eq_ignore_ascii_case("createplayer") {
            return None;
        }
        self.fe.layout_preview.as_ref()?.focused_input().map(|_| Keyboard::Text)
    }

    /// The keyboard sits above the original name field and does not cover the portraits.
    pub(crate) fn quest_keyboard(&self, out: &mut Vec<Sprite>, aspect: f32) {
        let Some(keyboard) = self.quest_keyboard_target() else { return };
        let Some(font) = self.fe.menu.as_ref().and_then(|m| m.font.as_ref()) else {
            return;
        };
        let Some(layout) = self.fe.layout_preview.as_ref() else { return };
        let texture = layout.white_texture();
        let selected = self.fe.cursor.and_then(|p| keyboard.key_at(p));
        for (row, keys) in keyboard.rows().iter().enumerate() {
            for (col, key) in keys.chars().enumerate() {
                let x = row_left(keys) + KEY_W * col as f32;
                let y = KEY_Y + KEY_H * row as f32;
                let (pos, size) = nfs_game::layout::design_place(aspect, x + 1.0, y + 1.0, KEY_W - 2.0, KEY_H - 2.0);
                let hot = selected == Some(key);
                let color = if hot {
                    [1.0, 0.69, 0.05, 1.0]
                } else {
                    [0.065, 0.083, 0.11, 0.96]
                };
                out.push(Sprite {
                    texture,
                    pos,
                    size,
                    color,
                    uv_min: [0.0; 2],
                    uv_max: [1.0; 2],
                    rotation: 0.0,
                    pivot: [0.0; 2],
                    tri: None,
                    corner_colors: None,
                    depth: None,
                });
                let label = key_label(key);
                let (ox, oy, w, h) = font.measure_box(&label);
                let unit = (19.0 / font.line_px()).min((KEY_W - 7.0) / w.max(1.0));
                let x = x + (KEY_W - w * unit) * 0.5 - ox * unit;
                let y = y + (KEY_H - h * unit) * 0.5 - oy * unit;
                let (pos, _) = nfs_game::layout::design_place(aspect, x, y, 0.0, 0.0);
                let ink = if hot {
                    [0.04, 0.04, 0.05, 1.0]
                } else {
                    [0.93, 0.95, 0.99, 1.0]
                };
                out.extend(font.sprites(&label, pos, unit * font.line_px() / 480.0, ink));
            }
        }
    }

    /// The front end and HReplaySave share a key layout, but the replay
    /// is rendered by the race HUD and has no front-end font or widgets.
    pub(crate) fn quest_replay_keyboard(h: &Hud, out: &mut Vec<Sprite>, aspect: f32, cursor: Option<(f32, f32)>) {
        let selected = cursor.and_then(|point| keyboard_hit(point, REPLAY_KEY_Y, &ROWS));
        for (row, keys) in ROWS.iter().enumerate() {
            for (col, key) in keys.chars().enumerate() {
                let x = KEY_X + KEY_W * col as f32;
                let y = REPLAY_KEY_Y + KEY_H * row as f32;
                let hot = selected == Some(key);
                let dark = [0.065, 0.083, 0.11, 1.];
                let fill = if hot { [1., 0.69, 0.05, 1.] } else { dark };
                out.push(h.quad(aspect, x + 1., y + 1., KEY_W - 2., KEY_H - 2., fill));
                let label = key_label(key);
                let tx = x + (KEY_W - h.text_width(&label, 18.)) * 0.5;
                h.text(out, aspect, &label, (tx, y + 8.), 18., if hot { dark } else { [1.; 4] });
            }
        }
    }

    #[cfg(target_os = "android")]
    fn quest_replay_hit(&self, point: (f32, f32)) -> Option<ReplayHit> {
        if self.replay_save.up {
            return ReplayHit::save_at(point, self.replay_save.overwrite);
        }
        let page = self.hud_state.pages.page;
        self.results.as_ref()?;
        let kind = self.result_pages().get(page as usize).copied()?;
        if kind == ResultPage::MissionSummary && self.mission_result.is_some_and(|(passed, _)| !passed)
            && Hud::over_button(Hud::mission_button(), Some(point))
        {
            return Some(ReplayHit::Retry);
        }
        let (x, y, w, h) = BILLBOARD;
        ((x..x + w).contains(&point.0) && (y..y + h).contains(&point.1)).then_some(ReplayHit::Page(page))
    }

    #[cfg(target_os = "android")]
    fn quest_replay_pointer(&mut self, t: nfs_renderer::QuestInput) -> bool {
        use nfs_input::MenuNav as N;
        let (w, h) = self.hud_logical();
        Hud::set_screen(w, h);
        self.fe.pointer_px = None;
        self.fe.cursor = t.pointer.map(replay_point);
        let Some(point) = self.fe.cursor.filter(|_| t.focused) else {
            self.touch.quest.replay_press = None;
            self.fe.mouse_down = false;
            return false;
        };
        let Some(down) = t.click else { return false };
        let hit = self.quest_replay_hit(point);
        if down {
            self.touch.quest.replay_press = hit;
            self.fe.mouse_down = hit.is_some();
            // HReplay consumes a press in the race frame pump. Leave
            // dialogs to the release and never click through a modal.
            return hit.is_some() || (!self.replay_save.up && self.replay_bar_latch());
        }
        self.fe.mouse_down = false;
        let Some(hit) = ReplayHit::release(&mut self.touch.quest.replay_press, hit) else { return false };
        match hit {
            ReplayHit::Key(c) => {
                self.replay_save.type_char(if c == '<' { '\u{8}' } else { c });
            }
            ReplayHit::Save(i) => {
                // Empty names use the same first free Replay<n> as A.
                self.pad_replay_save_key(if i == 0 { N::Select } else { N::Back });
            }
            ReplayHit::Overwrite(i) => self.replay_overwrite_click(i),
            ReplayHit::Retry => self.input.pad_menu.push(N::Alt),
            ReplayHit::Page(_) => self.input.pad_menu.push(N::Select),
        }
        self.fe_sound(9);
        true
    }

    #[cfg(target_os = "android")]
    fn quest_pointer(&mut self, t: nfs_renderer::QuestInput, event_loop: &LoopCtl) {
        if !t.focused || (t.pointer.is_none() && t.click == Some(false)) {
            if self.fe.mouse_down {
                self.fe_end_pointer_capture();
                self.fe.dialog_press = false;
            }
            return;
        }
        if let Some([u, v]) = t.pointer {
            let aspect = self.renderer.as_ref().map_or(1.6, |r| r.aspect());
            let point = nfs_game::layout::design_unplace(aspect, u, v);
            self.fe.cursor = Some(point);
            self.fe.pad_target = None;
            self.fe.pad_return = None;
            self.fe_pointer_moved();
            if self.quest_control_pointer(point, t.click) {
                return;
            }
            if let Some(down) = t.click {
                if !self.fe.mouse_down
                    && let Some(keyboard) = self.quest_keyboard_target()
                    && let Some(c) = keyboard.key_at(point)
                {
                    // A key never starts a mouse press. Releasing over OK must not submit the dialog.
                    if !down || self.fe_input_swallowed() { return; }
                    if let Some((d, _)) = self.fe.dialog.as_mut() {
                        if let Some(sound) = dialog_key(d, c) {
                            self.fe_sound(sound as usize);
                        }
                    } else if let Some(layout) = self.fe.layout_preview.as_mut()
                        && let Some(i) = layout.focused_input()
                    {
                        if c == '<' {
                            layout.backspace(i);
                        } else {
                            self.fe_input_key(i, c);
                        }
                        self.bind_player_buttons();
                        self.fe_sound(9);
                    }
                } else if down || self.fe.mouse_down {
                    self.fe_left_button(event_loop, down);
                }
            }
        }
    }

    #[cfg(target_os = "android")]
    pub(crate) fn quest_poll(&mut self, event_loop: &LoopCtl, menu: bool) -> Option<bool> {
        use nfs_input::MenuNav as N;
        use nfs_renderer::QuestView;
        let photo = !menu && self.photo.active;
        let replay = !menu && !photo && self.quest_replay_panel();
        let mode = if menu {
            QuestView::Menu
        } else if photo {
            QuestView::Photo
        } else if replay {
            QuestView::Replay
        } else {
            QuestView::Race
        };
        let t = match self.renderer.as_mut()?.quest_begin(mode, &mut self.touch.quest.display) {
            Ok(input) => input?,
            Err(error) => {
                tracing::error!("OpenXR frame failed: {error:#}");
                event_loop.exit();
                return Some(false);
            }
        };
        if t.exit {
            event_loop.exit();
            return Some(false);
        }
        // Use the same focus sample as the simulation, even if SDL is still active.
        if let Some(audio) = &self.snd.audio {
            audio.set_focus_paused(!t.focused);
        }
        if t.focused {
            self.quest_confirm_display();
        }
        let dialog = menu || replay || photo || self.paused || self.net_notice.is_some();
        let scroll_enabled = menu && t.focused && t.click.is_none() && !self.fe.mouse_down
            && self.fe.dialog.is_none() && !self.fe_input_swallowed();
        let scroll = self.touch.quest.scroll.sample(t.sticks[1][1], scroll_enabled, Instant::now());
        let driving = t.focused && !dialog && !t.menu;
        let pulse = self.gamepads.controller_pulse.take();
        let renderer = self.renderer.as_mut()?;
        let dt = renderer.quest_frame_interval().unwrap_or_default().as_secs_f32();
        let axes = self.touch.quest.pedals.sample(t.axes, dt, driving && !self.follow_road);
        if !driving || self.follow_road {
            renderer.quest_stop_feedback();
        } else if let Some(pulse) = pulse {
            renderer.quest_pulse(pulse.hands, pulse.duration_ms, pulse.impact);
        }
        if !replay && self.touch.quest.replay_press.take().is_some() {
            self.fe.mouse_down = false;
        }
        if !menu {
            self.input.cockpit_axes = (!self.follow_road && !replay && !photo).then_some(axes);
            self.quest_drive(driving, t.held, t.pressed);
            if photo {
                self.photo.quest_pad = Some(photo_pad(t.sticks, t.axes, t.held, t.pressed, t.menu));
                if t.pressed[5] {
                    self.photo.hint = !self.photo.hint;
                }
                return Some(t.focused);
            }
            if replay && self.quest_replay_pointer(t) {
                return Some(t.focused);
            }
            if !replay {
                self.fe.cursor = None;
                self.fe.pointer_px = None;
            }
            if t.menu && !self.paused {
                self.input.pulse(Action::Pause);
            }
        } else {
            self.input.cockpit_axes = None;
            if (t.back || t.select || t.click == Some(true)) && self.fe_callback_key(0x1B) {
                return Some(t.focused);
            }
            self.quest_pointer(t, event_loop);
            if self.fe.menu.is_none() {
                return Some(t.focused);
            }
            // Off the panel the last cursor is stale. A drop-down or a
            // selection made with the left stick still owns the scroll.
            if let Some(key) = scroll
                && (t.pointer.is_some() || self.fe.pad_target.is_some() || self.fe.layout_open_combo.is_some())
            {
                self.input.pad_menu.push(key);
            }
        }
        if dialog && t.focused {
            for (pressed, key) in [
                (t.direction[0] < 0, N::Left),
                (t.direction[0] > 0, N::Right),
                (t.direction[1] > 0, N::Up),
                (t.direction[1] < 0, N::Down),
                (t.select, N::Select),
                (t.back || (t.menu && self.paused), N::Back),
                (t.y, if menu { N::Start } else { N::Alt }),
                (menu && t.menu, N::View),
                (menu && t.options, N::Alt),
                (t.left_grip, N::Prev),
                (t.right_grip, N::Next),
            ] {
                if pressed {
                    self.input.pad_menu.push(key);
                }
            }
        }
        Some(t.focused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_ray_hits_every_cell_and_modal_button_at_panel_aspects() {
        let old = Hud::screen();
        for aspect in [4128. / 2208., 16. / 9., 4. / 3., 1.5] {
            let (w, h) = App::quest_replay_size(aspect);
            Hud::set_screen(w, h);
            assert_eq!(h, 480);
            let ray = |x, y| replay_point(Hud::place(aspect, x, y, 1., 1.).0);
            let (cells, _) = Hud::bar_geometry();
            for (i, &(x, y)) in cells.iter().enumerate() {
                let (x, y) = ray(x + 10., y + 9.);
                assert_eq!(nfs_game::replay::bar_cell_at(&cells, x as i32, y as i32), Some(i));
            }
            for (i, (x, y)) in Hud::replay_save_buttons().into_iter().enumerate() {
                assert_eq!(ReplayHit::save_at(ray(x + 71., y + 9.), false), Some(ReplayHit::Save(i)));
            }
            for (i, (x, y)) in Hud::yes_no_buttons().into_iter().enumerate() {
                assert_eq!(ReplayHit::save_at(ray(x + 71., y + 9.), true), Some(ReplayHit::Overwrite(i)));
            }
            let key = ray(KEY_X + 12., REPLAY_KEY_Y + 12.);
            assert_eq!(ReplayHit::save_at(key, false), Some(ReplayHit::Key('1')));
            assert_eq!(ReplayHit::save_at(key, true), None);
        }
        Hud::set_screen(old.0 as u32, old.1 as u32);
    }

    #[test]
    fn replay_release_only_confirms_the_same_control_once() {
        use ReplayHit::*;
        for (start, end) in [(Save(0), Some(Overwrite(0))), (Retry, Some(Page(1))), (Key('S'), None)] {
            let mut held = Some(start);
            assert_eq!(ReplayHit::release(&mut held, end), None);
            assert_eq!(held, None);
        }
        let mut held = Some(Save(0));
        assert_eq!(ReplayHit::release(&mut held, Some(Save(0))), Some(Save(0)));
        assert_eq!(ReplayHit::release(&mut held, Some(Save(0))), None);
    }

    #[test]
    fn photo_uses_analogue_axes_and_button_edges_without_a_menu_click() {
        let mut held = [false; 6];
        held[3] = true;
        held[2] = true;
        let pad = |pressed, menu| photo_pad([[0.1, 1.], [-1., 0.5]], [0., 0.7, 0.2], held, pressed, menu);
        let still = pad([false; 6], false);
        assert_eq!(still.left, (0., 1.));
        assert_eq!(still.right.0, -1.);
        assert!(still.right.1 > 0.);
        assert_eq!((still.trigger_right, still.trigger_left), (0.7, 0.2));
        assert!(still.dpad_up && !still.dpad_down && !still.south && !still.east);
        let press = |i: usize| pad(std::array::from_fn(|j| i == j), false);
        assert!(press(3).south && press(1).north);
        assert!(press(4).east && pad([false; 6], true).east);
    }

    #[test]
    fn dialog_keys_respect_type_length_delete_and_modal_state() {
        use nfs_game::dialog::{Dialog, DialogKind};
        let mut notice = Dialog::new(DialogKind::One, String::new(), [0, 0]);
        notice.raise(0);
        assert!(Keyboard::dialog(&notice).is_none());
        for (digits, max, typed, expected) in [
            (true, 2, "789<0", "70"),
            (true, 8, "123456789<0", "12345670"),
            (false, 12, "JIM 2<3", "JIM 3"),
        ] {
            let mut d = Dialog::input(String::new(), digits, max);
            assert!(Keyboard::dialog(&d).is_none());
            d.raise(0);
            let kb = Keyboard::dialog(&d).unwrap();
            assert_eq!(kb.rows().len(), if digits { 1 } else { 4 });
            assert_eq!(kb.key_at((320., 240.)), None);
            for c in typed.chars() {
                let (row, keys) = kb.rows().iter().enumerate().find(|(_, keys)| keys.contains(c)).unwrap();
                let x = row_left(keys) + (keys.find(c).unwrap() as f32 + 0.5) * KEY_W;
                let key = kb.key_at((x, KEY_Y + (row as f32 + 0.5) * KEY_H)).unwrap();
                assert_eq!(dialog_key(&mut d, key), Some(9));
            }
            assert_eq!(d.field.as_ref().unwrap().text, expected);
            d.enter();
            d.tick(64);
            assert_eq!(d.take_answer(), Some(true));
            assert!(Keyboard::dialog(&d).is_none());
        }
    }

    #[test]
    fn profile_keys_do_not_cover_the_field_or_driver_portraits() {
        let key_at = |point| Keyboard::Text.key_at(point);
        for (row, keys) in ROWS.iter().enumerate() {
            assert_eq!(keys.len(), 10);
            for (col, key) in keys.chars().enumerate() {
                assert_eq!(
                    key_at((KEY_X + (col as f32 + 0.5) * KEY_W, KEY_Y + (row as f32 + 0.5) * KEY_H)),
                    Some(key)
                );
            }
        }
        assert_eq!(key_at((320.0, 168.0)), None);
        assert_eq!(key_at((320.0, 270.0)), None);
        assert_eq!(key_at((25.0, 40.0)), None);
    }
}
