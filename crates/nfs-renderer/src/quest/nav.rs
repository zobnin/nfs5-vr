//! Mechanical thresholds and arbitration between stick focus and the ray.
#[derive(Default)]
pub struct Latch {
    direction: [i8; 2],
    grips: [bool; 2],
    down: bool,
    armed: bool,
    options_armed: bool,
    stick_focus: bool,
    wait_for_centre: bool,
}

#[derive(Default, Debug)]
pub struct Navigation {
    pub direction: [i8; 2],
    pub grip: [bool; 2],
    pub pointer: Option<[f32; 2]>,
    pub click: Option<bool>,
}

impl Latch {
    // Steering across the finish line must not restart the replay, change
    // its speed, or take focus from the pointer on the first panel frame.
    pub fn after_transition() -> Self {
        Self { wait_for_centre: true, ..Self::default() }
    }

    pub fn options(&mut self, brake: f32, menu: bool) -> bool {
        if !menu || brake < 0.30 {
            self.options_armed = menu;
        } else if brake >= 0.60 && self.options_armed {
            self.options_armed = false;
            return true;
        }
        false
    }

    pub fn grip_held(&self) -> [bool; 2] {
        self.grips
    }

    pub fn sample(
        &mut self,
        [x, y]: [f32; 2],
        trigger: f32,
        grip: [f32; 2],
        menu: bool,
        pointer: Option<[f32; 2]>,
    ) -> Navigation {
        let mut nav = Navigation::default();
        if x.abs().max(y.abs()) < 0.35 {
            self.wait_for_centre = false;
            self.direction = [0; 2];
        } else if !self.wait_for_centre && x.abs().max(y.abs()) >= 0.65 && self.direction == [0; 2] {
            self.direction = if x.abs() > y.abs() {
                [x.signum() as i8, 0]
            } else {
                [0, y.signum() as i8]
            };
            nav.direction = self.direction;
            self.stick_focus = true;
        }
        for (i, value) in grip.into_iter().enumerate() {
            if value < 0.35 {
                self.grips[i] = false;
            }
            if value >= 0.7 && !self.grips[i] {
                self.grips[i] = true;
                nav.grip[i] = true;
            }
        }
        if !menu {
            self.down = false;
            self.armed = false;
            self.stick_focus = false;
            return nav;
        }
        // A held pedal on the way out of a race must never activate a menu item.
        if trigger < 0.30 {
            self.armed = true;
            if self.down {
                nav.click = Some(false);
            }
            self.down = false;
        } else if trigger >= 0.60 && self.armed && !self.down {
            self.stick_focus = false;
            self.down = true;
            if pointer.is_some() {
                nav.click = Some(true);
            }
        }
        if !self.stick_focus || self.down {
            nav.pointer = pointer;
        }
        nav
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn held_steering_and_throttle_cannot_operate_the_replay_on_entry() {
        let mut l = Latch::after_transition();
        let ray = Some([0.3, 0.95]);
        let mut sample = |x, gas| l.sample([x, 0.], gas, [0.; 2], true, ray);
        let held = sample(0.95, 1.);
        assert_eq!(held.pointer, ray);
        assert_eq!(held.direction, [0; 2]);
        assert_eq!(held.click, None);
        assert_eq!(sample(0., 0.).click, None);
        assert_eq!(sample(0., 1.).click, Some(true));
        assert_eq!(sample(0., 0.).click, Some(false));
        assert_eq!(sample(-1., 0.).direction, [-1, 0]);
    }

    #[test]
    fn brake_must_be_released_before_options_and_only_fires_once() {
        let mut l = Latch::default();
        assert!(!l.options(1.0, false));
        assert!(!l.options(1.0, true));
        assert!(!l.options(0.0, true));
        assert!(l.options(0.7, true));
        assert!(!l.options(0.7, true));
        assert_eq!(l.grip_held(), [false; 2]);
    }
    #[test]
    fn trigger_must_be_released_before_menu_accepts_a_click() {
        let mut l = Latch::default();
        for (v, edge) in [
            (1.0, None),
            (0.0, None),
            (0.6, Some(true)),
            (0.5, None),
            (0.9, None),
            (0.1, Some(false)),
        ] {
            assert_eq!(l.sample([0.0; 2], v, [0.0; 2], true, Some([0.5; 2])).click, edge);
        }
    }
    #[test]
    fn stick_focus_and_grips_are_edge_triggered() {
        let mut l = Latch::default();
        let mut sample = |x, y, g, t| l.sample([x, y], t, [g, 0.0], true, Some([0.5; 2]));
        let a = sample(0.8, 0.9, 1.0, 0.0);
        assert_eq!(a.direction, [0, 1]);
        assert_eq!(a.grip, [true, false]);
        assert_eq!(a.pointer, None);
        let b = sample(0.8, 0.9, 1.0, 0.0);
        assert_eq!(b.direction, [0, 0]);
        assert_eq!(b.grip, [false, false]);
        sample(0.0, 0.0, 0.0, 0.0);
        assert_eq!(sample(-0.9, 0.1, 0.0, 0.0).direction, [-1, 0]);
        assert!(sample(0.0, 0.0, 0.0, 1.0).pointer.is_some());
    }
}
