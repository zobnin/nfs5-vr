//! One OpenXR input sample per predicted frame. The front end and pause menu
//! consume button edges. Only the live race consumes continuous pedal values.
use crate::quest_pose::Panel;
use anyhow::Result;
use glam::{Quat, Vec3};
use openxr as xr;

#[derive(Default, Clone, Copy)]
pub struct Input {
    pub axes: [f32; 3],
    pub sticks: [[f32; 2]; 2],
    pub options: bool,
    /// Left grip, Y, right grip, A, B, right stick click.
    pub held: [bool; 6],
    pub pressed: [bool; 6],
    pub select: bool,
    pub back: bool,
    pub menu: bool,
    pub y: bool,
    pub recenter: bool,
    pub left_grip: bool,
    pub right_grip: bool,
    pub direction: [i8; 2],
    pub pointer: Option<[f32; 2]>,
    pub click: Option<bool>,
    pub exit: bool,
    pub focused: bool,
}

pub struct Touch {
    set: xr::ActionSet,
    haptics: xr::Action<xr::Haptic>,
    hands: [xr::Path; 2],
    road_after: Option<std::time::Instant>,
    reported: bool,
    steering: xr::Action<xr::Vector2f>,
    look: xr::Action<xr::Vector2f>,
    throttle: xr::Action<f32>,
    brake: xr::Action<f32>,
    a: xr::Action<bool>,
    b: xr::Action<bool>,
    x: xr::Action<bool>,
    y: xr::Action<bool>,
    menu: xr::Action<bool>,
    horn: xr::Action<bool>,
    left: xr::Action<f32>,
    right: xr::Action<f32>,
    aim: xr::Action<xr::Posef>,
    aim_space: xr::Space,
    latch: crate::quest_nav::Latch,
}

impl Touch {
    pub fn new(session: &xr::Session<xr::Vulkan>) -> Result<Self> {
        let xr = session.instance();
        let set = xr.create_action_set("driving", "Driving and menus", 0)?;
        let steering = set.create_action("steering", "Steer or navigate", &[])?;
        let look = set.create_action("photo_look", "Menu scroll and photo camera", &[])?;
        let throttle = set.create_action("throttle", "Accelerate or click", &[])?;
        let brake = set.create_action("brake", "Brake or Options", &[])?;
        let a = set.create_action("accept", "Confirm or handbrake", &[])?;
        let b = set.create_action("back", "Back or headlights", &[])?;
        let x = set.create_action("recenter", "Recenter", &[])?;
        let y = set.create_action("reset", "Reset car or start race", &[])?;
        let menu = set.create_action("menu", "Pause", &[])?;
        let horn = set.create_action("horn", "Horn", &[])?;
        let left = set.create_action("previous", "Previous tab or downshift", &[])?;
        let right = set.create_action("next", "Next tab or upshift", &[])?;
        let aim = set.create_action("aim", "Point at screen", &[])?;
        let path = |s| xr.string_to_path(s);
        let hands = [path("/user/hand/left")?, path("/user/hand/right")?];
        let haptics = set.create_action("car_feedback", "Car feedback", &hands)?;
        xr.suggest_interaction_profile_bindings(
            path("/interaction_profiles/oculus/touch_controller")?,
            &[
                xr::Binding::new(&steering, path("/user/hand/left/input/thumbstick")?),
                xr::Binding::new(&look, path("/user/hand/right/input/thumbstick")?),
                xr::Binding::new(&throttle, path("/user/hand/right/input/trigger/value")?),
                xr::Binding::new(&brake, path("/user/hand/left/input/trigger/value")?),
                xr::Binding::new(&a, path("/user/hand/right/input/a/click")?),
                xr::Binding::new(&b, path("/user/hand/right/input/b/click")?),
                xr::Binding::new(&x, path("/user/hand/left/input/x/click")?),
                xr::Binding::new(&y, path("/user/hand/left/input/y/click")?),
                xr::Binding::new(&menu, path("/user/hand/left/input/menu/click")?),
                xr::Binding::new(&horn, path("/user/hand/right/input/thumbstick/click")?),
                xr::Binding::new(&left, path("/user/hand/left/input/squeeze/value")?),
                xr::Binding::new(&right, path("/user/hand/right/input/squeeze/value")?),
                xr::Binding::new(&aim, path("/user/hand/right/input/aim/pose")?),
                xr::Binding::new(&haptics, path("/user/hand/left/output/haptic")?),
                xr::Binding::new(&haptics, path("/user/hand/right/output/haptic")?),
            ],
        )?;
        session.attach_action_sets(&[&set])?;
        let aim_space = aim.create_space(session, xr::Path::NULL, xr::Posef::IDENTITY)?;
        Ok(Self {
            set,
            haptics,
            hands,
            road_after: None,
            reported: false,
            steering,
            look,
            throttle,
            brake,
            a,
            b,
            x,
            y,
            menu,
            horn,
            left,
            right,
            aim,
            aim_space,
            latch: Default::default(),
        })
    }

    pub fn pulse(&mut self, session: &xr::Session<xr::Vulkan>, hands: [f32; 2], ms: u32, impact: bool) {
        let now = std::time::Instant::now();
        if !impact && self.road_after.is_some_and(|until| now < until) {
            return;
        }
        // Do not cut off a collision with a weaker road pulse. Space out
        // road transitions even when the car straddles a surface seam.
        self.road_after = Some(now + std::time::Duration::from_millis(ms.max(140).into()));
        let mut ok = true;
        for (hand, amplitude) in self.hands.into_iter().zip(hands) {
            let vibration = xr::HapticVibration::new()
                .amplitude(amplitude.clamp(0., 1.))
                .frequency(0.)
                .duration(xr::Duration::from_nanos(i64::from(ms) * 1_000_000));
            if let Err(error) = self.haptics.apply_feedback(session, hand, &vibration) {
                if !self.reported {
                    tracing::warn!(?error, ?hand, "Touch haptic pulse failed");
                }
                ok = false;
            }
        }
        if !self.reported && ok {
            tracing::info!(?hands, ms, impact, "Touch haptic pulse submitted");
        }
        self.reported = true;
    }

    pub fn stop_feedback(&mut self, session: &xr::Session<xr::Vulkan>) {
        if self.road_after.take().is_some() {
            for hand in self.hands {
                let _ = self.haptics.stop_feedback(session, hand);
            }
        }
    }

    pub fn deactivate(&mut self, session: &xr::Session<xr::Vulkan>) {
        self.stop_feedback(session);
        self.latch = crate::quest_nav::Latch::after_transition();
    }

    pub fn sample(
        &mut self,
        session: &xr::Session<xr::Vulkan>,
        space: &xr::Space,
        time: xr::Time,
        mode: super::ViewMode,
        panel: Panel,
    ) -> Result<Input> {
        use super::ViewMode;
        let panel = matches!(mode, ViewMode::Menu | ViewMode::Replay).then_some(panel);
        session.sync_actions(&[(&self.set).into()])?;
        let thumbstick = |action: &xr::Action<xr::Vector2f>| -> Result<[f32; 2]> {
            let s = action.state(session, xr::Path::NULL)?;
            Ok(if s.is_active { [s.current_state.x, s.current_state.y] } else { [0.; 2] })
        };
        let stick = thumbstick(&self.steering)?;
        let look = if matches!(mode, ViewMode::Photo | ViewMode::Menu) {
            thumbstick(&self.look)?
        } else {
            [0.; 2]
        };
        let pedal = |action: &xr::Action<f32>| -> Result<f32> {
            let s = action.state(session, xr::Path::NULL)?;
            Ok(if s.is_active { s.current_state.clamp(0.0, 1.0) } else { 0.0 })
        };
        let button = |action: &xr::Action<bool>, edge: bool| -> Result<bool> {
            let s = action.state(session, xr::Path::NULL)?;
            Ok(s.is_active && s.current_state && (!edge || s.changed_since_last_sync))
        };
        let pointer = if let Some(panel) = panel
            && self.aim.is_active(session, xr::Path::NULL)?
        {
            let loc = self.aim_space.locate(space, time)?;
            if loc
                .location_flags
                .contains(xr::SpaceLocationFlags::POSITION_VALID | xr::SpaceLocationFlags::ORIENTATION_VALID)
            {
                let q = loc.pose.orientation;
                let p = loc.pose.position;
                panel.hit(Vec3::new(p.x, p.y, p.z), Quat::from_xyzw(q.x, q.y, q.z, q.w) * Vec3::NEG_Z)
            } else {
                None
            }
        } else {
            None
        };
        let gas = pedal(&self.throttle)?;
        let nav = self.latch.sample(
            stick,
            gas,
            [pedal(&self.left)?, pedal(&self.right)?],
            panel.is_some(),
            pointer,
        );
        let brake = pedal(&self.brake)?;
        let grips = self.latch.grip_held();
        let select = button(&self.a, true)?;
        let back = button(&self.b, true)?;
        let y = button(&self.y, true)?;
        let x = stick[0];
        Ok(Input {
            axes: [x.signum() * ((x.abs() - 0.09) / 0.91).clamp(0.0, 1.0), gas, brake],
            sticks: [stick, look],
            options: self.latch.options(brake, panel.is_some()),
            held: [
                grips[0],
                button(&self.y, false)?,
                grips[1],
                button(&self.a, false)?,
                button(&self.b, false)?,
                button(&self.horn, false)?,
            ],
            pressed: [nav.grip[0], y, nav.grip[1], select, back, button(&self.horn, true)?],
            select,
            back,
            recenter: button(&self.x, true)?,
            y,
            menu: button(&self.menu, true)?,
            left_grip: nav.grip[0],
            right_grip: nav.grip[1],
            direction: nav.direction,
            pointer: nav.pointer,
            click: nav.click,
            focused: true,
            exit: false,
        })
    }
}
