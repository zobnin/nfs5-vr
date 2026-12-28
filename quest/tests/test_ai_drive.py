"""Offline tests only. No ADB commands, subprocesses, game or headset."""
import csv
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ai_drive as drive
import drive_report as report


class OptionsTest(unittest.TestCase):
    def test_live_is_real_time_and_only_preview_requests_stills(self):
        args = drive.arguments(["--backwards", "Forest", "coastal"])
        self.assertEqual(args.tracks, ["forest", "coastal"])
        for ticks in ([], [444, 448, 452]):
            launch = drive.launch_options(args, "forest", "/private/run", ticks)
            env = dict(pair.split("=", 1) for pair in launch[-1].split())
            race = launch[launch.index("args") + 1].split()
            self.assertEqual(race[:3], ["forest", "993", "--follow"])
            self.assertIn("--backwards", race)
            self.assertEqual(env["NFS_AUTOPILOT"], "ai")
            self.assertEqual(env["NFS_FE_TIME"], "42")
            self.assertEqual(env["NFS_TRAFFIC_SEED"], "42")
            self.assertEqual(env["NFS_VIEW"], "1")
            self.assertEqual(env["NFS5_AI_FORWARD"], "0" if ticks else "1")
            self.assertEqual(env["NFS5_SAVE_DIR"], "/private/run/PorscheUnleashed")
            self.assertEqual(env["XDG_DATA_HOME"], "/private/run")
            self.assertEqual(env["NFS5_RENDER_TRACE"], "0" if ticks else "1")
            self.assertEqual(env["NFS5_VR"], "0" if ticks else "1")
            self.assertEqual("NFS_SHOT_TICKS" in env, bool(ticks))
            self.assertEqual("--autotest" in race, bool(ticks))
            self.assertEqual("--record" in race, bool(ticks))

    def test_preset_uses_the_same_display_and_leaves_out_saved_enhancements(self):
        self.assertEqual(drive.profile_files(drive.arguments(["forest"])), ("enhancements.json", "quest-display.json"))
        preset = drive.arguments(["--graphics-defaults", "forest"])
        self.assertEqual(drive.profile_files(preset), ("quest-display.json",))
        for ticks in ([], [560]):
            env = drive.launch_options(preset, "forest", "/private/run", ticks)[-1]
            self.assertNotIn("NFS_ENH=", env)

    def test_track_list_and_process_filter(self):
        self.assertIn("castle", drive.arguments([]).tracks)
        self.assertEqual(len(set(drive.arguments(["all"]).tracks)), 14)
        listing = ("  PID NAME\n 1 init\n 52 io.github.nfs5vr:home\n"
                   " 53 io.github.nfs5vr:vr\n 54 io.github.nfs5vr.other\n")
        self.assertEqual(drive.game_processes(listing),
                         {"52": drive.PKG + ":home", "53": drive.PKG + ":vr"})
        with self.assertRaises(RuntimeError):
            drive.game_processes("")

    def test_partial_tail_and_replay_do_not_end_a_run(self):
        output = ("race finished place=1 n_cars=8 playback=true tick=1234\n"
                  "session,frame,tick,sprites_us\n1,72,458,0\n1,73,45")
        self.assertEqual(drive.progress(output)["frame"], "72")
        self.assertIsNone(drive.FINISH.search(output))
        self.assertEqual(drive.FINISH.search(output.replace("true", "false"))[1], "1234")


class ReportTest(unittest.TestCase):
    def test_capture_prioritizes_empty_frames_and_largest_visibility_changes(self):
        events = [dict(reason="visibility", tick=590, delta_visible=45),
                  dict(reason="visibility", tick=900, delta_visible=-540),
                  dict(reason="empty", tick=1800, delta_visible=None)]
        self.assertEqual(report.select_sites(events, 1), [events[2]])
        self.assertEqual(report.select_sites(events, 2), [events[2], events[1]])
        self.assertEqual(report.select_sites(events[:2], 1), [events[1]])

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)

    def trace(self, missing=(), view=1, no_period=()):
        keys = ("session frame end_us track car lap slice tick kph x y z view paused replay results "
                "opponents xr_ns period_ns focused presented width height msaa multiview visible "
                "draws triangles update_us scene_us render_us pipeline_us xr_wait_us dropped "
                "gpu_frame gpu_us main_us mirror_us env_us sprites_us").split()
        with (self.folder / "frames-11-0000.csv").open("w", newline="") as stream:
            writer = csv.DictWriter(stream, fieldnames=keys, restval=0)
            writer.writeheader()
            for i in range(1, 220):
                if i not in missing:
                    t = i + 2 * (i >= 180) + (i >= 65)
                    writer.writerow(dict(session=11, frame=i, end_us=t*12500, track="Forest",
                                         car="993", slice=60+i//10, tick=440+i, view=view,
                                         kph=100, opponents=7, presented=1, focused=1,
                                         xr_ns=t*12500000, period_ns=0 if i in no_period else 12500000,
                                         visible=200 if i < 39 else 95,
                                         draws=600, triangles=90000, gpu_frame=180 if i == 182 else 0,
                                         gpu_us=21800 if i == 182 else 0))

    def summary(self, finish=659, limit=2):
        return report.summarize(self.folder, "forest", "993", 7, finish, limit)

    def test_worst_hitch_and_geometry_jump_correlated_to_live_ticks(self):
        self.trace()
        s = self.summary()
        self.assertFalse(s["partial"])
        self.assertEqual(s["overall"]["missed"], 3)
        self.assertEqual(s["overall"]["gpu_samples"], 1)
        self.assertEqual(s["overall"]["gpu_p95_ms"], 21.8)
        self.assertEqual(s["overall"]["frames"], 212)
        self.assertEqual(s["grid"]["frames"], 6)
        self.assertEqual([e["tick"] for e in s["sites"]], [479, 620])
        self.assertEqual(s["sites"][1]["gpu_ms"], 21.8)
        self.assertEqual(report.screenshot_ticks(s["sites"]), [475, 479, 483, 616, 620, 624])
        self.assertTrue((self.folder / "sectors.csv").exists())
        self.assertTrue((self.folder / "events.csv").exists())

    def test_missing_rows_and_unfinished_laps(self):
        self.trace(missing={38, 178})
        s = self.summary()
        self.assertTrue(s["partial"])
        self.assertEqual(s["gaps"], 2)
        self.assertFalse(any("visibility" in e["reason"] for e in s["sites"]))
        self.trace()
        self.assertTrue(self.summary(finish=None)["partial"])
        self.assertFalse(self.summary(limit=0)["sites"])

    def test_zero_period_on_resume_does_not_invalidate_whole_race(self):
        self.trace(no_period={110, 111, 112})
        s = self.summary()
        self.assertEqual(s["gaps"], 1)
        self.assertTrue(s["partial"])
        self.assertEqual(s["overall"]["frames"], 208)
        self.assertEqual([m[2] for m in s["modes"]], [80])
        self.trace(no_period=range(1, 220))
        with self.assertRaises(ValueError):
            self.summary()

    def test_reject_wrong_camera(self):
        self.trace(view=2)
        with self.assertRaises(ValueError):
            self.summary()

    def test_unrelated_preview_not_linked(self):
        self.trace()
        s = self.summary()
        (self.folder / "positions.csv").write_text("tick,x,y,z,slice\n478,1,0,0,63\n620,99,0,0,78\n")
        report.check_positions(self.folder, s["sites"])
        md = report.markdown([dict(s, folder="01-forest", car="993", status="finished")])
        self.assertIn("view.t479.png", md)
        self.assertNotIn("view.t620.png", md)
        self.assertIn("Position mismatch", md)
