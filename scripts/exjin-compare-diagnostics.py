#!/usr/bin/env python3
"""Compare two EXJIN diagnostic exports without inventing missing measurements.

Exit 0: comparable and meets declared thresholds; 1: regression or target missed;
2: incomparable or insufficient evidence. Window statistics are not pooled frame percentiles.
"""
import argparse
import json
import math
import statistics
from pathlib import Path


def finite(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value)


def measured_windows(export):
    telemetry = export.get("telemetry", {})
    if telemetry.get("isStale") or not telemetry.get("available"):
        return []
    session = telemetry.get("activeSessionId")
    fingerprint = telemetry.get("activeBuildFingerprint")
    if not session or not fingerprint:
        return []
    accepted = []
    seen = set()
    previous_end = None
    for win in telemetry.get("recent", []):
        start, end = win.get("startFrame"), win.get("endFrame")
        if (win.get("sessionId") != session or win.get("buildFingerprint") != fingerprint
                or win.get("windowKind") != "disjoint" or win.get("startupLikely")
                or win.get("duplicateWindow") or win.get("overlappingWindow")
                or win.get("lowSampleCount") or win.get("droppedSamples", 0)
                or win.get("phase") not in (None, "gameplay")
                or not isinstance(start, int) or not isinstance(end, int) or end < start
                or win.get("windowId") is None or win.get("windowId") in seen
                or (previous_end is not None and start <= previous_end)
                or not finite(win.get("nativeFps")) or win["nativeFps"] <= 0
                or not finite(win.get("avgMs")) or win["avgMs"] <= 0):
            continue
        seen.add(win["windowId"])
        previous_end = end
        accepted.append(win)
    return accepted


def comparable_context(export):
    hardware = export.get("hardware", {})
    # Build, session and timestamp values may differ. Render configuration may not.
    return {
        "gpu": hardware.get("gpuName"),
        "driver": hardware.get("driverVersion"),
        "dedicatedVram": hardware.get("dedicatedVramBytes"),
        "ram": hardware.get("memory", {}).get("ramTotalBytes"),
        "console": export.get("consoleProfile"),
        "resolution": export.get("resolution"),
        "settings": export.get("settings"),
        "runtimePrefs": export.get("runtimePrefs"),
    }


def observed_fg_mode(export, windows):
    """Only qualify recorded backend state, not a requested launcher toggle."""
    requested = export.get("settings", {}).get("frame_generation")
    generator = export.get("settings", {}).get("frame_generator")
    if requested == "off" and windows:
        # A known inactive backend is sufficient, or explicit inactive XeSS
        # status when XeSS is the configured backend and no other one is known.
        if all(
            (w.get("xefgLastEnabled") is not True and w.get("fgBackend") in ("none", "off") and w.get("fgMult") == 1)
            or (generator == "xess" and w.get("xefgLastEnabled") is False
                and w.get("fgBackend") in (None, "", "unknown", "none", "off", "xess")
                and w.get("fgMult") in (None, 1))
            for w in windows
        ):
            return "off"
    if isinstance(requested, str) and requested in ("2x", "3x", "4x", "5x", "6x") and generator == "xess" and windows:
        expected = int(requested[0])
        if all(w.get("xefgLastEnabled") is True and w.get("fgMult") == expected
               and finite(w.get("displayedFps")) and w["displayedFps"] > w["nativeFps"]
               and (w.get("xefgShownValidPresents") or 0) > 0
               for w in windows):
            return "xess-" + requested
    return None


def report(export, windows):
    def aggregate(key, func):
        numbers = [w[key] for w in windows if finite(w.get(key))]
        return func(numbers) if numbers and len(numbers) == len(windows) else None
    return {
        "version": export.get("appVersion"),
        "windows": len(windows),
        "observed_fg_mode": observed_fg_mode(export, windows),
        "displayed_fps_lowest_window": aggregate("displayedFps", min),
        "native_fps_median": aggregate("nativeFps", statistics.median),
        "native_fps_lowest_window": aggregate("nativeFps", min),
        "mean_frame_ms_median": aggregate("avgMs", statistics.median),
        "worst_frame_ms": aggregate("maxMs", max),
        "worst_window_p99_ms": aggregate("p99Ms", max),
        "lowest_window_1pct_fps": aggregate("low1Fps", min),
        "highest_sampled_local_mib": aggregate("adapterVramUsedMb", max),
        "lowest_local_budget_mib": aggregate("adapterVramBudgetMb", min),
        "lowest_available_ram_mib": aggregate("ramFreeMinMb", min),
        "gpu_timing_incomplete_windows": sum(bool(w.get("timingIncomplete")) for w in windows),
    }


def compare(before, after, same_route, min_fps=20, max_frame_ms=60, max_vram_mib=5300):
    old, new = measured_windows(before), measured_windows(after)
    a, b = report(before, old), report(after, new)
    context_a, context_b = comparable_context(before), comparable_context(after)
    reasons = []
    if not same_route:
        reasons.append("Same route, scene and test conditions have not been confirmed.")
    if before.get("telemetry", {}).get("activeSessionId") == after.get("telemetry", {}).get("activeSessionId"):
        reasons.append("Baseline and candidate must be separate recorded sessions.")
    if a["observed_fg_mode"] is None or b["observed_fg_mode"] is None or a["observed_fg_mode"] != b["observed_fg_mode"]:
        reasons.append("Effective frame-generation mode is missing, inconsistent or unverified.")
    if not all(finite(x) and x > 0 for x in (min_fps, max_frame_ms, max_vram_mib)):
        reasons.append("Thresholds must be finite positive numbers.")
    incomplete_context = any(value is None for value in context_a.values()) or any(value is None for value in context_b.values())
    if incomplete_context:
        reasons.append("Missing hardware or settings context.")
    mismatches = [key for key in context_a if context_a[key] != context_b[key]]
    if mismatches:
        reasons.append("Context mismatch: " + ", ".join(mismatches))
    if len(old) < 6 or len(new) < 6:
        reasons.append("Fewer than six valid disjoint gameplay windows in one or both sessions.")
    required = ("native_fps_median", "native_fps_lowest_window", "mean_frame_ms_median",
                "worst_frame_ms", "worst_window_p99_ms", "lowest_window_1pct_fps",
                "highest_sampled_local_mib", "lowest_local_budget_mib", "lowest_available_ram_mib")
    if any(a[key] is None or b[key] is None for key in required):
        reasons.append("Missing required measured values.")
    for windows in (old, new):
        for w in windows:
            # Reject invalid physical measurements, rather than treating them
            # as exceptional performance. A zero 1% low can be a real stall.
            positive = ("maxMs", "p99Ms", "adapterVramBudgetMb")
            nonnegative = ("low1Fps", "adapterVramUsedMb", "ramFreeMinMb")
            if (any(not finite(w.get(k)) or w[k] <= 0 for k in positive)
                    or any(not finite(w.get(k)) or w[k] < 0 for k in nonnegative)
                    or w["maxMs"] < max(w["avgMs"], w["p99Ms"])):
                reasons.append("Invalid or missing frame-time, low-FPS or memory measurements.")
                break
        else:
            continue
        break
    if reasons:
        return 2, {"status": "incomparable", "reasons": reasons, "baseline": a, "candidate": b}
    failures = []
    if b["native_fps_lowest_window"] < min_fps:
        failures.append("At least one native FPS window average is below target.")
    if b["native_fps_median"] < a["native_fps_median"]:
        failures.append("Median native FPS regressed.")
    if b["worst_frame_ms"] > max_frame_ms:
        failures.append("Recorded maximum frame time exceeds target.")
    if b["observed_fg_mode"] != "off" and (b["displayed_fps_lowest_window"] is None or b["displayed_fps_lowest_window"] < 40):
        failures.append("Frame generation did not deliver 40 displayed FPS in every accepted window.")
    if b["highest_sampled_local_mib"] > min(max_vram_mib, b["lowest_local_budget_mib"]):
        failures.append("Sampled local VRAM exceeds the requested ceiling or minimum observed budget.")
    if b["lowest_available_ram_mib"] < 2048:
        failures.append("Available physical RAM fell below 2048 MiB.")
    # Capture-to-capture variability is expected. These secondary limits
    # are explicit engineering tolerances, not claims of statistical significance.
    for key, label, allowance in (
        ("mean_frame_ms_median", "Median mean frame time", max(1.0, a["mean_frame_ms_median"] * 0.05)),
        ("worst_window_p99_ms", "Worst window p99 frame time", max(1.0, a["worst_window_p99_ms"] * 0.05)),
        ("highest_sampled_local_mib", "Peak sampled VRAM", 128),
    ):
        if b[key] > a[key] + allowance:
            failures.append(label + " regressed beyond comparison tolerance.")
    for key, label, allowance in (
        ("lowest_window_1pct_fps", "Lowest window 1% low FPS", max(0.5, a["lowest_window_1pct_fps"] * 0.05)),
        ("lowest_available_ram_mib", "Minimum available physical RAM", 256),
    ):
        if b[key] < a[key] - allowance:
            failures.append(label + " regressed beyond comparison tolerance.")
    return int(bool(failures)), {"status": "targets_missed" if failures else "targets_met_in_capture", "reasons": failures, "baseline": a, "candidate": b}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--same-route", action="store_true", help="Confirm same route, scenes, graphics, FG and hardware conditions.")
    parser.add_argument("--min-fps", type=float, default=20)
    parser.add_argument("--max-frame-ms", type=float, default=60)
    parser.add_argument("--max-vram-mib", type=float, default=5300)
    args = parser.parse_args()
    status, result = compare(json.loads(args.baseline.read_text(encoding="utf-8")), json.loads(args.candidate.read_text(encoding="utf-8")), args.same_route, args.min_fps, args.max_frame_ms, args.max_vram_mib)
    print(json.dumps(result, indent=2))
    return status


if __name__ == "__main__":
    raise SystemExit(main())
