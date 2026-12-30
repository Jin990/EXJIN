// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.10).
// Independent benchmark & diagnostics report analyzer for lawful, authorized
// workloads. Separates native rendered FPS from generated/displayed FPS,
// computes percentiles and long stalls, compares EXJIN versions, and sanitizes
// exported reports for privacy.

export interface BenchmarkMetadata {
  exjinVersion: string
  workload: string
  authorized: boolean
  gpu: string
  driver: string
  resolution: string
  consoleProfile: string
  upscaler: string
  upscalerMode: string
  frameGenMultiplier: number // 1 = off, 2 = 2x, 3 = 3x, 4 = 4x
  frameGenProvider?: string
  vramPeakMb?: number
  vramBudgetMb?: number
  ramPeakMb?: number
  cpuAvgPct?: number
  recordedAtIso?: string
  notes?: string
  startupContaminated?: boolean
  duplicateWindows?: number
  overlappingWindows?: number
  windowMode?: 'independent' | 'rolling' | 'unknown'
  excludeWarmupSamples?: number
}

export interface FrameTimeStats {
  samples: number
  meanMs: number
  medianMs: number
  p95Ms: number
  p99Ms: number
  maxMs: number
  nativeAvgFps: number
  /** Estimated total displayed FPS (`nativeAvgFps * frameGenMultiplier`), NOT measured. */
  estimatedDisplayedAvgFps: number
  /** @deprecated Legacy alias for estimatedDisplayedAvgFps; never measured generated-only FPS. */
  generatedAvgFps: number
  onePercentLowFps: number
  pointOnePercentLowFps: number
  stallsOver33Ms: number
  stallsOver50Ms: number
  stallsOver100Ms: number
}

export interface BenchmarkReport {
  schema: 'exjin.bench.v1'
  meta: BenchmarkMetadata
  stats: FrameTimeStats
}

export interface BenchmarkComparison {
  comparable: boolean
  confounders: string[]
  deltaNativeFps: number | null
  deltaOnePercentLowFps: number | null
  deltaP99Ms: number | null
  deltaVramPeakMb: number | null
  summary: 'improved' | 'regressed' | 'mixed' | 'flat' | 'inconclusive'
}

export function filterReproducibleFrameTimes(
  nativeFrameTimesMs: number[],
  excludeWarmupSamples = 0,
): { kept: number[]; excludedWarmup: number; excludedInvalid: number } {
  const safe = Array.isArray(nativeFrameTimesMs) ? nativeFrameTimesMs : []
  const valid = safe.filter(v => Number.isFinite(v) && v > 0 && v < 60_000)
  const excludedInvalid = safe.length - valid.length
  const drop = Math.max(0, Math.min(valid.length, Math.floor(excludeWarmupSamples)))
  return {
    kept: valid.slice(drop),
    excludedWarmup: drop,
    excludedInvalid,
  }
}

function normalizeFgMultiplier(value: number | undefined): number {
  const n = Math.round(Number(value))
  if (!Number.isFinite(n) || n <= 1) return 1
  return Math.min(4, n)
}

function percentile(sorted: number[], p: number): number {
  if (!sorted.length) return 0
  const idx = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1))
  return sorted[idx]
}

export function computeFrameTimeStats(
  nativeFrameTimesMs: number[],
  frameGenMultiplier = 1,
): FrameTimeStats {
  const safe = Array.isArray(nativeFrameTimesMs) ? nativeFrameTimesMs : []
  const valid = safe.filter(v => Number.isFinite(v) && v > 0 && v < 60_000)
  if (!valid.length) {
    return {
      samples: 0, meanMs: 0, medianMs: 0, p95Ms: 0, p99Ms: 0, maxMs: 0,
      nativeAvgFps: 0, estimatedDisplayedAvgFps: 0, generatedAvgFps: 0,
      onePercentLowFps: 0, pointOnePercentLowFps: 0,
      stallsOver33Ms: 0, stallsOver50Ms: 0, stallsOver100Ms: 0,
    }
  }
  const sorted = [...valid].sort((a, b) => a - b)
  const totalMs = valid.reduce((sum, v) => sum + v, 0)
  const meanMs = totalMs / valid.length
  const mult = normalizeFgMultiplier(frameGenMultiplier)
  const p99 = percentile(sorted, 99)
  const p999 = percentile(sorted, 99.9)
  const round2 = (n: number) => Number(n.toFixed(2))
  const round1 = (n: number) => Number(n.toFixed(1))
  const estimatedDisplayed = round1((1000 / meanMs) * mult)

  return {
    samples: valid.length,
    meanMs: round2(meanMs),
    medianMs: round2(percentile(sorted, 50)),
    p95Ms: round2(percentile(sorted, 95)),
    p99Ms: round2(p99),
    maxMs: round2(sorted[sorted.length - 1]),
    nativeAvgFps: round1(1000 / meanMs),
    estimatedDisplayedAvgFps: estimatedDisplayed,
    generatedAvgFps: estimatedDisplayed,
    onePercentLowFps: round1(p99 > 0 ? 1000 / p99 : 0),
    pointOnePercentLowFps: round1(p999 > 0 ? 1000 / p999 : 0),
    stallsOver33Ms: valid.filter(v => v > 33.33).length,
    stallsOver50Ms: valid.filter(v => v > 50).length,
    stallsOver100Ms: valid.filter(v => v > 100).length,
  }
}

export function createBenchmarkReport(
  meta: BenchmarkMetadata,
  nativeFrameTimesMs: number[],
): BenchmarkReport {
  if (!meta.authorized) {
    throw new Error('Benchmark report rejected: workload must be explicitly marked as lawful and authorized.')
  }
  const filtered = filterReproducibleFrameTimes(nativeFrameTimesMs, meta.excludeWarmupSamples ?? 0)
  return {
    schema: 'exjin.bench.v1',
    meta: { ...meta },
    stats: computeFrameTimeStats(filtered.kept, meta.frameGenMultiplier),
  }
}

export function compareBenchmarkReports(
  baseline: BenchmarkReport,
  candidate: BenchmarkReport,
): BenchmarkComparison {
  const confounders: string[] = []
  if (baseline.stats.samples <= 0) confounders.push('Baseline has no valid frame samples')
  if (candidate.stats.samples <= 0) confounders.push('Candidate has no valid frame samples')
  if (baseline.meta.gpu !== candidate.meta.gpu) confounders.push('GPU differs')
  if (baseline.meta.driver !== candidate.meta.driver) confounders.push('Driver differs')
  if (baseline.meta.resolution !== candidate.meta.resolution) confounders.push('Resolution differs')
  if (baseline.meta.consoleProfile !== candidate.meta.consoleProfile) confounders.push('Console profile differs')
  if (baseline.meta.workload !== candidate.meta.workload) confounders.push('Workload differs')
  if (baseline.meta.upscaler !== candidate.meta.upscaler || baseline.meta.upscalerMode !== candidate.meta.upscalerMode) {
    confounders.push('Upscaler differs')
  }
  const baseFg = normalizeFgMultiplier(baseline.meta.frameGenMultiplier)
  const candFg = normalizeFgMultiplier(candidate.meta.frameGenMultiplier)
  if (baseFg !== candFg) {
    const label = (m: number) => (m <= 1 ? 'Off' : `${m}x`)
    confounders.push(`Frame Generation differs (${label(baseFg)} vs ${label(candFg)})`)
  }
  if ((baseline.meta.frameGenProvider ?? '').toLowerCase() !== (candidate.meta.frameGenProvider ?? '').toLowerCase()) {
    confounders.push('Frame Generation provider differs')
  }
  if (baseline.meta.startupContaminated || candidate.meta.startupContaminated) {
    confounders.push('Startup/menu contamination flagged')
  }
  if ((baseline.meta.duplicateWindows ?? 0) > 0 || (candidate.meta.duplicateWindows ?? 0) > 0) {
    confounders.push('Duplicate telemetry windows flagged')
  }
  if ((baseline.meta.overlappingWindows ?? 0) > 0 || (candidate.meta.overlappingWindows ?? 0) > 0) {
    confounders.push('Overlapping telemetry windows flagged')
  }
  if (baseline.meta.windowMode === 'rolling' || candidate.meta.windowMode === 'rolling') {
    confounders.push('Rolling telemetry windows may overlap across samples')
  }
  if ((baseline.stats.samples > 0 && baseline.stats.samples < 60) || (candidate.stats.samples > 0 && candidate.stats.samples < 60)) {
    confounders.push('Low sample count (<60 frames)')
  }

  const hasSamples = baseline.stats.samples > 0 && candidate.stats.samples > 0
  const round1 = (n: number) => Number(n.toFixed(1))
  const round2 = (n: number) => Number(n.toFixed(2))
  const deltaNativeFps = hasSamples ? round1(candidate.stats.nativeAvgFps - baseline.stats.nativeAvgFps) : null
  const deltaOnePercentLowFps = hasSamples ? round1(candidate.stats.onePercentLowFps - baseline.stats.onePercentLowFps) : null
  const deltaP99Ms = hasSamples ? round2(candidate.stats.p99Ms - baseline.stats.p99Ms) : null
  const deltaVramPeakMb = baseline.meta.vramPeakMb != null && candidate.meta.vramPeakMb != null
    ? Math.round(candidate.meta.vramPeakMb - baseline.meta.vramPeakMb)
    : null

  const comparable = confounders.length === 0
  let summary: BenchmarkComparison['summary'] = 'inconclusive'
  if (comparable && deltaNativeFps != null && deltaOnePercentLowFps != null) {
    const fpsUp = deltaNativeFps > 1.0 && deltaOnePercentLowFps >= 0
    const fpsDown = deltaNativeFps < -1.0 || deltaOnePercentLowFps < -1.0
    summary = fpsUp && !fpsDown ? 'improved'
      : fpsDown && !fpsUp ? 'regressed'
        : fpsUp && fpsDown ? 'mixed'
          : 'flat'
  }

  return {
    comparable,
    confounders,
    deltaNativeFps,
    deltaOnePercentLowFps,
    deltaP99Ms,
    deltaVramPeakMb,
    summary,
  }
}

export function sanitizeReportText(input: string): string {
  return input
    // Windows user paths
    .replace(/([A-Za-z]:\\Users\\)[^\\/\s"']+/gi, '$1<USER>')
    // Linux/macOS home paths
    .replace(/(\/(?:home|Users)\/)[^\\/\s"']+/g, '$1<USER>')
    // Bearer / GitHub / generic tokens
    .replace(/\b(gh[pousr]_[A-Za-z0-9_]{20,})\b/g, '<REDACTED_TOKEN>')
    .replace(/(Bearer\s+)[A-Za-z0-9._\-]{12,}/gi, '$1<REDACTED_TOKEN>')
    // Emails
    .replace(/\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b/g, '<EMAIL>')
    // Hostname / user assignments
    .replace(/((?:hostname|computername|username)\s*[:=]\s*)[^\s,;]+/gi, '$1<REDACTED>')
}

export function sanitizeBenchmarkReport(report: BenchmarkReport): BenchmarkReport {
  return {
    schema: report.schema,
    meta: {
      ...report.meta,
      notes: report.meta.notes ? sanitizeReportText(report.meta.notes) : undefined,
      workload: sanitizeReportText(report.meta.workload),
      gpu: sanitizeReportText(report.meta.gpu),
    },
    stats: { ...report.stats },
  }
}

export function formatBenchmarkMarkdown(report: BenchmarkReport): string {
  const clean = sanitizeBenchmarkReport(report)
  const { meta, stats } = clean
  return [
    `# EXJIN Benchmark Report (${meta.exjinVersion})`,
    '',
    `- Workload: ${meta.workload}`,
    `- GPU / Driver: ${meta.gpu} (${meta.driver})`,
    `- Output / Profile: ${meta.resolution} · ${meta.consoleProfile} · ${meta.upscaler} ${meta.upscalerMode}`,
    `- Frame Generation: ${meta.frameGenMultiplier > 1 ? `${meta.frameGenMultiplier}x` : 'Off'}`,
    '',
    '| Metric | Value |',
    '|---|---|',
    `| Native avg FPS | ${stats.nativeAvgFps} |`,
    `| Estimated displayed avg FPS (not measured) | ${stats.generatedAvgFps} |`,
    `| 1% low FPS (native) | ${stats.onePercentLowFps} |`,
    `| 0.1% low FPS (native) | ${stats.pointOnePercentLowFps} |`,
    `| Frame time (mean / p50 / p95 / p99 / max) | ${stats.meanMs} / ${stats.medianMs} / ${stats.p95Ms} / ${stats.p99Ms} / ${stats.maxMs} ms |`,
    `| Long stalls (>33 / >50 / >100 ms) | ${stats.stallsOver33Ms} / ${stats.stallsOver50Ms} / ${stats.stallsOver100Ms} |`,
    ...(meta.vramPeakMb != null ? [`| VRAM peak / budget | ${meta.vramPeakMb} MiB / ${meta.vramBudgetMb ?? '—'} MiB |`] : []),
    ...(meta.ramPeakMb != null ? [`| RAM peak | ${meta.ramPeakMb} MiB |`] : []),
    ...(meta.cpuAvgPct != null ? [`| CPU avg | ${meta.cpuAvgPct}% |`] : []),
  ].join('\n')
}
