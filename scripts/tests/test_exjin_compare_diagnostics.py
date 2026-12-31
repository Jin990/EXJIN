import importlib.util
import unittest
from copy import deepcopy
from pathlib import Path

spec = importlib.util.spec_from_file_location("compare_diagnostics", Path(__file__).resolve().parents[1] / "exjin-compare-diagnostics.py")
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


def sample(session="baseline"):
    return {
        "appVersion": "0.1.15",
        "hardware": {"gpuName": "GPU", "driverVersion": "1", "dedicatedVramBytes": 6000, "memory": {"ramTotalBytes": 16000}},
        "consoleProfile": "profile",
        "resolution": "1920x1080",
        "settings": {"frame_generation": "off"},
        "runtimePrefs": {"gpuTimestamps": False},
        "telemetry": {"available": True, "activeSessionId": session, "activeBuildFingerprint": "b",
                      "recent": [{"windowId": str(i), "windowKind": "disjoint", "sessionId": session,
                                  "buildFingerprint": "b", "startFrame": i * 300 + 1, "endFrame": (i + 1) * 300,
                                  "fgBackend": "none", "fgMult": 1, "nativeFps": 25, "avgMs": 40, "maxMs": 55, "p99Ms": 50, "low1Fps": 20,
                                  "adapterVramUsedMb": 4990, "adapterVramBudgetMb": 5233,
                                  "ramFreeMinMb": 2200} for i in range(6)]}
    }


class TestCompare(unittest.TestCase):
    def test_pass_and_route_required(self):
        a = sample()
        self.assertEqual(mod.compare(a, sample("candidate"), True)[0], 0)
        self.assertEqual(mod.compare(a, sample("candidate"), False)[0], 2)
        self.assertEqual(mod.compare(a, deepcopy(a), True)[0], 2)

    def test_mismatch_and_missing_data(self):
        a, b = sample(), sample("candidate")
        b["settings"]["frame_generation"] = "2x"
        self.assertEqual(mod.compare(a, b, True)[0], 2)
        b = sample("candidate")
        del b["telemetry"]["recent"][0]["adapterVramUsedMb"]
        self.assertEqual(mod.compare(a, b, True)[0], 2)

    def test_budget_and_native_regression(self):
        a, b = sample(), sample("candidate")
        b["telemetry"]["recent"][-1].update(nativeFps=14, maxMs=145.9, adapterVramUsedMb=5269, ramFreeMinMb=573)
        status, result = mod.compare(a, b, True)
        self.assertEqual(status, 1)
        self.assertGreaterEqual(len(result["reasons"]), 4)

    def test_effective_fg_required_and_displayed_target_separate(self):
        a, b = sample(), sample("candidate")
        b["telemetry"]["recent"][0]["fgBackend"] = "unknown"
        self.assertEqual(mod.compare(a, b, True)[0], 2)
        b = sample("candidate")
        for capture in (a, b):
            capture["settings"].update(frame_generation="2x", frame_generator="xess")
            for window in capture["telemetry"]["recent"]:
                window.update(fgBackend="xess", fgMult=2, xefgLastEnabled=True,
                              xefgShownValidPresents=300, displayedFps=50)
        self.assertEqual(mod.compare(a, b, True)[0], 0)
        b["telemetry"]["recent"][0]["displayedFps"] = 39
        self.assertEqual(mod.compare(a, b, True)[0], 1)
        b["telemetry"]["recent"][0]["fgMult"] = 1
        self.assertEqual(mod.compare(a, b, True)[0], 2)

    def test_secondary_regressions_even_when_absolute_targets_pass(self):
        a, b = sample(), sample("candidate")
        for win in b["telemetry"]["recent"]:
            win.update(avgMs=43, p99Ms=54, maxMs=59, low1Fps=17,
                       adapterVramUsedMb=5130)
        status, result = mod.compare(a, b, True)
        self.assertEqual(status, 1)
        self.assertEqual(len(result["reasons"]), 4)
        self.assertTrue(any("1% low" in reason for reason in result["reasons"]))

    def test_invalid_or_missing_measurements_fail_closed(self):
        a = sample()
        for changes in ({"ramFreeMinMb": -1}, {"adapterVramUsedMb": -10},
                        {"p99Ms": None}, {"low1Fps": None}, {"maxMs": 20}):
            b = sample("candidate")
            b["telemetry"]["recent"][0].update(changes)
            self.assertEqual(mod.compare(a, b, True)[0], 2)

    def test_threshold_comparison_does_not_round_away_failure(self):
        a, b = sample(), sample("candidate")
        b["telemetry"]["recent"][0]["maxMs"] = 60.004
        self.assertEqual(mod.compare(a, b, True)[0], 1)

    def test_duplicate_or_wrong_session_not_counted(self):
        a, b = sample(), sample("candidate")
        b["telemetry"]["recent"][0]["sessionId"] = "old"
        self.assertEqual(mod.compare(a, b, True)[0], 2)


if __name__ == "__main__":
    unittest.main()
