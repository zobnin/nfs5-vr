//! Touch controller settings. Race buttons can be exchanged without losing
//! a binding. The navigation controls stay fixed so the editor is always usable.
use crate::*;
use nfs_game::layout::design_place;
use std::collections::BTreeMap;

const DEFAULT: [u8; 6] = [0, 1, 2, 3, 4, 5];
const ACTIONS: [Action; 6] = [
    Action::ShiftDown,
    Action::Reset,
    Action::ShiftUp,
    Action::Handbrake,
    Action::Lights,
    Action::Horn,
];
const ROWS: [usize; 6] = [2, 4, 7, 8, 9, 10];
const TOP: f32 = 119.0;
const STEP: f32 = 22.0;
const RESET: usize = 6;
type ProfileOptions = ([u8; 6], bool);
type Profiles = BTreeMap<String, ProfileOptions>;

fn valid(order: [u8; 6]) -> bool {
    let mut slots = order;
    slots.sort_unstable();
    slots == DEFAULT
}

fn file() -> std::path::PathBuf {
    nfs_assets::platform::data_dir().join("quest-settings.json")
}

pub(crate) struct Controls {
    #[cfg(target_os = "android")]
    pub(crate) pedals: Pedals,
    #[cfg(target_os = "android")]
    pub(super) scroll: ScrollStick,
    #[cfg(target_os = "android")]
    pub(super) replay_press: Option<super::quest::ReplayHit>,
    path: std::path::PathBuf,
    profiles: Profiles,
    pub(crate) display: nfs_renderer::QuestDisplay,
    pub(super) saved_display: nfs_renderer::QuestDisplay,
    active: Option<usize>,
    cursor: Option<usize>,
    failed: bool,
}

impl Default for Controls {
    fn default() -> Self {
        let path = file();
        let mut profiles: Profiles = if nfs_renderer::quest_active() {
            std::fs::read(&path)
                .ok()
                .and_then(|data| serde_json::from_slice(&data).ok())
                .unwrap_or_default()
        } else {
            Profiles::new()
        };
        profiles.retain(|_, v| valid(v.0));
        let display = super::quest_display::load();
        Self {
            #[cfg(target_os = "android")]
            pedals: Pedals::default(),
            #[cfg(target_os = "android")]
            scroll: ScrollStick::default(),
            #[cfg(target_os = "android")]
            replay_press: None,
            path,
            profiles,
            display,
            saved_display: display,
            active: None,
            cursor: None,
            failed: false,
        }
    }
}

/// Keep scroll independent of the left stick's focus and the trigger's ray.
/// A held stick must return to centre after a dialog or a change of mode.
#[cfg(any(target_os = "android", test))]
#[derive(Default)]
pub(super) struct ScrollStick {
    armed: bool,
    held: Option<nfs_input::MenuNav>,
    repeat: nfs_input::MenuHold,
}

#[cfg(any(target_os = "android", test))]
impl ScrollStick {
    pub(super) fn sample(&mut self, y: f32, enabled: bool, now: std::time::Instant) -> Option<nfs_input::MenuNav> {
        use nfs_input::MenuNav::{ScrollDown, ScrollUp};
        if !enabled || y.abs() < 0.35 {
            self.armed = enabled;
            if let Some(key) = self.held.take() {
                self.repeat.release(key);
            }
            return None;
        }
        if !self.armed {
            return None;
        }
        let key = if y > 0.0 { ScrollUp } else { ScrollDown };
        if self.held == Some(key) {
            // Don't jump several rows after a slow frame.
            return self.repeat.due(now).first().copied();
        }
        if y.abs() < 0.65 {
            return None;
        }
        self.held = Some(key);
        self.repeat.press(key, now);
        Some(key)
    }
}

/// Filter only the driving axes. Menu navigation reads the unfiltered
/// triggers and physics still gets the original analogue pedal bytes.
#[cfg(any(target_os = "android", test))]
#[derive(Default)]
pub(crate) struct Pedals([f32; 2]);

#[cfg(any(target_os = "android", test))]
impl Pedals {
    pub(crate) fn sample(&mut self, axes: [f32; 3], dt: f32, driving: bool) -> [f32; 3] {
        if !driving {
            self.0 = [0.; 2];
            return [0.; 3];
        }
        // Exponential response in seconds, independent of refresh rate.
        // Release faster than application to avoid carrying gas into braking.
        for (i, value) in self.0.iter_mut().enumerate() {
            let target = axes[i + 1].clamp(0., 1.);
            let tau = if target < *value { 0.014 } else if i == 0 { 0.038 } else { 0.023 };
            *value += (target - *value) * (1. - (-dt.clamp(0., 0.05) / tau).exp());
            if (*value - target).abs() < 1. / 252. {
                *value = target;
            }
        }
        [axes[0], self.0[0], self.0[1]]
    }
}

impl Controls {
    fn persist(&mut self, profile: String, value: ProfileOptions) {
        self.profiles.insert(profile, value);
        self.flush();
    }

    pub(crate) fn forget_profile(&mut self, name: &str) {
        if self.profiles.remove(name).is_some() {
            self.flush();
        }
    }

    fn flush(&mut self) {
        let write = || -> std::io::Result<()> {
            let path = &self.path;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let tmp = path.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec(&self.profiles)?)?;
            std::fs::rename(tmp, path)
        };
        self.failed = match write() {
            Ok(()) => false,
            Err(e) => {
                tracing::warn!(error=%e,"Quest settings could not be saved");
                true
            }
        };
    }
}

#[cfg(any(test, target_os = "android"))]
fn control_hit((x, y): (f32, f32)) -> Option<usize> {
    if (466.0..586.0).contains(&x) && (394.0..421.0).contains(&y) {
        return Some(RESET);
    }
    if !(54.0..586.0).contains(&x) || !(TOP..TOP + STEP * 12.0).contains(&y) {
        return None;
    }
    let row = ((y - TOP) / STEP) as usize;
    ROWS.iter().position(|&r| r == row)
}

impl App {
    fn quest_profile(&self) -> &str {
        self.career.as_ref().map_or("", |c| c.profile.name.as_str())
    }
    fn quest_options(&self) -> ProfileOptions {
        self.touch
            .quest
            .profiles
            .get(self.quest_profile())
            .copied()
            .unwrap_or((DEFAULT, false))
    }
    pub(crate) fn quest_flare(&self) -> bool {
        self.quest_options().1
    }
    pub(crate) fn quest_set_flare(&mut self, on: bool) {
        let name = self.quest_profile().to_owned();
        let order = self.quest_options().0;
        self.touch.quest.persist(name, (order, on));
    }

    #[cfg(target_os = "android")]
    pub(crate) fn quest_drive(&mut self, driving: bool, held: [bool; 6], pressed: [bool; 6]) {
        for (i, slot) in self.quest_options().0.into_iter().enumerate() {
            let action = ACTIONS[slot as usize];
            if matches!(action, Action::Handbrake | Action::Horn) {
                if driving && held[i] {
                    self.input.press(action)
                } else {
                    self.input.release(action)
                }
            } else if driving && pressed[i] {
                self.input.pulse(action);
            }
        }
    }

    pub(crate) fn quest_prepare_controls(&mut self) {
        self.touch.quest.cursor = None;
        self.touch.quest.active = None;
        // Replace the panel itself, so its legacy tabs and key capture widgets
        // cannot be focused or clicked behind our controls.
        if let (Some(l), Some(r)) = (self.fe.layout_preview.as_mut(), self.renderer.as_mut()) {
            l.swap_panel(r, &self.paths, "ID_controllers_panel", "screenveryempty");
        }
    }

    fn quest_controls_open(&self) -> bool {
        if !nfs_renderer::quest_active()
            || !self
                .fe
                .layout_name
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("options"))
        {
            return false;
        }
        let Some(l) = &self.fe.layout_preview else { return false };
        let Some(tab) = l.flat_index_of("ID_TABBUTTON2", 0) else {
            return false;
        };
        l.tab_strips()
            .iter()
            .any(|s| s.current.and_then(|i| s.tabs.get(i)).copied() == Some(tab))
    }

    fn quest_pick_slot(&mut self, slot: usize) {
        let (mut order, flare) = self.quest_options();
        let controls = &mut self.touch.quest;
        controls.cursor = Some(slot);
        if slot == RESET {
            controls.active = None;
            order = DEFAULT;
        } else if let Some(first) = controls.active.take() {
            order.swap(first, slot);
        } else {
            controls.active = Some(slot);
            self.fe_sound(9);
            return;
        }
        let name = self.quest_profile().to_owned();
        self.touch.quest.persist(name, (order, flare));
        self.fe_sound(9);
    }

    #[cfg(target_os = "android")]
    pub(crate) fn quest_control_pointer(&mut self, point: (f32, f32), click: Option<bool>) -> bool {
        if self.fe.dialog.is_some() || self.fe.mouse_down || !self.quest_controls_open() {
            return false;
        }
        self.touch.quest.cursor = control_hit(point);
        if let Some(i) = self.touch.quest.cursor {
            if click == Some(true) && !self.fe_input_swallowed() {
                self.quest_pick_slot(i);
            }
            true
        } else {
            if click == Some(true) {
                self.touch.quest.active = None;
            }
            false
        }
    }

    pub(crate) fn quest_control_key(&mut self, key: MenuKey) -> bool {
        if self.fe.dialog.is_some() || !self.quest_controls_open() {
            return false;
        }
        let c = &mut self.touch.quest;
        match key {
            MenuKey::Up | MenuKey::Down => {
                let down = key == MenuKey::Down;
                c.cursor = Some(c.cursor.map_or(if down { 0 } else { RESET }, |i| {
                    (i + if down { 1 } else { RESET }) % (RESET + 1)
                }));
            }
            MenuKey::Enter => {
                let slot = c.cursor.unwrap_or(0);
                self.quest_pick_slot(slot);
            }
            MenuKey::ScrollUp | MenuKey::ScrollDown => return true,
            MenuKey::Back if c.active.is_some() => c.active = None,
            _ => {
                c.active = None;
                return false;
            }
        }
        true
    }

    pub(crate) fn quest_control_sprites(&self, out: &mut Vec<Sprite>, aspect: f32) {
        if !self.quest_controls_open() {
            return;
        }
        let Some(font) = self.fe.menu.as_ref().and_then(|m| m.font.as_ref()) else {
            return;
        };
        let texture = self.fe.layout_preview.as_ref().unwrap().white_texture();
        let ru = nfs_game::photo::is_russian(&self.fe.strings);
        let tr = |en: &'static str, ru_s: &'static str| if ru { ru_s } else { en };
        let rect = |out: &mut Vec<Sprite>, x, y, w, h, color| {
            let (pos, size) = design_place(aspect, x, y, w, h);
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
        };
        let label = |out: &mut Vec<Sprite>, text: &str, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]| {
            let (ox, oy, tw, th) = font.measure_box(text);
            let unit = (1.35 * h / font.line_px()).min(w / tw.max(1.0));
            let (pos, _) = design_place(aspect, x - ox * unit, y - (oy + 0.5 * th) * unit, 0.0, 0.0);
            out.extend(font.sprites(text, pos, unit * font.line_px() / 480.0, color));
        };
        let c = &self.touch.quest;
        let (order, _) = self.quest_options();
        let white = [0.97, 0.97, 0.98, 1.0];
        let gray = [0.76, 0.79, 0.82, 1.0];
        let gold = [1.0, 0.75, 0.09, 1.0];
        let red = [0.71, 0.015, 0.022, 1.0];
        let ink = [0.055, 0.06, 0.07, 1.0];
        rect(out, 50.0, 87.0, 540.0, 340.0, [0.026, 0.032, 0.038, 0.97]);
        rect(out, 54.0, 91.0, 532.0, 26.0, red);
        for (x, text) in [
            (64.0, "QUEST TOUCH"),
            (262.0, tr("RACE", "ГОНКА")),
            (427.0, tr("MENU", "МЕНЮ")),
        ] {
            label(out, text, x, 104.0, 153.0, 21.0, white);
        }
        let rows = [
            (
                tr("Left stick", "Левый стик"),
                tr("Steer", "Руль"),
                tr("Navigate", "Навигация"),
            ),
            (
                tr("Left trigger (LT)", "Левый курок (LT)"),
                tr("Brake", "Тормоз"),
                tr("Options", "Настройки"),
            ),
            (tr("Left grip", "Левый хват"), "", tr("Previous tab", "Назад по вкладкам")),
            ("X", tr("Recenter", "Центрировать"), tr("Recenter", "Центрировать")),
            ("Y", "", tr("Start race", "Начать гонку")),
            (
                tr("Menu button", "Кнопка меню"),
                tr("Pause / resume", "Пауза / продолжить"),
                tr("Exit prompt", "Выход"),
            ),
            (
                tr("Right trigger (RT)", "Правый курок (RT)"),
                tr("Accelerate", "Газ"),
                tr("Point and click", "Указать и нажать"),
            ),
            (tr("Right grip", "Правый хват"), "", tr("Next tab", "След. вкладка")),
            ("A", "", tr("Confirm", "Выбрать")),
            ("B", "", tr("Back", "Назад")),
            (tr("Right stick click", "Нажатие правого стика"), "", "-"),
            (tr("Right stick", "Правый стик"), "", tr("Scroll lists", "Прокрутка списков")),
        ];
        for (i, (button, race, menu)) in rows.into_iter().enumerate() {
            let top = TOP + i as f32 * STEP;
            let slot = ROWS.iter().position(|&r| r == i);
            let action = slot.map(|k| ACTIONS[order[k] as usize]);
            let text = match action {
                Some(Action::Handbrake) => tr("Handbrake", "Ручник"),
                Some(Action::Reset) => tr("Reset car", "Вернуть на трассу"),
                Some(Action::Lights) => tr("Headlights", "Фары"),
                Some(Action::ShiftUp) => tr("Shift up", "Передача вверх"),
                Some(Action::ShiftDown) => tr("Shift down", "Передача вниз"),
                Some(Action::Horn) => tr("Horn", "Сигнал"),
                _ => race,
            };
            let chosen = slot.is_some() && slot == c.active;
            let hot = slot.is_some() && slot == c.cursor;
            let bg = if chosen {
                gold
            } else if hot {
                red
            } else if i % 2 == 0 {
                [0.115, 0.129, 0.14, 1.0]
            } else {
                [0.077, 0.087, 0.095, 1.0]
            };
            rect(out, 54.0, top, 532.0, STEP - 1.0, bg);
            let fg = if chosen { ink } else { white };
            label(out, button, 64.0, top + 11.0, 188.0, 20.0, fg);
            label(
                out,
                text,
                262.0,
                top + 11.0,
                157.0,
                20.0,
                if slot.is_some() && !chosen && !hot { gold } else { fg },
            );
            label(out, menu, 427.0, top + 11.0, 154.0, 19.0, if chosen { ink } else { gray });
        }
        let hint = if c.failed {
            tr("Could not save settings", "Не удалось сохранить настройки")
        } else if c.active.is_some() {
            tr(
                "Choose another action to swap. B cancels.",
                "Выбери второе действие. B отменяет выбор.",
            )
        } else {
            tr(
                "Select two gold actions to swap them.",
                "Выбери два жёлтых действия для обмена.",
            )
        };
        label(out, hint, 64.0, 406.0, 394.0, 18.0, gray);
        let hot = c.cursor == Some(RESET);
        rect(out, 466.0, 394.0, 120.0, 27.0, if hot { gold } else { red });
        label(
            out,
            tr("Defaults", "Сбросить"),
            485.0,
            407.0,
            97.0,
            20.0,
            if hot { ink } else { white },
        );
    }
}

#[test]
fn deleting_a_profile_removes_only_its_quest_settings_from_disk() {
    let path = std::env::temp_dir().join(format!("quest-settings-{}.json", std::process::id()));
    let mut controls = Controls { path: path.clone(), profiles: Profiles::new(), ..Default::default() };
    controls.persist("Old".into(), ([1, 0, 2, 3, 4, 5], true));
    controls.persist("Keep".into(), (DEFAULT, true));
    controls.forget_profile("Old");
    assert!(!controls.failed);
    let saved: Profiles = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved, Profiles::from([("Keep".into(), (DEFAULT, true))]));
    assert_eq!(saved, controls.profiles);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn analogue_pedals_are_smooth_at_every_display_rate() {
    for hz in [72, 80, 90, 120] {
        let dt = 1. / hz as f32;
        let mut p = Pedals::default();
        let axes = [-0.37, 0.42, 0.65];
        let mut last = [axes[0], 0., 0.];
        for frame in 1..=hz / 2 {
            let a = p.sample(axes, dt, true);
            assert_eq!(a[0], axes[0]);
            for (i, tau) in [(1, 0.038), (2, 0.023)] {
                let expected = axes[i] * (1. - (-(frame as f32) * dt / tau).exp());
                assert!((a[i] - expected).abs() <= 1. / 252.);
                assert!(last[i] <= a[i] && a[i] <= axes[i]);
            }
            last = a;
        }
        assert_eq!(last, axes);
        for _ in 0..hz / 2 {
            last = p.sample([0., 1., 1.], dt, true);
        }
        assert_eq!(last, [0., 1., 1.]);
        for _ in 0..hz / 10 {
            last = p.sample([0.; 3], dt, true);
        }
        assert_eq!(last, [0.; 3]);
        p.sample(axes, dt, true);
        assert_eq!(p.sample(axes, dt, false), [0.; 3]);
        assert_eq!(p.sample([0.; 3], dt, true), [0.; 3]);
    }
}

#[test]
fn scroll_requires_centring_repeats_and_stops_at_dialogs() {
    use nfs_input::MenuNav::{ScrollDown, ScrollUp};
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let mut stick = ScrollStick::default();
    let mut sample = |y, enabled, ms| stick.sample(y, enabled, start + Duration::from_millis(ms));
    assert_eq!(sample(-1., true, 0), None);
    assert_eq!(sample(0., true, 10), None);
    assert_eq!(sample(-0.5, true, 20), None);
    assert_eq!(sample(-0.9, true, 30), Some(ScrollDown));
    assert_eq!(sample(-0.8, true, 179), None);
    assert_eq!(sample(-0.5, true, 180), Some(ScrollDown));
    assert_eq!(sample(-0.9, true, 220), Some(ScrollDown));
    assert_eq!(sample(0.9, true, 230), Some(ScrollUp));
    assert_eq!(sample(0.9, false, 390), None);
    assert_eq!(sample(0.9, true, 540), None);
    assert_eq!(sample(0.1, true, 550), None);
    assert_eq!(sample(0.9, true, 560), Some(ScrollUp));
    assert_eq!(sample(0.1, true, 570), None);
    assert_eq!(sample(0.5, true, 750), None);
}

#[test]
fn quest_controls_are_unique_and_clickable() {
    for (n, row) in ROWS.into_iter().enumerate() {
        assert_eq!(control_hit((290.0, TOP + STEP * (row as f32 + 0.5))), Some(n));
        for other in 0..6 {
            let mut slots = DEFAULT;
            slots.swap(n, other);
            assert!(valid(slots));
            assert_eq!(ACTIONS[slots[other] as usize], ACTIONS[n]);
        }
    }
    assert!(!valid([0; 6]));
    assert!(!valid([1, 2, 3, 4, 5, 6]));
    assert_eq!(control_hit((400.0, 130.0)), None);
    assert_eq!(control_hit((480.0, 400.0)), Some(RESET));
}
