//! Local recording for Quest race diagnostics. Arm before starting the
//! process with render-trace.enabled in the private data directory.
use crate::App;
use nfs_renderer::quest_trace as gpu;
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    sync::{
        mpsc::{self, Receiver, SyncSender, TrySendError},
        OnceLock,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const LIMIT: u64 = 8 * 1024 * 1024;
const KEEP: usize = 4;
const HEADER: &str = "session,frame,end_us,track,car,lap,slice,tick,steps,kph,x,y,z,view,paused,replay,results,opponents,traffic,police,xr_ns,period_ns,focused,presented,width,height,msaa,multiview,items,visible,prelit,sprites,draws,triangles,submits,mirror_px,redraw_us,xr_wait_us,update_us,scene_us,mirror_cpu_us,env_cpu_us,render_us,acquire_us,end_xr_us,submit_us,pipeline_us,dropped,gpu_frame,gpu_us,main_us,mirror_us,env_us,sprites_us";
static RECORDER: OnceLock<Option<Recorder>> = OnceLock::new();

struct Recorder {
    start: Instant,
    next: AtomicU64,
    dropped: AtomicU64,
    queue: SyncSender<Row>,
}

impl Recorder {
    fn start() -> Option<Self> {
        let root = nfs_assets::platform::data_dir();
        let armed = std::env::var("NFS5_RENDER_TRACE").map_or_else(
            |_| root.join("render-trace.enabled").is_file(),
            |v| v == "1",
        );
        if !armed || !nfs_renderer::quest_active() {
            return None;
        }
        let path = root.join("render-traces");
        let (queue, receiver) = mpsc::sync_channel(512);
        let session = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_micros();
        if let Err(e) = std::thread::Builder::new()
            .name("render-trace".into())
            .spawn(move || {
                if let Err(e) = writer(&path, session, receiver) {
                    tracing::warn!("Quest render recording stopped: {e}");
                }
            })
        {
            tracing::warn!("Cannot start Quest render recording: {e}");
            return None;
        }
        tracing::info!(session = %session, timestamps = nfs_renderer::timestamps_supported(), "Quest race recording armed");
        Some(Self {
            start: Instant::now(),
            next: AtomicU64::new(1),
            dropped: AtomicU64::new(0),
            queue,
        })
    }
}

pub(crate) struct Recording {
    recorder: &'static Recorder,
    start: Instant,
    phases: [u64; 5],
    mark: Instant,
}

impl Recording {
    pub(crate) fn begin(app: &App) -> Option<Self> {
        let recorder = RECORDER.get_or_init(Recorder::start).as_ref()?;
        // A pause menu or an unattended automatic replay must not evict the drive.
        if app.paused || app.results.is_some() || app.playback_running() || app.vehicle.is_none() {
            return None;
        }
        let start = Instant::now();
        gpu::begin(recorder.next.fetch_add(1, Relaxed));
        Some(Self {
            recorder,
            start,
            phases: [0; 5],
            mark: start,
        })
    }

    pub(crate) fn after_poll(&mut self) {
        self.mark = Instant::now();
    }

    pub(crate) fn mark(&mut self, stage: usize) {
        let now = Instant::now();
        self.phases[stage] = (now - self.mark).as_micros() as u64;
        self.mark = now;
    }

    pub(crate) fn finish(self, app: &App, steps: u32) {
        let perf = gpu::finish();
        let Some(vehicle) = app.vehicle.as_ref() else {
            return;
        };
        if perf.width == 0 || (perf.xr_ns != 0 && !perf.focused) {
            return;
        } // suspended, no stereo submission
        let now = Instant::now();
        let row = Row {
            perf,
            elapsed: (now - self.recorder.start).as_micros() as u64,
            redraw: (now - self.start).as_micros() as u64,
            phases: self.phases,
            track: app.track.name.clone(),
            car: app.car.model.clone(),
            lap: app.race.as_ref().map_or(0, |r| r.laps),
            slice: app.race.as_ref().map_or(-1, |r| r.slice as i64),
            tick: app.tick,
            steps,
            speed: vehicle.speed() * 3.6,
            pos: vehicle.position.to_array(),
            view: app.camera_view() as u32,
            paused: app.paused,
            replay: app.playback_running(),
            results: app.results.is_some(),
            opponents: app.road.opponents.len(),
            traffic: app
                .road
                .traffic
                .as_ref()
                .map_or(0, |t| t.cars.iter().filter(|c| c.active).count()),
            police: app
                .road
                .police
                .as_ref()
                .map_or(0, |p| p.cars.iter().filter(|c| c.active).count()),
            items: app.scene.items.len(),
            sprites: app.scene.sprites.len(),
            dropped: self.recorder.dropped.load(Relaxed),
        };
        if let Err(TrySendError::Full(_)) = self.recorder.queue.try_send(row) {
            self.recorder.dropped.fetch_add(1, Relaxed);
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // Early exits from the event handler must not time the next menu frame.
        gpu::finish();
    }
}

#[derive(Default)]
struct Row {
    perf: gpu::Frame,
    elapsed: u64,
    redraw: u64,
    phases: [u64; 5],
    track: String,
    car: String,
    lap: u32,
    slice: i64,
    tick: u64,
    steps: u32,
    speed: f32,
    pos: [f32; 3],
    view: u32,
    paused: bool,
    replay: bool,
    results: bool,
    opponents: usize,
    traffic: usize,
    police: usize,
    items: usize,
    sprites: usize,
    dropped: u64,
}

impl Row {
    fn write(&self, out: &mut impl Write, session: u128) -> io::Result<()> {
        let f = self.perf;
        let g = f.gpu;
        let [x, y, z] = self.pos;
        let [update, scene, mirror, env, render] = self.phases;
        let name = |s: &str| s.replace([',', '\r', '\n', '"'], "_");
        write!(
            out,
            "{session},{},{},{},{},{},{},{},{},{:.1},{x:.2},{y:.2},{z:.2},{},{},{},{},{},{},{},",
            f.id,
            self.elapsed,
            name(&self.track),
            name(&self.car),
            self.lap,
            self.slice,
            self.tick,
            self.steps,
            self.speed,
            self.view,
            self.paused as u8,
            self.replay as u8,
            self.results as u8,
            self.opponents,
            self.traffic,
            self.police
        )?;
        write!(
            out,
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},",
            f.xr_ns,
            f.period_ns,
            f.focused as u8,
            f.presented as u8,
            f.width,
            f.height,
            f.samples,
            f.multiview as u8,
            self.items,
            f.visible,
            f.prelit,
            self.sprites,
            f.draws,
            f.triangles,
            f.submits,
            f.mirror_px
        )?;
        writeln!(
            out,
            "{},{},{update},{scene},{mirror},{env},{render},{},{},{},{},{},{},{},{},{},{},{}",
            self.redraw,
            f.xr_wait_us,
            f.acquire_us,
            f.end_us,
            f.submit_us,
            f.pipeline_us,
            self.dropped,
            g.frame,
            g.total_us,
            g.main_us,
            g.mirror_us,
            g.env_us,
            g.sprites_us
        )
    }
}

// Bound both the queue and disk usage. Only rotate numbered files created
// by this recorder. Keep recording after game restarts in the same folder.
fn open_part(dir: &Path, session: u128, part: u32) -> io::Result<BufWriter<File>> {
    fs::create_dir_all(dir)?;
    let mut files = fs::read_dir(dir)?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let stem = path
                .file_name()?
                .to_str()?
                .strip_prefix("frames-")?
                .strip_suffix(".csv")?;
            let (s, n) = stem.split_once('-')?;
            Some(((s.parse::<u128>().ok()?, n.parse::<u32>().ok()?), path))
        })
        .collect::<Vec<_>>();
    files.sort_by_key(|p| p.0);
    let file = File::create_new(dir.join(format!("frames-{session}-{part:04}.csv")))?;
    for (_, old) in files.iter().take(files.len().saturating_sub(KEEP - 1)) {
        fs::remove_file(old)?;
    }
    let mut out = BufWriter::with_capacity(64 * 1024, file);
    writeln!(out, "{HEADER}")?;
    Ok(out)
}

fn writer(dir: &Path, session: u128, receiver: Receiver<Row>) -> io::Result<()> {
    let mut file = None;
    let mut part = 0;
    let mut last_flush = Instant::now();
    let interval = Duration::from_millis(500);
    loop {
        match receiver.recv_timeout(interval) {
            Ok(row) => {
                if file.is_none() {
                    file = Some(open_part(dir, session, part)?);
                    part += 1;
                }
                row.write(file.as_mut().unwrap(), session)?;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(mut out) = file {
                    out.flush()?;
                }
                return Ok(());
            }
        }
        if last_flush.elapsed() >= interval {
            if let Some(out) = &mut file {
                out.flush()?;
                if out.get_ref().metadata()?.len() >= LIMIT {
                    file = None;
                }
            }
            last_flush = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn race_csv_flushes_and_correlates_late_gpu_samples() {
        let dir = std::env::temp_dir().join(format!(
            "quest-trace-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let (tx, rx) = mpsc::sync_channel(4);
        let row = Row {
            track: "abc,def".to_string(),
            car: "964".to_string(),
            elapsed: 567,
            phases: [1, 2, 3, 4, 5],
            ..Row::default()
        };
        let mut row = row;
        row.perf.id = 9;
        row.perf.gpu.frame = 7;
        row.perf.gpu.main_us = 12567;
        tx.send(row).unwrap();
        drop(tx);
        writer(&dir, 1234, rx).unwrap();
        let path = dir.join("frames-1234-0000.csv");
        let data = fs::read_to_string(&path).unwrap();
        let mut lines = data.lines();
        let header = lines.next().unwrap();
        let values = lines.next().unwrap();
        assert_eq!(header.split(',').count(), values.split(',').count());
        let fields: std::collections::HashMap<_, _> =
            header.split(',').zip(values.split(',')).collect();
        assert_eq!(
            (fields["frame"], fields["gpu_frame"], fields["main_us"]),
            ("9", "7", "12567")
        );
        assert_eq!(
            (fields["track"], fields["scene_us"], fields["render_us"]),
            ("abc_def", "2", "5")
        );
        let unrelated = dir.join("keep.csv");
        fs::write(&unrelated, "test").unwrap();
        for i in 1..=KEEP {
            open_part(&dir, 1234, i as u32).unwrap();
        }
        assert!(!path.exists());
        assert!(unrelated.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), KEEP + 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
