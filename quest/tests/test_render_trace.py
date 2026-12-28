import csv
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import render_trace


class TraceTest(unittest.TestCase):
    def test_delayed_samples_across_parts_and_variable_period(self):
        fields = ("session frame end_us track car period_ns xr_ns tick width height paused "
                  "results replay focused presented dropped gpu_frame gpu_us main_us "
                  "mirror_us env_us sprites_us").split()
        with tempfile.TemporaryDirectory() as tmp:
            paths = [Path(tmp) / f"frames-1-{i}.csv" for i in range(2)]
            for path, ids in zip(paths, ([1, 2], [3, 5, 6])):
                with path.open("w", newline="") as out:
                    writer = csv.DictWriter(out, fields, restval=0)
                    writer.writeheader()
                    for i in ids:
                        writer.writerow(dict(session=1, frame=i, end_us=15000*i, tick=i, focused=1,
                                              presented=1, period_ns=13888761-i,
                                              xr_ns=13888761*(i + (i > 1)),
                                              gpu_frame=2 if i == 3 else 0,
                                              main_us=12200 if i == 3 else 0))
                    out.write("1,7,")  # possibly unfinished last line
            [(session, frames, dropped)] = render_trace.load(paths[::-1])
            self.assertEqual((session, dropped), (1, 0))
            self.assertEqual([f["frame"] for f in frames], [2, 3, 6])
            self.assertEqual([f["miss"] for f in frames], [1, 0, 0])
            self.assertEqual(frames[0]["sample"]["main"], 12.2)
            self.assertIsNone(frames[1]["sample"])


if __name__ == "__main__":
    unittest.main()
