//! Seat the 356's cockpit decals on the selected dashboard at mesh upload.
//! CRP coordinates are in metres, with +Z pointing back towards the driver.
use super::*;
use nfs_assets::car::CarStyle;
use nfs_formats::crp::{tags, Article};

const CLEARANCE: f32 = 0.0005;
const NEEDLE_GAP: f32 = 0.001;

#[derive(Clone, Copy)]
struct Mount {
    centre: Vec3,
    normal: Vec3,
    dial: bool,
}

impl Mount {
    fn project(self, p: Vec3) -> Vec3 {
        // Keep the artwork's X/Y footprint including the pivot.
        p + Vec3::Z * (self.normal.dot(self.centre - p) / self.normal.z)
    }
}

#[derive(Default)]
pub(super) struct Mounts(Vec<Mount>);

// The two triangles of a CRP quad are expanded to six separate vertices.
fn corners(pair: &[Vertex], local: Mat4) -> Option<[Vec3; 4]> {
    let p = |i: usize| local.transform_point3(Vec3::from(pair[i].position));
    if !p(0).abs_diff_eq(p(3), 0.00001) || !p(2).abs_diff_eq(p(4), 0.00001) {
        return None;
    }
    Some([p(0), p(1), p(2), p(5)])
}

// Find the backing face at this XY, rejecting edge-on trim and distant panels.
fn support(triangles: &[[Vec3; 3]], point: Vec3) -> Option<Mount> {
    triangles
        .iter()
        .filter_map(|&[a, b, c]| {
            let (u, v, w) = (b - a, c - a, point - a);
            let n = u.cross(v).try_normalize()?;
            if n.z.abs() < 0.8 {
                return None;
            }
            let det = u.truncate().perp_dot(v.truncate());
            let s = w.truncate().perp_dot(v.truncate()) / det;
            let t = u.truncate().perp_dot(w.truncate()) / det;
            if s < -0.0001 || t < -0.0001 || s + t > 1.0001 {
                return None;
            }
            let gap = n.dot(w) / n.z;
            if !(-0.002..=0.025).contains(&gap) {
                return None;
            }
            Some(Mount { centre: point - Vec3::Z * gap, normal: n * n.z.signum(), dial: false })
        })
        .min_by(|a, b| (point.z - a.centre.z).abs().total_cmp(&(point.z - b.centre.z).abs()))
}

fn mount(triangles: &[[Vec3; 3]], quad: [Vec3; 4], dial: bool) -> Option<Mount> {
    let centre = quad.iter().sum::<Vec3>() * 0.25;
    let mut face = support(triangles, centre)?;
    // Small telltales share DecalInterior with the radio, pedals and mirror.
    // Keep those independent surfaces exactly as authored.
    if !dial && quad.iter().any(|p| p.distance(centre) > 0.019) {
        return None;
    }
    // Each face spans several dashboard triangles. In the A/B the panel
    // bends under the rim, so a plane fitted only at the centre cuts off
    // part of the dial. Measure the backing at the rim and on both axes.
    let x = (quad[0] - quad[1]) * 0.5;
    let y = (quad[1] - quad[2]) * 0.5;
    let edge = |v| support(triangles, centre + v).map(|m| m.centre);
    if let (Some(r), Some(l), Some(t), Some(b)) = (edge(x), edge(-x), edge(y), edge(-y))
        && let Some(n) = (r - l).cross(t - b).try_normalize()
        && n.z > 0.8
    {
        face.normal = n;
    }
    let rim = (0..16).map(|i| {
        let (s, c) = (i as f32 * std::f32::consts::TAU / 16.).sin_cos();
        centre + x * c + y * s
    });
    let lift = rim
        .chain(quad)
        .filter_map(|p| {
            let delta = support(triangles, p)?.centre.z - face.project(p).z;
            (delta < 0.012).then_some(delta)
        })
        .fold(0., f32::max);
    face.centre.z += lift + CLEARANCE;
    face.dial = dial;
    Some(face)
}

impl Mounts {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn read(car: &CarAssets, style: &CarStyle, articles: &[Article]) -> Self {
        // The 356, A and B have warped quads and floating warning lights.
        // Leave other clusters (including the overlapping 996 dials) alone.
        if !matches!(car.model.to_ascii_lowercase().as_str(), "356_1" | "356a" | "356b") {
            return Self::default();
        }
        let mut triangles = Vec::new();
        let mut decals = Vec::new();
        for a in articles {
            let Some(entry) = a.level(tags::NAME) else { continue };
            let Ok(name) = car.crp.entry_string(&car.crp_data, entry) else { continue };
            let panel = matches!(name.as_str(), "Dash" | "Dash1" | "ShinyDash");
            let dial = name.starts_with("DecalGauge");
            if !panel && !dial && !name.starts_with("DecalInterior") {
                continue;
            }
            let Ok(g) = car.crp.article_geometry(&car.crp_data, a) else { continue };
            let Some(base) = &g.base else { continue };
            if !style.article_enabled(base.tag[0], base.tag[1]) {
                continue;
            }
            let local = g.transforms.iter().find(|(l, _)| *l == 1).map_or(Mat4::IDENTITY, |t| Mat4::from_cols_array(&t.1));
            for part in nfs_assets::mesh::car_article_meshes(&g, 1, &mut 0) {
                let vertices = &part.mesh.vertices;
                if panel {
                    triangles.extend(
                        vertices
                            .chunks_exact(3)
                            .map(|t| std::array::from_fn(|i| local.transform_point3(Vec3::from(t[i].position)))),
                    );
                } else {
                    decals.extend(vertices.chunks_exact(6).filter_map(|q| Some((corners(q, local)?, dial))));
                }
            }
        }
        Self(decals.into_iter().filter_map(|(q, dial)| mount(&triangles, q, dial)).collect())
    }

    fn nearest(&self, p: Vec3, dial: bool) -> Option<Mount> {
        self.0
            .iter()
            .copied()
            .find(|m| m.dial == dial && m.centre.truncate().distance(p.truncate()) < 0.004 && (m.centre.z - p.z).abs() < 0.03)
    }

    pub(super) fn fit(&self, name: &str, channel: u8, mesh: &mut MeshData, local: Mat4) -> Mat4 {
        let dial = name.starts_with("DecalGauge");
        if dial || name.starts_with("DecalInterior") {
            let inverse = local.inverse();
            for pair in mesh.vertices.chunks_exact_mut(6) {
                let Some(q) = corners(pair, local) else { continue };
                let Some(m) = self.nearest(q.iter().sum::<Vec3>() * 0.25, dial) else { continue };
                for v in pair {
                    let p = local.transform_point3(Vec3::from(v.position));
                    v.position = inverse.transform_point3(m.project(p)).into();
                }
            }
        } else if matches!(channel, 11 | 12) && name.starts_with("Needle") {
            let pivot = local.w_axis.truncate();
            if let Some(m) = self.nearest(pivot, true) {
                // Channel 11/12 rotates around local Z. Align that axis too so
                // the needle stays clear at every RPM and speed.
                let tilt = glam::Quat::from_rotation_arc(local.z_axis.truncate().normalize(), m.normal);
                let mut frame = Mat4::from_quat(tilt) * local;
                frame.w_axis = (m.project(pivot) + Vec3::Z * NEEDLE_GAP).extend(1.);
                for v in &mut mesh.vertices {
                    v.position[2] = 0.;
                }
                return frame;
            }
        }
        local
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telltale_follows_the_panel_but_other_decals_stay_put() {
        let panel = [[Vec3::new(-0.2, -0.2, 0.02), Vec3::new(0.2, -0.2, 0.02), Vec3::new(0., 0.2, -0.02)]];
        let quad = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(x, y)| Vec3::new(x * 0.01, y * 0.01, 0.020));
        let m = mount(&panel, quad, false).unwrap();
        for p in quad {
            let v = m.project(p);
            assert!((v.z + v.y * 0.1 - CLEARANCE).abs() < 1e-6);
        }
        assert!(mount(&panel, quad.map(|p| p + Vec3::Z), false).is_none());
        assert!(mount(&panel, quad.map(|p| p * Vec3::new(4., 4., 1.)), false).is_none());
    }

    #[test]
    fn raised_rim_clears_the_dial_even_where_its_corners_are_flat() {
        let p = |x, y, z| Vec3::new(x, y, z);
        let panel = [
            [p(-0.1, -0.1, 0.), p(0.1, -0.1, 0.), p(0., 0.1, 0.)],
            [p(-0.003, 0.008, 0.002), p(0.003, 0.008, 0.002), p(0., 0.012, 0.002)],
        ];
        let q = [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)].map(|(x, y)| p(x * 0.01, y * 0.01, 0.01));
        let m = mount(&panel, q, true).unwrap();
        assert!(m.project(p(0., 0.01, 0.)).z >= 0.0024);
    }

    #[test]
    #[ignore = "needs the imported PC car files in NFS5_GAME_PATH"]
    fn imported_356_instruments() {
        let dir = std::path::PathBuf::from(std::env::var_os("NFS5_GAME_PATH").unwrap()).join("GameData/CarModel");
        for (name, count) in [("356_1", 2), ("356a", 12), ("356b", 13)] {
            let mut car = CarAssets::load_in(&dir, name).unwrap();
            let articles = car.crp.articles(&car.crp_data).unwrap();
            for i in 0..count {
                car.style_index = i;
                let style = CarModel::model_style(&car, false, Some(0), None);
                let mounts = Mounts::read(&car, &style, &articles);
                let dials = mounts.0.iter().filter(|m| m.dial).count();
                assert!(matches!(dials, 3 | 6), "{name} style {i}: {dials} dials");
                let mut central = 0;
                let mut needles = 0;
                for a in &articles {
                    let Some(entry) = a.level(tags::NAME) else { continue };
                    let part = car.crp.entry_string(&car.crp_data, entry).unwrap();
                    if !part.starts_with("Needle") && !part.starts_with("DecalGauge") && part != "DecalInterior" {
                        continue;
                    }
                    let g = car.crp.article_geometry(&car.crp_data, a).unwrap();
                    let base = g.base.as_ref().unwrap();
                    if !style.article_enabled(base.tag[0], base.tag[1]) {
                        continue;
                    }
                    let local = g.transforms.iter().find(|(l, _)| *l == 1).map_or(Mat4::IDENTITY, |t| Mat4::from_cols_array(&t.1));
                    for mut mm in nfs_assets::mesh::car_article_meshes(&g, 1, &mut 0) {
                        let frame = mounts.fit(&part, base.rot_channel, &mut mm.mesh, local);
                        if part == "DecalInterior" {
                            if name == "356_1" {
                                for pair in mm.mesh.vertices.chunks_exact(6) {
                                    let Some(q) = corners(pair, frame) else { continue };
                                    let c = q.iter().sum::<Vec3>() * 0.25;
                                    if (0.25..0.31).contains(&c.x) && c.y > 0.8 {
                                        central += 1;
                                        assert!((-0.350..-0.344).contains(&c.z), "{c:?}");
                                    }
                                }
                            }
                            continue;
                        }
                        if part.starts_with("DecalGauge") {
                            for pair in mm.mesh.vertices.chunks_exact(6) {
                                let [a, b, c, d] = corners(pair, frame).unwrap();
                                assert!((b - a).cross(c - a).normalize().dot(d - a).abs() < 1e-6);
                            }
                            continue;
                        }
                        needles += 1;
                        let m = mounts.nearest(local.w_axis.truncate(), true).unwrap_or_else(|| panic!("{name} style {i} {part}"));
                        for deg in (0..360).step_by(15) {
                            let tr = frame * Mat4::from_rotation_z((deg as f32).to_radians());
                            for v in &mm.mesh.vertices {
                                let p = tr.transform_point3(Vec3::from(v.position));
                                assert!((p.z - m.project(p).z - NEEDLE_GAP).abs() < 1e-6);
                            }
                        }
                    }
                }
                assert_eq!(needles, 2, "{name} style {i}");
                if name == "356_1" {
                    assert_eq!(central, 3);
                }
            }
        }
    }
}
