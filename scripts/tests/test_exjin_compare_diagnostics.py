import importlib.util
import unittest
from copy import deepcopy
from pathlib import Path

spec = importlib.util.spec_from_file_location("compare_diagnostics", Path(__file__).resolve().parents[1] / "exjin-compare-diagnostics.py")
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


def sample():
    return {
        "appVersion": "0.1.15",
        "hardware": {"gpuName": "GPU", "driverVersion": "1", "dedicatedVramBytes": 6000, "memory": {"ramTotalBytes": 16000}},
        "consoleProfile": "profile",
        "resolution": "1920x1080",
        "settings": {"frame_generation": "off"},
        "runtimePrefs": {"gpuTimestamps": False},
        "telemetry": {"available": True, "activeSessionId": "s", "activeBuildFingerprint": "b",
                      "recent": [{"windowId": str(i), "windowKind": "disjoint", "sessionId": "s",
                                  "buildFingerprint": "b", "startFrame": i * 300 + 1, "endFrame": (i + 1) * 300,
                                  "nativeFps": 25, "avgMs": 40, "maxMs": 55, "p99Ms": 50, "low1Fps": 20,
                                  "adapterVramUsedMb": 4990, "adapterVramBudgetMb": 5233,
                                  "ramFreeMinMb": 2200} for i in range(6)]}
    }


class TestCompare(unittest.TestCase):
    def test_pass_and_route_required(self):
        a = sample()
        self.assertEqual(mod.compare(a, deepcopy(a), True)[0], 0)
        self.assertEqual(mod.compare(a, deepcopy(a), False)[0], 2)

    def test_mismatch_and_missing_data(self):
        a, b = sample(), sample()
        b["settings"]["frame_generation"] = "2x"
        self.assertEqual(mod.compare(a, b, True)[0], 2)
        b = sample()
        del b["telemetry"]["recent"][0]["adapterVramUsedMb"]
        self.assertEqual(mod.compare(a, b, True)[0], 2)

    def test_budget_and_native_regression(self):
        a, b = sample(), sample()
        b["telemetry"]["recent"][-1].update(nativeFps=14, maxMs=145.9, adapterVramUsedMb=5269, ramFreeMinMb=573)
        status, result = mod.compare(a, b, True)
        self.assertEqual(status, 1)
        self.assertEqual(len(result["reasons"]), 4)

    def test_duplicate_or_wrong_session_not_counted(self):
        a, b = sample(), sample()
        b["telemetry"]["recent"][0]["sessionId"] = "old"
        self.assertEqual(mod.compare(a, b, True)[0], 2)


if __name__ == "__main__":
    unittest.main()
