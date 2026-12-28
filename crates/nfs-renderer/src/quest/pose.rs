//! OpenXR local metres (-Z forward) to the car's body axes (+Z forward).
use crate::Camera;
use glam::{Mat4, Quat, Vec3, Vec4};

#[derive(Clone, Copy)]
pub struct Eye {
    pub position: Vec3,
    pub orientation: Quat,
    /// Tangents at the left, right, bottom and top edges, in that order.
    pub tangents: [f32; 4],
}

#[derive(Clone, Copy)]
pub struct Seat {
    position: Vec3,
    inverse_orientation: Quat,
}

#[derive(Clone, Copy)]
pub struct View {
    pub camera: Camera,
    /// Orientation of the untracked driver's view, shared by both eyes.
    pub specular_view: Mat4,
    pub projection: Mat4,
    pub hud: [f32; 4],
    /// One visibility sample for the pair. Only this eye can use the copyable target.
    pub lens_source: bool,
}

/// The flat panel samples its single image. The stereo pair shares one sample.
/// Use the same rule for allocating the readable image and copying the pixels.
pub(crate) fn lens_probe(eye: Option<&View>, probe: Option<crate::LensProbe>) -> Option<crate::LensProbe> {
    probe.filter(|_| eye.is_none_or(|v| v.lens_source))
}

impl View {
    /// Keep the 45 mm cockpit near plane without losing depth precision at track distances.
    /// Construct the reversed projection directly. Subtracting a rounded NDC depth from
    /// one would keep the precision loss we are trying to avoid.
    pub(crate) fn view_projection(&self, reversed: bool) -> Mat4 {
        let mut projection = self.projection;
        if reversed {
            let Camera { near, far, .. } = self.camera;
            projection.z_axis.z = near / (far - near);
            projection.w_axis.z = far * projection.z_axis.z;
        }
        projection * self.camera.view()
    }

    /// Project the sky disc's actual centre through the sampling eye.
    pub fn sun_point(self, centre: Vec3) -> Option<[f32; 2]> {
        let clip = self.view_projection(false) * centre.extend(1.0);
        if clip.w <= 0.0 || clip.x.abs() >= clip.w || clip.y.abs() >= clip.w {
            return None;
        }
        Some([320.0 * (1.0 + clip.x / clip.w), 240.0 * (1.0 - clip.y / clip.w)])
    }
}

pub struct Pair {
    pub centre: Camera,
    pub views: [View; 2],
}

impl Seat {
    pub fn recenter(eyes: [Eye; 2]) -> Self {
        let mid = eyes[0].orientation.slerp(eyes[1].orientation, 0.5);
        let forward = mid * Vec3::NEG_Z;
        // Keep gravity vertical, even when the driver is looking down at the wheel.
        Self {
            position: (eyes[0].position + eyes[1].position) * 0.5,
            inverse_orientation: Quat::from_rotation_y(-(-forward.x).atan2(-forward.z)),
        }
    }

    /// The unattended AI run can start with the headset lying on a table.
    /// Cancel the current centre pose while retaining eye offsets, cant and FOV.
    #[cfg(any(test, target_os = "android"))]
    pub fn fixed_driver(eyes: [Eye; 2]) -> Self {
        Self {
            position: (eyes[0].position + eyes[1].position) * 0.5,
            inverse_orientation: eyes[0].orientation.slerp(eyes[1].orientation, 0.5).inverse(),
        }
    }

    pub fn project(self, eyes: [Eye; 2], origin: Vec3, body: Quat, far: f32, aspect: f32, mirror: bool) -> Pair {
        // The game already reflects the seat and shell. Reflect the tracked
        // motion in that same local frame, including each eye's IPD and cant.
        let x = if mirror { -1.0 } else { 1.0 };
        let flip = |v: Vec3| Vec3::new(x * v.x, v.y, -v.z);
        let near = 0.045;
        let camera = |pos: Vec3, orientation: Quat| {
            let rotation = self.inverse_orientation * orientation;
            let position = origin + body * flip(self.inverse_orientation * (pos - self.position));
            Camera {
                position,
                target: position + body * flip(rotation * Vec3::NEG_Z) * 10.0,
                up: body * flip(rotation * Vec3::Y),
                fov_y_radians: 0.0,
                near,
                far,
            }
        };
        let middle = (eyes[0].position + eyes[1].position) * 0.5;
        let mid_rot = eyes[0].orientation.slerp(eyes[1].orientation, 0.5);
        let mut centre = camera(middle, mid_rot);
        // The original sphere map is painted in camera space. Its axes must
        // turn with the car, even when the driver is looking out the side.
        let specular_view = Camera {
            position: Vec3::ZERO,
            target: body * Vec3::Z,
            up: body * Vec3::Y,
            ..centre
        }.view();
        // The CPU walk uses one symmetric frustum. Enclose both eyes and allow for
        // near objects, projection offsets and small differences in eye orientation.
        let mut tan = 0.0f32;
        let mut views = eyes.map(|eye| {
            let [l, r, b, t] = eye.tangents;
            let (sx, sy) = (2.0 / (r - l), 2.0 / (t - b));
            let (ox, oy) = ((r + l) / (r - l), (t + b) / (t - b));
            tan = tan.max((-l).max(r) / aspect).max(t.max(-b));
            let z = far / (near - far);
            // The cross product in Camera::view rebuilds a right-handed
            // basis. Restore the reflected winding in its X scale only. The
            // off-axis frustum, HUD and submitted eye order belong to OpenXR.
            let projection = Mat4::from_cols(
                Vec4::new(-x * sx, 0.0, 0.0, 0.0),
                Vec4::new(0.0, sy, 0.0, 0.0),
                Vec4::new(ox, oy, z, -1.0),
                Vec4::new(0.0, 0.0, near * z, 0.0),
            );
            let mut cam = camera(eye.position, eye.orientation);
            cam.fov_y_radians = 2.0 * t.max(-b).atan();
            // Keep the complete HUD inside +/-26 degrees with a 2 m convergence
            // distance. Its logical canvas is independent of both render targets.
            let delta = mid_rot.inverse() * (eye.position - middle);
            let half_w = 0.48;
            let half_h = half_w * crate::QUEST_HUD.1 as f32 / crate::QUEST_HUD.0 as f32;
            let hud = [sx * half_w, sy * half_h, -ox - sx * delta.x * 0.5, -oy - sy * delta.y * 0.5];
            View {
                camera: cam,
                specular_view,
                projection,
                hud,
                lens_source: false,
            }
        });
        centre.fov_y_radians = 2.0 * (tan + 0.15).atan();
        views[0].lens_source = true;
        Pair { centre, views }
    }
}

/// A fixed, level cinema screen anchored to the recentered seat. Use the same
/// transform for composition and pointer hits, including when the user leans.
#[cfg(any(test, target_os = "android"))]
#[derive(Clone, Copy)]
pub struct Panel {
    pub position: Vec3,
    pub orientation: Quat,
    pub size: [f32; 2],
}

#[cfg(any(test, target_os = "android"))]
impl Seat {
    pub fn panel(self, aspect: f32) -> Panel {
        let orientation = self.inverse_orientation.inverse();
        Panel {
            position: self.position + orientation * Vec3::new(0.0, -0.06, -1.6),
            orientation,
            size: [2.6, 2.6 / aspect],
        }
    }
}

#[cfg(any(test, target_os = "android"))]
impl Panel {
    pub fn hit(self, origin: Vec3, ray: Vec3) -> Option<[f32; 2]> {
        let inverse = self.orientation.inverse();
        let start = inverse * (origin - self.position);
        let dir = inverse * ray;
        if dir.z > -0.0001 || start.z <= 0.0 {
            return None;
        }
        let point = start - dir * (start.z / dir.z);
        let uv = [0.5 + point.x / self.size[0], 0.5 - point.y / self.size[1]];
        uv.iter().all(|v| (0.0..=1.0).contains(v)).then_some(uv)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn eyes() -> [Eye; 2] {
        [-1.0, 1.0].map(|s| Eye {
            position: Vec3::new(s * 0.032, 1.6, 0.0),
            orientation: Quat::IDENTITY,
            tangents: [-1.2, 0.9, -0.8, 1.1],
        })
    }
    fn close(a: Vec3, b: Vec3) {
        assert!(a.distance(b) < 0.0001, "{a:?} != {b:?}");
    }

    #[test]
    fn seat_rotation_and_ipd_follow_the_car() {
        let eyes = eyes();
        let pos = Vec3::new(4.0, 1.0, 2.0);
        let body = Quat::from_rotation_y(1.2);
        let pair = Seat::recenter(eyes).project(eyes, pos, body, 700.0, 1.8, false);
        close(pair.centre.position, pos);
        close(
            pair.views[1].camera.position - pair.views[0].camera.position,
            body * Vec3::X * 0.064,
        );
        close((pair.centre.target - pos).normalize(), body * Vec3::Z);
        assert!(pair.views[0].hud[2] > pair.views[1].hud[2]);
    }

    #[test]
    fn fixed_driver_keeps_road_and_eye_offsets_when_headset_is_face_down() {
        let rest = eyes().map(|mut e| {
            e.orientation = Quat::from_rotation_y(0.04 * e.position.x.signum());
            e
        });
        let rot = Quat::from_rotation_y(1.9) * Quat::from_rotation_x(-1.57) * Quat::from_rotation_z(0.42);
        let moved = rest.map(|e| Eye {
            position: rot * e.position + Vec3::new(1.1, 0.42, -0.6),
            orientation: rot * e.orientation,
            ..e
        });
        let origin = Vec3::new(1., -2., 3.);
        let body = Quat::from_rotation_y(-0.5) * Quat::from_rotation_x(0.1);
        for mirror in [false, true] {
            let expected = Seat::recenter(rest).project(rest, origin, body, 700., 1., mirror);
            let actual = Seat::fixed_driver(moved).project(moved, origin, body, 700., 1., mirror);
            close(actual.centre.position, origin);
            close(actual.centre.target, expected.centre.target);
            close(actual.centre.up, expected.centre.up);
            for (a, b) in actual.views.into_iter().zip(expected.views) {
                close(a.camera.position, b.camera.position);
                close(a.camera.target, b.camera.target);
                close(a.camera.up, b.camera.up);
                assert_eq!(a.projection, b.projection);
            }
        }
    }

    #[test]
    fn mirrored_race_preserves_eye_order_and_cockpit_under_head_motion() {
        let mut rest = eyes();
        rest[1].tangents = [-0.82, 1.26, -0.94, 0.97];
        let seat = Seat::recenter(rest);
        let turn = Quat::from_rotation_y(-0.38) * Quat::from_rotation_z(0.18);
        let moved = rest.map(|e| Eye {
            position: turn * (e.position - seat.position) + seat.position + Vec3::new(0.12, -0.1, 0.02),
            orientation: turn * Quat::from_rotation_y(e.position.x),
            ..e
        });
        let body = Quat::from_rotation_y(1.2) * Quat::from_rotation_x(0.23);
        let origin = Vec3::new(10., 0., 8.);
        let reflect = |v: Vec3| Vec3::new(-v.x, v.y, v.z);
        let driver = Vec3::new(-0.32, 1., -0.2);
        let project = |pos, mirror| seat.project(moved, origin + body * pos, body, 700., 1., mirror);
        let normal = project(driver, false);
        let mirrored = project(reflect(driver), true);
        close(mirrored.centre.position, origin + body * reflect(body.inverse() * (normal.centre.position - origin)));
        for (left, right) in normal.views.into_iter().zip(mirrored.views) {
            assert_eq!(left.hud, right.hud);
            assert_eq!(left.lens_source, right.lens_source);
            let ndc = |v: View, p| (v.projection * v.camera.view()).project_point3(origin + body * p);
            for point in [Vec3::new(0.2, 0.82, 0.5), Vec3::new(-4., 0., 20.), Vec3::new(9., 2., 18.)] {
                close(ndc(left, point), ndc(right, reflect(point)));
            }
        }
    }

    #[test]
    fn car_highlights_ignore_head_tracking_and_eye_cant() {
        let e = eyes();
        let seat = Seat::recenter(e);
        let body = Quat::from_rotation_y(1.2) * Quat::from_rotation_x(0.23);
        let reference = seat.project(e, Vec3::ZERO, body, 700., 1., false).centre.view();
        let turn = Quat::from_rotation_y(-1.1) * Quat::from_rotation_z(0.6);
        let moved = e.map(|eye| Eye {
            orientation: turn * Quat::from_rotation_y(eye.position.x),
            position: turn * eye.position + Vec3::new(0.12, -0.2, 0.04),
            ..eye
        });
        for eye in seat.project(moved, Vec3::ZERO, body, 700., 1., false).views {
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                close(eye.specular_view.transform_vector3(axis), reference.transform_vector3(axis));
            }
            assert_ne!(eye.camera.view(), reference);
        }
    }

    #[test]
    fn cockpit_hud_stays_central_and_is_independent_of_window_shape() {
        let e = eyes();
        let project = |aspect| Seat::recenter(e).project(e, Vec3::ZERO, Quat::IDENTITY, 700.0, aspect, false).views[0].hud;
        let hud = project(1.0);
        assert_eq!(hud, project(2.2));
        assert!((hud[0] * 1.05 - 0.48).abs() < 1e-5);
        assert!((hud[1] * 0.95 - 0.32).abs() < 1e-5);
    }

    #[test]
    fn panel_hit_follows_recenter_and_rejects_misses() {
        let q = Quat::from_rotation_y(1.2);
        let e = eyes().map(|mut e| {
            e.orientation = q;
            e
        });
        let panel = Seat::recenter(e).panel(2.0);
        let origin = Vec3::new(0.05, 1.45, 0.2);
        let target = panel.position + q * Vec3::new(0.65, 0.325, 0.0);
        let [u, v] = panel.hit(origin, (target - origin).normalize()).unwrap();
        assert!((u - 0.75).abs() < 1e-5 && (v - 0.25).abs() < 1e-5);
        assert!(panel.hit(origin, q * Vec3::Z).is_none());
        assert!(panel.hit(origin, q * Vec3::X).is_none());
        assert!(panel.hit(origin, q * Vec3::new(2.0, 0.0, -1.0)).is_none());
    }

    #[test]
    fn the_lens_probe_runs_once_on_the_panel_or_the_stereo_pair() {
        let e = eyes();
        let pair = Seat::recenter(e).project(e, Vec3::ZERO, Quat::IDENTITY, 700., 1.8, false);
        for reference in [true, false] {
            let probe = Some(crate::LensProbe { x: 290., y: 187., reference, test: !reference });
            assert_eq!(lens_probe(None, probe), probe);
            assert_eq!(lens_probe(Some(&pair.views[0]), probe), probe);
            assert_eq!(lens_probe(Some(&pair.views[1]), probe), None);
        }
        assert_eq!(lens_probe(None, None), None);
        assert_eq!(lens_probe(Some(&pair.views[0]), None), None);
    }

    #[test]
    fn sun_visibility_samples_the_left_sprite_not_the_centre_frustum() {
        let e = eyes();
        let pair = Seat::recenter(e).project(e, Vec3::ZERO, Quat::IDENTITY, 700.0, 1.8, false);
        let [left, right] = pair.views;
        assert!(left.lens_source && !right.lens_source);
        let [x, y] = left.sun_point(Vec3::Z).unwrap();
        assert!((x - 640.0 * (1.2 + 0.032) / 2.1).abs() < 0.001);
        assert!((y - 480.0 * 1.1 / 1.9).abs() < 0.001);
        assert_eq!(left.sun_point(-Vec3::Z), None);
        assert_eq!(left.sun_point(Vec3::Z + Vec3::X * 2.0), None);
    }

    #[test]
    fn off_axis_frustum_hits_all_edges_and_depth_limits() {
        let eyes = eyes();
        let pair = Seat::recenter(eyes).project(eyes, Vec3::ZERO, Quat::IDENTITY, 700.0, 1.0, false);
        let eye = pair.views[0];
        let vp = eye.projection * eye.camera.view();
        close(
            vp.project_point3(eye.camera.position + Vec3::new(-1.2, -0.8, 1.0) * eye.camera.near),
            Vec3::new(-1.0, -1.0, 0.0),
        );
        close(
            vp.project_point3(eye.camera.position + Vec3::new(0.9, 1.1, 1.0) * 700.0),
            Vec3::ONE,
        );
    }

    #[test]
    fn reversed_depth_preserves_asymmetric_views_and_resolves_distant_surfaces() {
        let eyes = eyes();
        for mirror in [false, true] {
            let pair = Seat::recenter(eyes).project(eyes, Vec3::ZERO, Quat::IDENTITY, 1400.0, 1.0, mirror);
            for eye in pair.views {
                let vp = eye.view_projection(true);
                let at = |d| eye.camera.position + Vec3::new(0.3, -0.2, 1.0) * d;
                let depth = |d| vp.project_point3(at(d)).z;
                assert!((depth(eye.camera.near) - 1.0).abs() < 1e-5);
                assert!(depth(eye.camera.far).abs() < 1e-6);
                assert!(depth(400.0) > depth(400.01));
                let point = at(90.0);
                let xy = eye.view_projection(false).project_point3(point).truncate();
                assert_eq!(vp.project_point3(point).truncate(), xy);
            }
        }
    }

    #[test]
    fn recenter_preserves_pitch_and_maps_real_forward_translation() {
        let yaw = Quat::from_rotation_y(0.8);
        let pitched = eyes().map(|mut e| {
            e.orientation = yaw * Quat::from_rotation_x(0.25);
            e
        });
        let moved = pitched.map(|mut e| {
            e.position += yaw * Vec3::NEG_Z * 0.2;
            e
        });
        let pair = Seat::recenter(pitched).project(moved, Vec3::ZERO, Quat::IDENTITY, 700.0, 1.7, false);
        close(pair.centre.position, Vec3::Z * 0.2);
        close(
            (pair.centre.target - pair.centre.position).normalize(),
            Vec3::new(0.0, 0.25f32.sin(), 0.25f32.cos()),
        );
    }
}
