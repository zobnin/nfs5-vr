//! The Glide backend in nfs-pu-port (runtime/glide.c) accumulates adjacent
//! triangles until a state change or 8192 triangles. Here the vertices stay in
//! their arenas. Stream the indices in submission order, with the same limits.
//! Unlike Glide's screen-space vertices, both eyes still need the model matrix.
use super::*;

const DRAW_INDICES: usize = 3 * 8192;
const FRAME_INDICES: usize = 256 * 1024;

pub(super) fn local_indices(indices: &[u32]) -> Box<[u16]> {
    if indices.len() > DRAW_INDICES || indices.len() % 3 != 0 {
        return Box::default();
    }
    indices.iter().map(|&i| u16::try_from(i)).collect::<Result<_, _>>().unwrap_or_default()
}

#[derive(Clone, Copy)]
pub(super) struct Batch {
    pub(super) items: usize,
    start: u32,
    end: u32,
}

pub(super) struct Stream {
    pub(super) enabled: bool,
    pub(super) indices: Vec<u32>,
    buffer: wgpu::Buffer,
    serial: u32,
}

impl Stream {
    pub(super) fn new(device: &wgpu::Device, next_serial: &mut u32) -> Self {
        let serial = *next_serial;
        *next_serial += 1;
        Self {
            enabled: std::env::var("NFS5_BATCH").as_deref() != Ok("0"),
            indices: Vec::new(),
            buffer: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("stereo triangle batches"),
                size: (FRAME_INDICES * size_of::<u32>()) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            serial,
        }
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, st: &mut DrawState, batch: Batch, first: u32) {
        if st.ib != self.serial {
            pass.set_index_buffer(self.buffer.slice(..), wgpu::IndexFormat::Uint32);
            crate::prof::cpu_count("n set_vertex/index_buffer (items)", 1);
            st.ib = self.serial;
        }
        crate::prof::count_draw(u64::from((batch.end - batch.start) / 3));
        pass.draw_indexed(batch.start..batch.end, 0, first..first + 1);
    }
}

#[derive(PartialEq)]
struct State<'a> {
    arena: u32,
    pipeline: usize,
    material: u64,
    sky: u32,
    // Includes the model used for the right eye as well as the left MVP.
    // Compare bits, as some words carry packed light masks.
    object: &'a [u8],
}

struct Part<'a> {
    state: State<'a>,
    base: u32,
    indices: &'a [u16],
}

impl Part<'_> {
    fn append(&self, dest: &mut Vec<u32>) {
        dest.extend(self.indices.iter().map(|&i| self.base + u32::from(i)));
    }
}

// Keep singletons on their existing buffers. On overflow, leave every
// unconsumed draw in place. Never cross a two-pass material or reorder alpha.
fn collect<'a>(indices: &mut Vec<u32>, mut parts: impl Iterator<Item = Option<Part<'a>>>) -> Option<Batch> {
    let first = parts.next()??;
    let start = indices.len();
    let limit = DRAW_INDICES.min(FRAME_INDICES - start);
    let mut len = first.indices.len();
    let mut items = 1;
    while let Some(Some(p)) = parts.next() {
        len += p.indices.len();
        if len > limit || first.state != p.state {
            break;
        }
        if items == 1 {
            first.append(indices);
        }
        p.append(indices);
        items += 1;
    }
    (items > 1).then_some(Batch { items, start: start as u32, end: indices.len() as u32 })
}

impl Core {
    pub(super) fn prepare_batches(&mut self, encoder: &mut wgpu::CommandEncoder, buckets: &[Vec<u32>; 4], scratch: &mut FrameScratch) {
        let stream = &mut self.stereo.as_mut().expect("Quest mesh pass").batches;
        if !stream.enabled {
            return;
        }
        let indices = &mut stream.indices;
        indices.clear();
        for bucket in buckets {
            let mut pending = bucket.as_slice();
            while pending.len() >= 2 && indices.len() + 6 <= FRAME_INDICES {
                let batch = collect(indices, pending.iter().map(|&i| {
                    let i = i as usize;
                    let d = &scratch.draws[i];
                    let m = &self.res.meshes[d.mesh as usize];
                    if d.twice || m.batch_indices.is_empty() {
                        return None;
                    }
                    let material = &self.res.materials[(d.material >> 1) as usize];
                    let set = self.pipes.var_set[self.cache.item_var[i].0 as usize] as usize;
                    Some(Part {
                        state: State {
                            arena: m.vb_serial,
                            pipeline: d.group.index(self.pipes.multisampled) | (set << SET_SHIFT),
                            material: bind_key(material, d.material & 1 != 0),
                            sky: d.sky,
                            object: bytemuck::bytes_of(&scratch.objects[i]),
                        },
                        base: (m.vertex_offset / VERTEX_STRIDE) as u32,
                        indices: &m.batch_indices,
                    })
                }));
                if let Some(batch) = batch {
                    scratch.draws[pending[0] as usize].batch = Some(batch);
                    pending = &pending[batch.items..];
                } else {
                    pending = &pending[1..];
                }
            }
        }
        if !indices.is_empty() {
            crate::gfx::belt_write(&mut self.belt, encoder, &stream.buffer, bytemuck::cast_slice(indices));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(base: u32) -> Part<'static> {
        Part {
            state: State { arena: 1, pipeline: 2, material: 3, sky: 4, object: &[5, 6] },
            base,
            indices: &[2, 0, 1],
        }
    }

    #[test]
    fn preserves_order_and_stops_at_a_two_pass_or_dynamic_item() {
        let mut indices = vec![1, 2, 3];
        let parts = [Some(part(12)), Some(part(0)), None, Some(part(9))];
        let b = collect(&mut indices, parts.into_iter()).unwrap();
        assert_eq!((b.items, b.start, b.end), (2, 3, 9));
        assert_eq!(indices, [1, 2, 3, 14, 12, 13, 2, 0, 1]);
    }

    #[test]
    fn state_changes_keep_singletons_on_the_original_buffer() {
        for change in 0..5 {
            let mut next = part(3);
            match change {
                0 => next.state.arena += 1,
                1 => next.state.pipeline += 1,
                2 => next.state.material += 1,
                3 => next.state.sky += 1,
                _ => next.state.object = &[5, 7],
            }
            let mut indices = Vec::new();
            assert!(collect(&mut indices, [Some(part(0)), Some(next)].into_iter()).is_none());
            assert!(indices.is_empty());
        }
    }

    #[test]
    fn capacity_never_splits_or_consumes_an_extra_mesh() {
        let parts = || std::iter::repeat_with(|| Some(part(0)));
        let mut indices = Vec::new();
        let b = collect(&mut indices, parts()).unwrap();
        assert_eq!(b.items, 8192);
        indices.resize(FRAME_INDICES - 6, 0);
        assert_eq!(collect(&mut indices, parts()).unwrap().items, 2);
        assert!(collect(&mut indices, parts()).is_none());
        assert_eq!(indices.len(), FRAME_INDICES);
    }

    #[test]
    fn compact_copy_preserves_damage_seams_or_falls_back() {
        assert_eq!(&*local_indices(&[0, 1, 0]), &[0, 1, 0]);
        assert_eq!(&*local_indices(&[0, 1, 65535]), &[0, 1, 65535]);
        assert!(local_indices(&[65536, 1, 2]).is_empty());
        assert!(local_indices(&[0, 1]).is_empty());
        assert!(local_indices(&vec![0; DRAW_INDICES + 3]).is_empty());
    }
}
