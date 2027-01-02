//! Car-local instrumentation. Render the map and statistics once, then depth-test
//! the display and mirror meshes alongside the car from each projected eye.
use crate::*;
use glam::Vec2;
use nfs_renderer::{DrawItem, MaterialDesc, MaterialId, MeshData, MeshId, Vertex};

const WIDTH: f32 = 268.;
const MAIN_HEIGHT: f32 = 132.;
const HEIGHT: f32 = MAIN_HEIGHT + 80.;
const TINT: f32 = 0.85;
const SIDE_U: [f32; 3] = [0.31, 0.5, 0.69];

#[derive(Default)]
pub(crate) struct Cockpit {
    source: Option<u64>,
    rounding: u8,
    eye: Option<Vec3>,
    glass: Option<MeshId>,
    glass_triangles: Vec<[Vertex; 3]>,
    glass_region: Option<Region>,
    reuse_capture: bool,
    display: Option<MeshId>,
    screen: Option<TextureId>,
    mirror_material: Option<(TextureId, MaterialId)>,
    display_material: Option<(TextureId, MaterialId)>,
}

impl Cockpit {
    // The physics origin is one body lift above the rendered model. Apply
    // the shell's scale and reflection to the seat before changing origins.
    fn eye_offset(&self, mirror: bool, scale: f32, lift: f32) -> Option<Vec3> {
        Some(self.eye? * cabin_scale(mirror, scale) - Vec3::Y * lift)
    }

    pub(crate) fn end_race(&mut self) {
        // The race capture owns meshes and materials. Offscreen targets
        // (like refl.mirror_tex) live with the renderer and can be reused.
        *self = Self {
            screen: self.screen,
            ..Self::default()
        };
    }
}

// One UV envelope covers every mirror that can be seen on the reuse frame. The rear lens,
// viewport and texture never move. Only the rasterizer's scissor changes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Region {
    lo: Vec2,
    hi: Vec2,
}

impl Region {
    const EMPTY: Self = Self { lo: Vec2::ONE, hi: Vec2::ZERO };

    fn visible(glass: &[[Vertex; 3]], pose: Mat4, eyes: [Mat4; 2]) -> Self {
        let clips = eyes.map(|vp| (vp.as_dmat4() * pose.as_dmat4()).as_mat4());
        if !glass.iter().any(|tri| clips.iter().any(|clip| intersects(tri, *clip))) {
            return Self::EMPTY;
        }
        // A head turn may expose a different pane on the second frame. Capture
        // all glass UVs together so no pane samples outside the old scissor.
        let mut region = Self::EMPTY;
        for v in glass.iter().flatten() {
            region.lo = region.lo.min(Vec2::from(v.uv));
            region.hi = region.hi.max(Vec2::from(v.uv));
        }
        region
    }

    fn pixels(self, width: u32, height: u32) -> Option<[u32; 4]> {
        if self == Self::EMPTY {
            return None;
        }
        // Leave a border for filtering at the glass edges. Round outwards.
        let size = Vec2::new(width as f32, height as f32);
        let lo = (self.lo * size - 16.).floor().max(Vec2::ZERO).as_uvec2();
        let hi = (self.hi * size + 16.).ceil().min(size).as_uvec2();
        Some([lo.x, lo.y, hi.x - lo.x, hi.y - lo.y])
    }
}

// A triangle can cross the frustum even when no corner is inside. Reject
// only when all three corners lie beyond the same plane, with a guard band.
fn intersects(tri: &[Vertex; 3], clip: Mat4) -> bool {
    let mut outside = 0x3f;
    for v in tri {
        let q = clip * Vec3::from(v.position).extend(1.);
        let edge = q.w + 0.01;
        outside &= u8::from(q.x < -edge)
            | (u8::from(q.x > edge) << 1)
            | (u8::from(q.y < -edge) << 2)
            | (u8::from(q.y > edge) << 3)
            | (u8::from(q.z < -0.01) << 4)
            | (u8::from(q.z > edge) << 5);
    }
    outside == 0
}

impl Cockpit {
    pub(crate) fn reset_capture(&mut self) {
        self.reuse_capture = false;
        self.glass_region = None;
    }

    // Alternate submitted cockpit views. Traffic and long XR intervals must
    // never add another rear pass just as the renderer falls behind.
    fn refresh(&mut self, has_texture: bool) -> bool {
        let visible = self.glass_region.take() != Some(Region::EMPTY);
        self.reuse_capture = visible && (!has_texture || !self.reuse_capture);
        self.reuse_capture
    }
}

fn vertex(p: Vec3, uv: [f32; 2], gain: f32) -> Vertex {
    Vertex {
        position: p.to_array(),
        normal: [0., 0., -1.],
        uv,
        color: [gain, gain, gain, 1.],
    }
}

#[derive(Default)]
struct Layout {
    wheel: Option<(Vec3, Vec3)>,
    eye: Option<Vec3>,
    surfaces: [Vec<[Vec3; 3]>; 3],
}

/// Landmarks in the unscaled cabin, measured with the driver sitting straight.
struct SeatedDriver {
    hip_y: f32,
    crown_y: f32,
    head_back_z: f32,
}

impl SeatedDriver {
    fn measure(points: impl Iterator<Item = Vec3> + Clone) -> Option<Self> {
        // DriverBody2 ends at the belt. Its bottom edge approximates the hip
        // joint. Restrict the rear extent to the head, above the shoulders.
        let (lo, hi) = bounds(points.clone());
        if !(0.65..0.85).contains(&(hi.y - lo.y)) {
            return None;
        }
        let (head, _) = bounds(points.filter(|p| p.y > hi.y - 0.15));
        Some(Self { hip_y: lo.y, crown_y: hi.y, head_back_z: head.z })
    }

    fn eye(&self, (lo, hi): (Vec3, Vec3), glass_top: f32) -> Option<Vec3> {
        // UMTRI-2001-8, figs. 6 and 10. For a 1.75 m driver the eyes are
        // roughly 645 mm above the hips and 174 mm ahead of the occiput.
        // Allow 102 mm from crown to eyes in low cabins like the 914.
        let hub = (lo + hi) * 0.5;
        let y = (self.hip_y + 0.645).min(self.crown_y - 0.102);
        let z = self.head_back_z + 0.174;
        // Incomplete or differently modelled custom cars keep their TPG view.
        if !hub.is_finite()
            || !(0.25..0.70).contains(&(hub.z - z))
            || !(0.10..0.50).contains(&(y - hub.y))
            || glass_top < hi.y + 0.09
        {
            return None;
        }
        // Keep the level sightline above the rim and below the windshield
        // frame. The 550 has very little room between the two. Allow room
        // to lean forward even in the 914's short driver model.
        let y = y.min(glass_top - 0.10).max(hi.y + 0.055);
        Some(Vec3::new(hub.x, y, z.min(hub.z - 0.42)))
    }
}

fn cabin_scale(mirror: bool, scale: f32) -> Vec3 {
    Vec3::new(if mirror { -scale } else { scale }, scale, scale)
}

// Mirror mounts can face the driver too. The 930 even shares a geometric
// edge with the glass, but the texture coordinates break at that edge.
// Keep one continuous patch across all candidates, including cars with
// both SideMirrorLeft and a second copy in SideMirror (944).
type WingFace = [(Vec3, Vec2); 3];

fn keep_pane(mut remaining: Vec<WingFace>, faces: &mut Vec<[Vec3; 3]>) {
    let mut largest: f32 = faces.iter().map(|[a, b, c]| (*b - *a).cross(*c - *a).length()).sum();
    while let Some(first) = remaining.pop() {
        let mut patch = vec![first];
        let mut area = 0.;
        let mut i = 0;
        while i < patch.len() {
            let tri = patch[i];
            let [a, b, c] = tri.map(|v| v.0);
            area += (b - a).cross(c - a).length();
            remaining.retain(|other| {
                let shared = tri.iter().filter(|(p, uv)| other.iter().any(|(q, st)| {
                    p.distance_squared(*q) < 1e-8 && uv.distance_squared(*st) < 1e-10
                })).count();
                if shared >= 2 {
                    patch.push(*other);
                }
                shared < 2
            });
            i += 1;
        }
        if area > largest {
            *faces = patch.into_iter().map(|t| t.map(|v| v.0)).collect();
            largest = area;
        }
    }
}

// Measure the rim from the nominal driver's seat once, independent of
// either eye and head tracking. Car XY alone favours one edge of an
// oblique wing mirror (particularly the round 356 B mirror).
fn pane_projection(centre: Vec3, seat: Vec3) -> impl Fn(Vec3) -> Vec3 {
    let view = centre - seat;
    let forward = view.normalize_or_zero();
    let right = Vec3::Y.cross(forward).normalize_or_zero();
    let up = forward.cross(right);
    let distance = view.length().max(0.001);
    move |p| {
        let d = p - centre;
        Vec3::new(right.dot(d), up.dot(d), 1. + forward.dot(d) / distance)
    }
}

// Offset each projected edge by the same width. Clip the actual 3D
// triangles in homogeneous coordinates so the image stays on the mesh.
fn inset_glass(faces: &[[Vec3; 3]], project: &impl Fn(Vec3) -> Vec3, rim: f32) -> Vec<[Vec3; 3]> {
    let pts: Vec<_> = faces.iter().flatten().map(|&p| {
        let q = project(p);
        q.truncate() / q.z
    }).collect();
    let hull = nfs_physics::hull::convex_hull_of(&pts, |p| (p.x, p.y));
    if hull.len() < 3 {
        return Vec::new();
    }
    let planes: Vec<_> = hull.iter().zip(hull.iter().cycle().skip(1)).map(|(&a, &b)| {
        let edge = b - a;
        let inward = Vec2::new(edge.y, -edge.x).normalize_or_zero();
        inward.extend(-inward.dot(a) - rim)
    }).collect();
    let mut result = Vec::new();
    let (mut poly, mut clipped) = (Vec::new(), Vec::new());
    for face in faces {
        poly.clear();
        poly.extend_from_slice(face);
        for plane in &planes {
            let Some(mut prev) = poly.last().copied() else { break };
            let side = |p: Vec3| plane.dot(project(p));
            let mut d0 = side(prev);
            clipped.clear();
            for &point in &poly {
                let d1 = side(point);
                if (d0 > 0. && d1 < 0.) || (d0 < 0. && d1 > 0.) {
                    clipped.push(prev.lerp(point, d0 / (d0 - d1)));
                }
                if d1 >= 0. {
                    clipped.push(point);
                }
                prev = point;
                d0 = d1;
            }
            std::mem::swap(&mut poly, &mut clipped);
        }
        for k in 2..poly.len() {
            let (a, b, c) = (poly[0], poly[k - 1], poly[k]);
            if (b - a).cross(c - a).length_squared() > 1e-16 {
                result.push([a, b, c]);
            }
        }
    }
    result
}

fn bounds(points: impl Iterator<Item = Vec3>) -> (Vec3, Vec3) {
    points.fold((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)), |(lo, hi), v| {
        (lo.min(v), hi.max(v))
    })
}

impl Layout {
    // Only the selected style's cockpit LOD. The interior mirror belongs to
    // the cabin or its decals, while the wing mirror glass is part of the shell.
    fn from_car(car: &CarAssets, style: &nfs_assets::car::CarStyle, rounding: u8) -> Self {
        let mut layout = Self::default();
        let mut driver = None;
        let mut glass_top = 0.0_f32;
        let model_to_body = nfs_game::world::MODEL_TO_BODY;
        let Ok(articles) = car.crp.articles(&car.crp_data) else {
            return layout;
        };
        for a in articles {
            let Ok(g) = car.crp.article_geometry(&car.crp_data, &a) else {
                continue;
            };
            let Some(b) = g.base.as_ref() else { continue };
            let tr = model_to_body
                * g.transforms
                    .iter()
                    .find(|(i, _)| *i == 1)
                    .map_or(Mat4::IDENTITY, |t| Mat4::from_cols_array(&t.1));
            // Use the same unhelmeted reference driver regardless of the
            // selected skin. Body animation 6 has its neutral pose at frame 2.
            if g.name.eq_ignore_ascii_case("DriverBody2") {
                if let Ok(pose) = car.crp.article_geometry_frame_lod(&car.crp_data, &a, 2, 1) {
                    let points = pose.primitives.iter().flat_map(|p| &p.positions);
                    driver = SeatedDriver::measure(points.map(|&v| tr.transform_point3(Vec3::from(v))));
                }
                continue;
            }
            if !style.article_enabled(b.tag[0], b.tag[1]) {
                continue;
            }
            let name = g.name.to_ascii_lowercase();
            if name.starts_with("interiorglass") {
                for p in g.primitives.iter().filter(|p| p.lod == 1).flat_map(|p| &p.positions) {
                    let v = tr.transform_point3(Vec3::from(*p));
                    if v.z >= 0. {
                        glass_top = glass_top.max(v.y);
                    }
                }
                continue;
            }
            let wheel = b.rot_channel == 5 && name.starts_with("steer");
            // The 550's single fender mirror is a flat patch in the exterior decals.
            let fender = name == "decal" && car.model.eq_ignore_ascii_case("550");
            let wing = name.contains("mirror") || fender;
            let cabin = (name.starts_with("interior") || name == "decalinterior") && !name.contains("glass");
            if !wheel && !wing && !cabin {
                continue;
            }
            for part in nfs_assets::mesh::car_article_meshes(&g, 1, &mut 0) {
                let mesh = part.mesh;
                let points: Vec<_> = mesh
                    .vertices
                    .iter()
                    .map(|v| tr.transform_point3(Vec3::from(v.position)))
                    .collect();
                if fender {
                    let (lo, hi) = bounds(points.iter().copied());
                    if (hi.z - lo.z) > 0.001 || lo.y < 0.75 || lo.z < 0.50 || lo.x.abs() < 0.5 {
                        continue;
                    }
                }
                if wheel {
                    let (lo, hi) = bounds(points.into_iter());
                    if hi.x - lo.x > 0.20 && layout.wheel.is_none_or(|(a, b)| hi.x - lo.x > b.x - a.x) {
                        layout.wheel = Some((lo, hi));
                    }
                    continue;
                }
                // Match the car's E42 mesh. Refine the whole part so the
                // shared edges at the rim get the same normals as the shell.
                let refined = if wing && rounding > 0
                    && matches!(nfs_assets::round::part_kind(&g.name, false), Some(nfs_assets::round::Kind::Smooth))
                {
                    let params = nfs_assets::round::params(rounding);
                    nfs_assets::round::refine_pn(&mesh, params.pn_n, params.crease_cos)
                } else {
                    None
                };
                let drawn = refined.as_ref().map_or(&mesh, |(m, _)| m);
                // The GT1 stores both wings in the same material mesh.
                let mut wings = [Vec::new(), Vec::new()];
                for idx in drawn.indices.chunks_exact(3) {
                    // Classify the authored triangle, not its curved subtriangles.
                    let source = refined.as_ref().map_or(idx, |(_, map)| &map.src[idx[0] as usize].0);
                    let face = [0, 1, 2].map(|k| points[source[k] as usize]);
                    let [a, b, c] = face;
                    let normal = (b - a).cross(c - a).normalize_or_zero();
                    let (lo, hi) = bounds(face.into_iter());
                    let size = hi - lo;
                    if wing {
                        if normal.z < -0.68 && normal.y.abs() < 0.38 && size.x > 0.003 {
                            wings[usize::from(a.x > 0.)].push([0, 1, 2].map(|k| {
                                let v = drawn.vertices[idx[k] as usize];
                                (tr.transform_point3(Vec3::from(v.position)), Vec2::from(v.uv))
                            }));
                        }
                    } else if normal.z < -0.85
                        && lo.x > -0.16
                        && hi.x < 0.16
                        && lo.y > 0.89
                        && (lo.x < -0.024 || hi.x > 0.024)
                        && lo.z > -0.05
                        && hi.z < 0.67
                        && size.z < 0.075
                        && size.x > 0.012
                        && size.y < 0.092
                    {
                        layout.surfaces[1].push(face);
                    }
                }
                for (side, faces) in [0, 2].into_iter().zip(wings) {
                    if !faces.is_empty() {
                        keep_pane(faces, &mut layout.surfaces[side]);
                    }
                }
            }
        }
        // Both police 356s share the 356 B seats and wheel but omit the
        // driver article. Use the 356 B's neutral landmarks in that cabin.
        if driver.is_none() && (car.model.eq_ignore_ascii_case("cop356") || car.model.eq_ignore_ascii_case("cop356_german")) {
            driver = Some(SeatedDriver { hip_y: 0.3317, crown_y: 1.0934, head_back_z: -0.3792 });
        }
        if let (Some(driver), Some(wheel)) = (driver, layout.wheel) {
            layout.eye = driver.eye(wheel, glass_top);
        }
        layout
    }

    // A single wide rear pass covers all the mirrors. Each pane gets its
    // own field of view with the same horizontal/vertical angular scale.
    fn mirrors(&self, seat: Vec3) -> MeshData {
        let mut mesh = MeshData::default();
        for (i, faces) in self.surfaces.iter().enumerate() {
            if faces.is_empty() {
                continue;
            }
            let (lo, hi) = bounds(faces.iter().flatten().copied());
            let centre = (lo + hi) * 0.5;
            let span = hi - lo;
            if span.x < 0.06 || span.y < 0.022 {
                continue;
            }
            // Cabin mirrors have a thin, painted frame in the model's XY plane.
            let projection = pane_projection(centre, seat);
            let project = |p: Vec3| if i == 1 { (p - centre).truncate().extend(1.) } else { projection(p) };
            let screen = |p: Vec3| {
                let q = project(p);
                (q.truncate() / q.z).extend(0.)
            };
            let (min, max) = bounds(faces.iter().flatten().copied().map(screen));
            let width = (max - min).truncate().min_element();
            let rim = if i == 1 { 0.004 } else { (width * 0.065).min(0.008) };
            let glass = inset_glass(faces, &project, rim);
            let (min, max) = bounds(glass.iter().flatten().copied().map(screen));
            let pane = (max - min).truncate();
            if pane.min_element() <= 0.001 {
                continue;
            }
            let mid = (min + max) * 0.5;
            let scale = if i == 1 {
                0.41 / pane.x
            } else {
                (0.34 / pane.x).min(0.32 / pane.y)
            };
            for face in glass {
                for p in face {
                    let d = screen(p) - mid;
                    let u = SIDE_U[i] + d.x * scale;
                    // The rear camera already toggles its projection in a
                    // mirrored race. Left glass still samples the left of the image.
                    let uv = [u, 0.5 - d.y * scale / 0.35];
                    mesh.indices.push(mesh.vertices.len() as u32);
                    mesh.vertices.push(vertex(p, uv, TINT));
                }
            }
        }
        mesh
    }

    fn dashboard(&self, seat: Vec3) -> MeshData {
        let (lo, hi) = self
            .wheel
            .unwrap_or((seat + Vec3::new(-0.17, -0.36, 0.4), seat + Vec3::new(0.17, -0.04, 0.5)));
        let y = (lo.y + hi.y) * 0.5;
        let mut mesh = MeshData::default();
        let mut block = |centre: Vec3, facing: Quat, height: f32, left: f32, right: f32| {
            let width = height * WIDTH / HEIGHT * (right - left);
            let start = mesh.vertices.len() as u32;
            for [u, v] in [[0., 0.], [1., 0.], [1., 1.], [0., 1.]] {
                let point = centre + facing * Vec3::new((u - 0.5) * width, (0.5 - v) * height, 0.);
                mesh.vertices.push(vertex(point, [left + (right - left) * u, v], 1.));
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| start + i));
        };
        if seat.x > 0. {
            // On the right-hand-drive race cars the door is immediately
            // beside the rim. Stack the two halves on the inside of the door.
            let facing = Quat::from_rotation_y(1.1) * Quat::from_rotation_x(0.16);
            let height = 0.11 * HEIGHT / MAIN_HEIGHT;
            let centre = Vec3::new(hi.x, y + 0.02, seat.z + 0.232) - facing * Vec3::Y * (height - 0.11);
            let half = facing * Vec3::Y * (height * 0.5);
            block(centre + half, facing, height, 0., 132. / WIDTH);
            block(centre - half, facing, height, 132. / WIDTH, 1.);
        } else {
            let centre = Vec3::new(hi.x + 0.185, y + 0.023, lo.z + 0.015);
            let facing = Quat::from_rotation_y(0.54) * Quat::from_rotation_x(0.24);
            // Extend downwards without moving the instruments or covering the road.
            let drop = 0.15 * (HEIGHT - MAIN_HEIGHT) / WIDTH;
            block(centre - facing * Vec3::Y * drop, facing, 0.30 * HEIGHT / WIDTH, 0., 1.);
        }
        mesh
    }
}

fn attach(
    scene: &mut Scene,
    r: &mut Renderer,
    mesh: MeshId,
    pose: Mat4,
    texture: TextureId,
    depth_bias: i32,
    slot: &mut Option<(TextureId, MaterialId)>,
) {
    let material = match *slot {
        Some((id, m)) if id == texture => m,
        _ => {
            let m = r.create_material(MaterialDesc {
                cull_back: false,
                clamp: [true; 2],
                depth_bias,
                ..MaterialDesc::textured(texture)
            });
            *slot = Some((texture, m));
            m
        }
    };
    scene.items.push(DrawItem {
        main_view_only: true,
        ..DrawItem::new(mesh, material, pose)
    });
}

impl App {
    pub(crate) fn quest_refresh_mirror(
        &mut self,
        scissor: &mut Option<[u32; 4]>,
        size: (u32, u32),
    ) -> bool {
        if !self.quest_in_car() {
            self.touch.cockpit.reset_capture();
            return true;
        }
        let cockpit = &mut self.touch.cockpit;
        *scissor = cockpit.glass_region.and_then(|r| r.pixels(size.0, size.1));
        cockpit.refresh(self.refl.mirror_tex.is_some())
    }

    pub(crate) fn quest_prepare_cabin(&mut self) {
        let Some(model) = self.car_model.as_ref() else { return };
        let rounding = self.enh.level(nfs_renderer::E42);
        if self.touch.cockpit.display.is_some() && self.touch.cockpit.source == model.source_id() && self.touch.cockpit.rounding == rounding {
            return;
        }
        let style = CarModel::model_style(&self.car, self.track.is_night(), Some(self.race_roof()), self.skidpad_rule());
        let layout = Layout::from_car(&self.car, &style, rounding);
        let seat = layout.eye.or_else(|| {
            let cam = self.driver_cam?;
            let cam = if self.mirror { cam.mirrored() } else { cam };
            Some(cam.position + Vec3::Y * self.vehicle.as_ref().map_or(0., |v| v.body_lift))
        }).unwrap_or(Vec3::new(-0.33, 1., -0.16));
        let panel = layout.dashboard(seat);
        let glass = layout.mirrors(seat);
        let Some(r) = self.renderer.as_mut() else { return };
        let c = &mut self.touch.cockpit;
        for old in [c.display.take(), c.glass.take()].into_iter().flatten() {
            r.release_mesh(old)
        }
        c.source = model.source_id();
        c.rounding = rounding;
        c.eye = layout.eye;
        c.reset_capture();
        c.glass_triangles = glass
            .vertices
            .chunks_exact(3)
            .map(|v| [v[0], v[1], v[2]])
            .collect();
        c.display = Some(r.upload_mesh(&panel));
        if !glass.indices.is_empty() {
            c.glass = Some(r.upload_mesh(&glass))
        }
        tracing::info!(model=%self.car.model,mirrors=?layout.surfaces.each_ref().map(Vec::len),seat=?seat,wheel=?layout.wheel,"Quest cabin");
    }

    /// Keep the flat camera and replay data unchanged.
    pub(crate) fn quest_driver_offset(&self) -> Option<Vec3> {
        if self.quest_in_car()
            && let (Some(model), Some(v)) = (&self.car_model, &self.vehicle)
            && let Some(offset) = self.touch.cockpit.eye_offset(self.mirror, model.scale, v.body_lift)
        {
            return Some(offset);
        }
        self.driver_cam.map(|cam| cam.position)
    }

    pub(crate) fn quest_draw_cabin(&mut self, origin: Vec3, rotation: Quat) {
        let Some(model) = self.car_model.as_ref() else { return };
        // Match the shell's scale. In a mirrored race the view also flips X,
        // so the text stays readable and the display stays on the right.
        let scale = cabin_scale(self.mirror, model.scale);
        let pose = Mat4::from_scale_rotation_translation(scale, rotation, origin);
        let Some(r) = self.renderer.as_mut() else { return };
        let c = &mut self.touch.cockpit;
        c.glass_region = r
            .quest_clip_matrices()
            .map(|views| Region::visible(&c.glass_triangles, pose, views));
        if let (Some(mesh), Some(tex)) = (c.glass, self.refl.mirror_tex) {
            // One depth step ahead of the stock decals (-3 on the 550).
            // This changes only the depth test, never the stereo positions.
            attach(&mut self.scene, r, mesh, pose, tex, -4, &mut c.mirror_material);
        }
        if !self.hud_hidden
            && !self.photo.hides_hud()
            && self.results.is_none()
            && self.hud.is_some()
            && let (Some(mesh), Some(tex)) = (c.display, c.screen)
        {
            attach(&mut self.scene, r, mesh, pose, tex, 0, &mut c.display_material);
        }
    }

    pub(crate) fn quest_upload_dashboard(&mut self, panel: Vec<Sprite>) {
        if let Some(r) = self.renderer.as_mut() {
            let c = &mut self.touch.cockpit;
            c.screen = Some(r.render_dashboard(panel, WIDTH as u32 * 2, HEIGHT as u32 * 2, c.screen));
        }
    }

    pub(crate) fn quest_dashboard(
        &self,
        mut map: Vec<Sprite>,
        text: HudText<'_>,
        penalty: i64,
        alert: bool,
        wrong_way: bool,
    ) -> Vec<Sprite> {
        let h = self.hud.as_ref().expect("race HUD");
        let ar = WIDTH / HEIGHT;
        let mut panel = Vec::with_capacity(152);
        let ink = [0.035, 0.049, 0.064, 1.];
        let yellow = [1., 0.78, 0.18, 1.];
        let white = [0.96, 0.97, 1., 1.];
        let muted = [0.68, 0.78, 0.82, 1.];
        let red = [1., 0.21, 0.12, 1.];
        panel.push(h.quad(ar, 0., 0., WIDTH, HEIGHT, [0.14, 0.16, 0.18, 1.]));
        panel.push(h.quad(ar, 2., 2., WIDTH - 4., HEIGHT - 4., ink));
        panel.push(h.quad(ar, 6., 6., 120., 120., [0.075, 0.105, 0.14, 1.]));
        let (w, ht) = Hud::screen();
        for s in &mut map {
            s.pos[0] += 6. / w;
            s.pos[1] += (6. - 358.) / ht;
        }
        panel.extend(map);
        if let Some(v) = &self.vehicle {
            panel.push(h.quad(ar, 6., MAIN_HEIGHT, 120., 74., [0.075, 0.105, 0.14, 1.]));
            h.damage_diagram(&mut panel, ar, &v.damage, (6., MAIN_HEIGHT + 19.), true);
        }
        let ru = nfs_game::photo::is_russian(&self.fe.strings);
        let tr = |en: &'static str, ru_text: &'static str| if ru { ru_text } else { en };
        let order = self.live_order();
        let place = order.iter().position(|i| *i == 0).map_or(1, |k| k + 1);
        let race = self.race.as_ref();
        let tick = race.filter(|r| r.finished).map_or(self.tick, |r| r.tick);
        let elapsed = (tick.saturating_sub(RACE_START_TICK) as i64 + penalty).max(0) as u64;
        let lap = race.map_or(1, |r| r.laps + 1);
        let (left, right) = if wrong_way {
            (text.wrong_way.to_owned(), String::new())
        } else if self.tick >= 256 && self.tick < RACE_START_TICK && self.fe.test_drive.is_none() {
            (
                tr("START", "СТАРТ").into(),
                (RACE_START_TICK - self.tick).div_ceil(64).to_string(),
            )
        } else {
            (format!("{} {}", text.speed, text.speed_label), text.gear.into())
        };
        let mut label = |s: &str, x: f32, y: f32, max: f32, sz: f32, col| {
            let size = sz * (max / h.text_width(s, sz).max(1.)).min(1.);
            h.text(&mut panel, ar, s, (x, y), size, col);
        };
        label(&left, 134., 6., 99., 26., if wrong_way { red } else { yellow });
        label(&right, 237., 6., 23., 26., white);
        label(tr("POS", "ПОЗ"), 134., 37., 58., 14., muted);
        label(&format!("{place}/{}", order.len().max(1)), 134., 51., 58., 23., white);
        if self.track_is_linear() {
            let progress = race.map_or(0, |r| {
                let finish = r.linear.map_or(1., |(end, _)| end);
                let fraction = (r.progress - r.start_progress) / (finish - r.start_progress).max(f32::EPSILON);
                if r.finished {
                    100
                } else {
                    (fraction.clamp(0., 1.) * 100.) as u32
                }
            });
            label(tr("ROUTE", "ПУТЬ"), 200., 37., 61., 14., muted);
            label(&format!("{progress}%"), 200., 51., 61., 23., white);
        } else {
            label(tr("LAP", "КРУГ"), 200., 37., 61., 14., muted);
            label(
                &format!("{}/{}", lap.min(self.num_laps), self.num_laps),
                200.,
                51.,
                61.,
                23.,
                white,
            );
        }
        if let Some(fps) = self.quest_fps_label() {
            label(text.time_label, 134., 80., 50., 14., muted);
            label(&fps, 191., 78., 69., 17., [0.40, 0.91, 0.78, 1.]);
        } else {
            label(text.time_label, 134., 80., 120., 14., muted);
        }
        label(&format_ticks(elapsed), 134., 94., 126., 26., if alert { red } else { white });
        if let Some(v) = &self.vehicle {
            let over = self.mission.as_ref().is_some_and(|ms| nfs_game::skill::damage_over_limit(&ms.mission, &v.damage));
            let damage = |n: i32| if n >= 70 { red } else if n >= 30 { yellow } else { [0.40, 0.91, 0.78, 1.] };
            let avg = v.damage_avg() as i32;
            label(tr("DAMAGE", "УРОН"), 10., 133., 72., 15., if over { red } else { muted });
            label(&format!("{avg}%"), 84., 133., 40., 16., if over { red } else { damage(avg) });
            let names = [tr("ENGINE", "МОТОР"), tr("STEERING", "РУЛЕВОЕ"), tr("BODY", "КУЗОВ"), tr("SUSPENSION", "ПОДВЕСКА")];
            for (i, (name, value)) in names.into_iter().zip(self.damage_readings(v)).enumerate() {
                let y = 133. + i as f32 * 18.;
                label(name, 134., y, 83., 15., muted);
                let s = format!("{value}%");
                label(&s, 260. - h.text_width(&s, 17.).min(40.), y, 40., 17., damage(value));
            }
        }
        panel.push(h.quad(ar, 6., 128., WIDTH - 12., 1., [0.24, 0.28, 0.32, 1.]));
        for y in [33., 76.] {
            panel.push(h.quad(ar, 134., y, 126., 1., [0.24, 0.28, 0.32, 1.]));
        }
        Hud::resolve_text(&mut panel, (0., 0.));
        let (ox, oy) = Hud::origin();
        for s in &mut panel {
            s.pos = [(s.pos[0] * w - ox) / WIDTH, (s.pos[1] * ht - oy) / HEIGHT];
            s.size = s.size.map(|a| a * ht / HEIGHT);
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_driver_uses_the_head_not_a_protruding_shoulder() {
        let points = [
            Vec3::new(-0.35, 0.40, -0.20), // belt
            Vec3::new(-0.54, 0.94, -0.46), // shoulder
            Vec3::new(-0.35, 1.08, -0.33), // back of head
            Vec3::new(-0.35, 1.16, -0.25), // crown
        ];
        let wheel = (Vec3::new(-0.56, 0.56, 0.27), Vec3::new(-0.16, 0.96, 0.39));
        let driver = SeatedDriver::measure(points.into_iter()).unwrap();
        let eye = driver.eye(wheel, 1.23).unwrap();
        assert!(eye.abs_diff_eq(Vec3::new(-0.36, 1.045, -0.156), 1e-5));
        assert!(driver.eye(wheel, 0.).is_none());
        assert!(SeatedDriver::measure(points[2..].iter().copied()).is_none());
    }

    #[test]
    fn eye_follows_the_cabin_when_scaled_mirrored_or_lifted() {
        let eye = Vec3::new(0.31, 0.81, 0.17);
        let mut cockpit = Cockpit { eye: Some(eye), ..Default::default() };
        for (scale, lift) in [(1., 0.51), (1., 0.64), (0.4, 0.204)] {
            for mirror in [false, true] {
                let offset = cockpit.eye_offset(mirror, scale, lift).unwrap();
                let position = offset + Vec3::Y * lift;
                let x = if mirror { -eye.x } else { eye.x };
                assert!(position.abs_diff_eq(Vec3::new(x, eye.y, eye.z) * scale, 1e-6));
            }
        }
        cockpit.end_race();
        assert_eq!(cockpit.eye_offset(false, 1., 0.5), None);
    }

    #[test]
    fn mirror_visibility_checks_both_eyes_and_intersecting_triangles() {
        let glass = [[
            vertex(Vec3::new(-0.2, 0., 0.5), [0.25, 0.25], TINT),
            vertex(Vec3::new(0.2, 0., 0.5), [0.50, 0.25], TINT),
            vertex(Vec3::new(0., 0.2, 0.5), [0.25, 0.75], TINT),
        ]];
        let pose = Mat4::from_translation(Vec3::X * 2.);
        let eyes = [Mat4::IDENTITY, pose.inverse()];
        let left = Region::visible(&glass, pose, eyes);
        assert_eq!(left.pixels(960, 336), Some([224, 68, 272, 200]));
        assert_eq!(left, Region::visible(&glass, pose, [eyes[1], eyes[0]]));
        assert_eq!(Region::EMPTY, Region::visible(&glass, pose, [Mat4::IDENTITY; 2]));
        assert_eq!(Region::EMPTY, Region::visible(&glass, Mat4::from_translation(-Vec3::Z), eyes));
        assert_eq!(Region::EMPTY, Region::visible(&[], pose, eyes));
        let wide = [[
            vertex(Vec3::new(-2., 0., 0.5), [0., 0.], TINT),
            vertex(Vec3::new(2., 0., 0.5), [1., 0.], TINT),
            vertex(Vec3::new(0., 2., 0.5), [0., 1.], TINT),
        ]];
        let full = Region::visible(&wide, Mat4::IDENTITY, [Mat4::IDENTITY; 2]);
        assert_eq!(full.pixels(960, 336), Some([0, 0, 960, 336]));
    }

    #[test]
    fn mirror_never_speeds_up_in_traffic_or_after_a_missed_interval() {
        let mut c = Cockpit::default();
        let pane = Some(Region { lo: Vec2::ZERO, hi: Vec2::splat(0.5) });
        for frame in 0..72 {
            c.glass_region = pane;
            assert_eq!(c.refresh(frame != 0), frame % 2 == 0);
        }
        c.glass_region = pane;
        assert!(c.refresh(true));
        c.glass_region = Some(Region::EMPTY);
        assert!(!c.refresh(true));
        c.glass_region = pane;
        assert!(c.refresh(true));
        c.reset_capture();
        assert!(c.refresh(true));
        assert!(!c.refresh(true));
        assert!(c.refresh(true));
        assert!(c.refresh(false), "a missing texture cannot be reused");
    }

    #[test]
    fn turning_the_head_on_a_reused_frame_cannot_expose_uncaptured_glass() {
        let pane = |x, u| [
            vertex(Vec3::new(x, 0., 0.5), [u, 0.25], TINT),
            vertex(Vec3::new(x + 0.1, 0., 0.5), [u + 0.1, 0.25], TINT),
            vertex(Vec3::new(x, 0.1, 0.5), [u, 0.75], TINT),
        ];
        let glass = [pane(0., 0.1), pane(3., 0.8)];
        let a = Region::visible(&glass, Mat4::IDENTITY, [Mat4::IDENTITY; 2]);
        let b = Region::visible(&glass, Mat4::IDENTITY, [Mat4::from_translation(-3. * Vec3::X); 2]);
        assert_eq!(a, b);
        assert_eq!(a.lo.x, 0.1);
        assert!(a.hi.x >= 0.9);
    }

    #[test]
    fn display_clears_the_rim_and_keeps_its_colours() {
        for x in [-0.34, 0.31] {
            let seat = Vec3::new(x, 1., -0.15);
            let hi = Vec3::new(x + 0.17, 0.95, 0.36);
            let layout = Layout {
                wheel: Some((Vec3::new(x - 0.17, 0.61, 0.26), hi)),
                ..Default::default()
            };
            let panel = layout.dashboard(seat);
            assert_eq!(panel.indices.len(), if x > 0. { 12 } else { 6 });
            for v in panel.vertices {
                assert!(
                    (v.position[0] > hi.x || (v.position[0] > seat.x && v.position[2] < 0.26))
                        && v.position[1] < seat.y
                        && v.position[2] > seat.z
                );
                assert_eq!(v.color, [1.; 4]);
            }
        }
    }

    #[test]
    fn wing_glass_follows_the_tilted_shell_and_excludes_the_stalk() {
        let p = |x: f32, y: f32| Vec3::new(x, y, 0.2 + 0.12 * x - 0.1 * y);
        let (a, b, c, d) = (p(-0.8, 0.82), p(-0.8, 0.92), p(-0.7, 0.92), p(-0.7, 0.82));
        let mut layout = Layout::default();
        let wing = &mut layout.surfaces[0];
        let glass = |p: Vec3| (p, p.truncate());
        let stem = |p: Vec3| (p, Vec2::ZERO);
        let candidates = vec![
            [a, b, c].map(glass),
            [a, c, d].map(glass),
            [d, c, p(-0.67, 0.79)].map(stem),
        ];
        keep_pane(candidates.clone(), wing);
        keep_pane(candidates, wing);
        assert_eq!(wing.len(), 2);
        let seat = Vec3::new(-0.32, 1., -0.18);
        let glass = layout.mirrors(seat);
        // Every projected edge has the same clearance. The centre of an
        // oblique pane in perspective differs from its body-space midpoint.
        let project = pane_projection((a + c) * 0.5, seat);
        let at = |p| { let q = project(p); q.truncate() / q.z };
        let corners = [a, b, c, d].map(at);
        let gaps: [f32; 4] = std::array::from_fn(|i| {
            let start = corners[i];
            let edge = (corners[(i + 1) % 4] - start).normalize();
            glass.vertices.iter().map(|v| (at(Vec3::from(v.position)) - start).perp_dot(edge)).fold(f32::INFINITY, f32::min)
        });
        assert!(gaps.iter().all(|g| *g > 0.002 && (*g - gaps[0]).abs() < 1e-5), "{gaps:?}");
        for v in &glass.vertices {
            let [x, y, z] = v.position;
            assert!((p(x, y).z - z).abs() < 1e-6);
            assert!(x > a.x && x < c.x && y > a.y && y < c.y);
        }
    }

    #[test]
    fn tinted_glass_uses_the_corresponding_rear_view() {
        let mut layout = Layout::default();
        for (pane, x) in layout.surfaces.iter_mut().zip([-0.8, 0., 0.8]) {
            pane.push([
                Vec3::new(x - 0.08, 1., 0.4),
                Vec3::new(x - 0.08, 1.06, 0.4),
                Vec3::new(x + 0.08, 1., 0.4),
            ]);
        }
        let seat = Vec3::new(-0.32, 1., -0.2);
        let glass = layout.mirrors(seat);
        let rear = Camera { position: Vec3::ZERO, target: Vec3::NEG_Z, up: Vec3::Y, ..Camera::default() };
        let mut seen = [false; 3];
        for a in &glass.vertices {
            assert_eq!(a.color, [0.85, 0.85, 0.85, 1.]);
            assert!((a.position[2] - 0.4).abs() < 1e-6);
            if a.position[0].abs() > 0.4 {
                for mirrored in [false, true] {
                    let x = if mirrored { -a.position[0] } else { a.position[0] };
                    let clip = rear.view_projection_mirrored(1., !mirrored).project_point3(Vec3::new(x, 0., -5.));
                    assert_eq!(a.uv[0] < 0.5, clip.x < 0.);
                }
            }
            assert!(a.uv.iter().all(|v| (0.0..=1.0).contains(v)));
            if a.position[0] < -0.4 {
                seen[0] = true;
                assert!(a.uv[0] < 0.5);
            } else if a.position[0] > 0.4 {
                seen[2] = true;
                assert!(a.uv[0] > 0.5);
            } else {
                seen[1] = true;
            }
        }
        assert!(seen.into_iter().all(|s| s));
    }

    #[test]
    #[ignore = "needs the imported PC car files in NFS5_GAME_PATH"]
    fn mirror_alignment_across_body_styles() {
        let dir = std::path::PathBuf::from(std::env::var_os("NFS5_GAME_PATH").unwrap()).join("GameData/CarModel");
        let mut checked = 0;
        let mut failures = Vec::new();
        for name in [
            "356_1", "356a", "356b", "550", "901", "914", "930", "935", "944", "964", "993", "996", "boxster", "gt1",
            "f901", "f996", "fboxster", "cop356", "cop356_german", "cop930", "cop930_german", "cop993", "cop993_german",
        ] {
            let mut car = CarAssets::load_in(&dir, name).unwrap();
            let variants = car.tpg.sections.iter().filter(|s| s.name.to_ascii_lowercase().starts_with("style")).count().max(1);
            for style_index in 0..variants {
                car.style_index = style_index;
                for roof in [0, 1] {
                    let style = CarModel::model_style(&car, false, Some(roof), None);
                    let mut reference = None;
                    for level in [0, 1, 2] {
                        let layout = Layout::from_car(&car, &style, level);
                        let info = format!("{name} style {style_index}, roof {roof}, level {level}");
                        let seat = layout.eye.unwrap_or_else(|| panic!("{info}: missing driver position"));
                        let (lo, hi) = layout.wheel.unwrap();
                        let hub = (lo + hi) * 0.5;
                        assert_eq!(seat.x > 0., matches!(name, "gt1" | "935"), "{info}");
                        assert!((seat.x - hub.x).abs() < 0.001 && seat.y > hi.y + 0.05, "{info}: {seat:?}");
                        assert!((0.41..0.55).contains(&(hub.z - seat.z)), "{info}: {seat:?}");
                        assert_eq!(seat, *reference.get_or_insert(seat), "{info}: rounding moved driver");
                        if level == 0 {
                            println!("eye {name} {style_index} {roof} {:.4} {:.4} {:.4}", seat.x, seat.y, seat.z);
                        }
                        if matches!(name, "gt1" | "930" | "944") {
                            assert!(!layout.surfaces[0].is_empty() && !layout.surfaces[2].is_empty(), "{info}: missing wing");
                        }
                        if name == "930" {
                            for side in [0, 2] {
                                let (lo, _) = bounds(layout.surfaces[side].iter().flatten().copied());
                                assert!(lo.y > 0.80, "{info}: glass overlaps the mount");
                            }
                        }
                        let glass = layout.mirrors(seat);
                        if glass.indices.is_empty() {
                            failures.push(format!("{info}: missing glass"));
                        }
                        assert!(glass.vertices.iter().flat_map(|v| v.uv).all(|u| (0.0..=1.).contains(&u)), "{info}: invalid UV");
                        for side in [0, 2] {
                            let surface = &layout.surfaces[side];
                            if surface.is_empty() { continue; }
                            let (lo, hi) = bounds(surface.iter().flatten().copied());
                            let project = pane_projection((lo + hi) * 0.5, seat);
                            let at = |p| { let q = project(p); (q.truncate() / q.z).extend(0.) };
                            let (a, b) = bounds(surface.iter().flatten().copied().map(at));
                            let (u, v) = bounds(glass.vertices.iter().map(|v| Vec3::from(v.position))
                                .filter(|p| if side == 0 { p.x < -0.2 } else { p.x > 0.2 }).map(at));
                            let gap = (u - a).truncate();
                            let other = (b - v).truncate();
                            if !(gap.min_element() > 0. && other.min_element() > 0.
                                && (gap - other).abs().max_element() < 0.003) {
                                failures.push(format!("{info}, side {side}, gaps {gap} / {other}"));
                            }
                        }
                        checked += 1;
                    }
                }
            }
            println!("checked {name}: {variants} styles");
        }
        println!("checked {checked} cabin configurations");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    #[ignore = "needs the imported PC car files in NFS5_GAME_PATH"]
    fn imported_cockpits() {
        let dir = std::path::PathBuf::from(std::env::var_os("NFS5_GAME_PATH").unwrap()).join("GameData/CarModel");
        for name in [
            "356_1", "356a", "356b", "550", "901", "914", "930", "935", "944", "964", "993", "996", "boxster", "gt1",
            "f901", "f996", "fboxster",
        ] {
            let car = CarAssets::load_in(&dir, name).unwrap();
            let style = CarModel::model_style(&car, false, Some(0), None);
            let layout = Layout::from_car(&car, &style, 2);
            if name == "356a" {
                for level in [0, 1, 2] {
                    let wing = &Layout::from_car(&car, &style, level).surfaces[0];
                    let (lo, hi) = bounds(wing.iter().flatten().copied());
                    // The stem extends down to y=0.789 and back to z=0.312.
                    assert!(hi.x - lo.x > 0.09 && lo.y > 0.82 && hi.z < 0.25, "356 A at level {level}: {lo}..{hi}");
                }
            }
            let seat = layout.eye.expect("measured eye");
            let glass = layout.mirrors(seat);
            println!(
                "{} {:?} faces, {} glass vertices",
                name,
                layout.surfaces.each_ref().map(Vec::len),
                glass.vertices.len()
            );
            assert!(layout.wheel.is_some(), "{name} steering wheel");
            assert!(!glass.indices.is_empty(), "{name} mirrors");
            assert!(
                glass.vertices.iter().flat_map(|v| v.uv).all(|u| (0.0..=1.).contains(&u)),
                "{name} rear view outside texture"
            );
        }
    }
}
