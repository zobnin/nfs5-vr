//! Per-stereo-frame counters for an opted-in Quest recording. The game,
//! OpenXR and wgpu all run on the same thread in QuestRace. Frame zero
//! means no recording. No device waits or file access here.
use std::cell::Cell;
use std::time::Instant;

#[derive(Default, Clone, Copy, Debug)]
pub struct Frame {
    pub id: u64,
    pub xr_ns: i64,
    pub period_ns: i64,
    pub focused: bool,
    pub presented: bool,
    pub xr_wait_us: u64,
    pub acquire_us: u64,
    pub end_us: u64,
    pub submit_us: u64,
    pub pipeline_us: u64,
    pub submits: u32,
    pub draws: u32,
    pub triangles: u64,
    pub multiview: bool,
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub visible: usize,
    pub prelit: usize,
    pub mirror_px: u32,
    pub gpu: Gpu,
    pub(crate) left_eye: bool,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Gpu {
    // ID of the submission that produced these timestamps, NOT the poll.
    pub frame: u64,
    pub total_us: u64,
    pub main_us: u64,
    pub mirror_us: u64,
    pub env_us: u64,
    pub sprites_us: u64,
}

thread_local! {
    static ID: Cell<u64> = const { Cell::new(0) };
    static FRAME: Cell<Frame> = Cell::default();
}

pub fn begin(id: u64) {
    FRAME.set(Frame {
        id,
        ..Default::default()
    });
    ID.set(id);
}

pub fn finish() -> Frame {
    ID.set(0);
    FRAME.take()
}

#[inline]
pub(crate) fn id() -> u64 {
    ID.get()
}

#[inline]
pub fn change(f: impl FnOnce(&mut Frame)) {
    if id() != 0 {
        let mut data = FRAME.get();
        f(&mut data);
        FRAME.set(data);
    }
}

pub(crate) fn timer() -> Option<Instant> {
    (id() != 0).then(Instant::now)
}

pub(crate) fn first_eye() -> bool {
    id() != 0 && FRAME.get().left_eye
}

pub(crate) fn gpu(origin: u64, passes: &std::collections::BTreeMap<String, f64>, total_ms: f64) {
    if origin == 0 {
        return;
    }
    change(|f| {
        let mut g = Gpu {
            frame: origin,
            total_us: (total_ms * 1000.).round() as u64,
            ..Default::default()
        };
        for (name, ms) in passes {
            let us = (ms * 1000.).round() as u64;
            if name.contains("[env face") {
                g.env_us += us;
            } else if name.contains("[mirror/offscreen]") {
                if name.starts_with("sprites") {
                    g.sprites_us += us;
                } else {
                    g.mirror_us += us;
                }
            } else if name == "main pass" {
                g.main_us += us;
            } else if name.starts_with("sprites") {
                g.sprites_us += us;
            }
        }
        f.gpu = g;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asynchronous_timings_keep_their_own_frame_id() {
        begin(16);
        let times = [
            ("main pass", 10.0),
            ("main pass [mirror/offscreen]", 0.8),
            ("sprites [mirror/offscreen]", 0.2),
            ("main pass [env face cars]", 1.1),
            ("main pass [env face]", 0.5),
        ]
        .map(|(k, v)| (k.to_owned(), v))
        .into();
        gpu(13, &times, 12.6);
        let f = finish();
        assert_eq!((f.id, f.gpu.frame, f.gpu.total_us), (16, 13, 12600));
        assert_eq!(
            (
                f.gpu.main_us,
                f.gpu.env_us,
                f.gpu.mirror_us,
                f.gpu.sprites_us
            ),
            (10000, 1600, 800, 200)
        );
        begin(17);
        assert_eq!(finish().gpu.frame, 0);
    }
}
