// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.13).
// Honest frame-pacing runtime contract registry and accessible SVG frame-time
// history renderer. Never exposes unbacked/cosmetic toggles and preserves exact
// distinction between measured, estimated, historical, incomplete, and unavailable data.

export type PacingContractStatus = 'supported' | 'unsupported'

export interface FramePacingModeContract {
  id: 'default' | 'balanced' | 'low-latency' | 'experimental-adaptive'
  modeName: string
  status: PacingContractStatus
  runtimeKey: string | null
  effectiveBehavior: string
  note: string
}

/**
 * Contract verified directly against ss-kit/EXJIN-Test integration commit 27a6a5c:
 * - `crates/larp-game/src/settings.rs`: only binary live switch `frame_pacing` (on/off/default, env `LARP_FRAME_PACING`).
 * - `crates/larp-gpu/src/exjin.rs`: `EXJIN_MODE=off|observe|experimental` gates memory reserve & read-pool trimming, NOT frame-pacing extrapolation.
 * - `crates/larp-gpu/src/exjin/cadence.rs`: `PredictionMode::ExperimentalExtrapolation` has no env/INI reader.
 */
export const FRAME_PACING_CONTRACT: readonly FramePacingModeContract[] = [
  {
    id: 'default',
    modeName: 'Default',
    status: 'supported',
    runtimeKey: 'frame_pacing = on (default)',
    effectiveBehavior: 'Live switch in settings.ini [picture] (env LARP_FRAME_PACING overrides).',
    note: 'Smooth frame pacer enabled by default; keeps frames evenly spaced when below cap.',
  },
  {
    id: 'balanced',
    modeName: 'Balanced',
    status: 'unsupported',
    runtimeKey: null,
    effectiveBehavior: 'Not wired in runtime 27a6a5c.',
    note: 'Awaiting verified MK runtime contract before exposing a selector.',
  },
  {
    id: 'low-latency',
    modeName: 'Low Latency',
    status: 'unsupported',
    runtimeKey: null,
    effectiveBehavior: 'Not wired in runtime 27a6a5c.',
    note: 'Use verified frame_pacing = off and/or NVIDIA Reflex (NVIDIA GPUs only) manually.',
  },
  {
    id: 'experimental-adaptive',
    modeName: 'Experimental Adaptive',
    status: 'unsupported',
    runtimeKey: null,
    effectiveBehavior: 'Not wired in runtime 27a6a5c (EXJIN_MODE=experimental is memory-policy only).',
    note: 'cadence.rs PredictionMode::ExperimentalExtrapolation has no user-facing env/INI reader.',
  },
]

export interface FrameTimeHistorySample {
  windowId?: string | null
  windowIndex?: number
  windowKind?: string
  nativeFps?: number | null
  avgMs?: number | null
  p50Ms?: number | null
  p95Ms?: number | null
  p99Ms?: number | null
  maxMs?: number | null
  startupLikely?: boolean
  lowSampleCount?: boolean
  duplicateWindow?: boolean
  overlappingWindow?: boolean
  timingIncomplete?: boolean
  gpuExecIncomplete?: boolean | null
  gpuExecDroppedSpans?: number | null
  droppedSamples?: number | null
}

function escapeXml(raw: string): string {
  return raw
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;')
}

function finitePos(val: number | null | undefined): number | null {
  return val != null && Number.isFinite(val) && val > 0 ? val : null
}

export function isFlaggedTelemetrySample(sample: FrameTimeHistorySample): boolean {
  return Boolean(
    sample.startupLikely
    || sample.lowSampleCount
    || sample.duplicateWindow
    || sample.overlappingWindow
    || sample.timingIncomplete
    || sample.gpuExecIncomplete
    || (sample.gpuExecDroppedSpans ?? 0) > 0
    || (sample.droppedSamples ?? 0) > 0
    || (sample.windowKind != null && !['disjoint', 'independent'].includes(sample.windowKind)),
  )
}

export interface FrameTimeChartResult {
  html: string
  renderedCount: number
  flaggedCount: number
  scaleMaxMs: number
  hasEstimatedPoints: boolean
}

/**
 * Renders a theme-aware inline SVG frame-time history chart across chronological
 * telemetry windows (oldest -> newest). Draws P50/P95/P99 bars + optional avgMs
 * polyline, clearly distinguishing flagged/incomplete windows and estimated points
 * (1000 / nativeFps when avgMs is absent).
 */
export function renderFrameTimeHistoryChart(
  recent: readonly FrameTimeHistorySample[] | null | undefined,
  isStale = false,
): FrameTimeChartResult {
  const safeList = Array.isArray(recent) ? recent.slice(-24) : []
  const points = safeList.map((sample, idx) => {
    const p50 = finitePos(sample.p50Ms)
    const p95 = finitePos(sample.p95Ms)
    const p99 = finitePos(sample.p99Ms)
    const measuredAvg = finitePos(sample.avgMs)
    const fps = finitePos(sample.nativeFps)
    const estAvg = measuredAvg == null && fps != null ? 1000 / fps : null
    const avg = measuredAvg ?? estAvg
    const peak = Math.max(p99 ?? 0, p95 ?? 0, p50 ?? 0, avg ?? 0)
    return {
      idx,
      label: sample.windowId ? `W:${sample.windowId}` : `#${sample.windowIndex ?? idx + 1}`,
      p50,
      p95,
      p99,
      avg,
      avgEstimated: estAvg != null,
      peak,
      flagged: isStale || isFlaggedTelemetrySample(sample),
    }
  }).filter(p => p.peak > 0)

  if (!points.length) {
    return {
      html: `<div class="cc-chart"><div class="cc-chart-head"><span>Frame-Time History</span><span>Unavailable</span></div><p class="cc-muted">No measured frame-time windows available yet. Enable <code>EXJIN_TELEMETRY=1</code> and launch to record history.</p></div>`,
      renderedCount: 0,
      flaggedCount: 0,
      scaleMaxMs: 0,
      hasEstimatedPoints: false,
    }
  }

  const rawMax = Math.max(...points.map(p => p.peak), 33.4)
  // Round ceiling cleanly while keeping extreme outliers capped visually with clear label.
  const scaleMaxMs = Math.min(250, Math.max(40, Math.ceil(rawMax / 10) * 10))
  const width = 460
  const height = 128
  const padL = 34
  const padR = 8
  const padT = 10
  const padB = 22
  const plotW = width - padL - padR
  const plotH = height - padT - padB
  const yFor = (ms: number) => {
    const clamped = Math.max(0, Math.min(scaleMaxMs, ms))
    return padT + plotH - (clamped / scaleMaxMs) * plotH
  }

  const guides = [16.7, 33.3, scaleMaxMs]
    .filter((v, i, arr) => v <= scaleMaxMs && arr.indexOf(v) === i)
    .map(ms => {
      const y = yFor(ms).toFixed(1)
      const label = ms === 16.7 ? '16.7' : ms === 33.3 ? '33.3' : String(Math.round(ms))
      return `<line x1="${padL}" y1="${y}" x2="${width - padR}" y2="${y}" stroke="var(--glass-border)" stroke-dasharray="${ms < scaleMaxMs ? '3 3' : ''}" stroke-width="1" />`
        + `<text x="${padL - 4}" y="${(Number(y) + 3).toFixed(1)}" text-anchor="end" fill="var(--fg-subtle)" font-size="9">${label}</text>`
    }).join('')

  const slotW = plotW / points.length
  const barW = Math.max(4, Math.min(18, slotW * 0.62))
  const bars = points.map((p, i) => {
    const cx = padL + i * slotW + slotW / 2
    const x = cx - barW / 2
    const opacity = p.flagged ? '0.48' : '0.92'
    const strokeAttr = p.flagged ? ' stroke="var(--fg-subtle)" stroke-dasharray="2 2" stroke-width="1"' : ''
    const parts: string[] = []
    if (p.p99 != null) {
      const y = yFor(p.p99)
      parts.push(`<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${barW.toFixed(1)}" height="${Math.max(1, padT + plotH - y).toFixed(1)}" rx="1.5" fill="var(--danger)" fill-opacity="${opacity}"${strokeAttr} />`)
    }
    if (p.p95 != null) {
      const y = yFor(p.p95)
      parts.push(`<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${barW.toFixed(1)}" height="${Math.max(1, padT + plotH - y).toFixed(1)}" rx="1.5" fill="var(--warn)" fill-opacity="${opacity}" />`)
    }
    if (p.p50 != null) {
      const y = yFor(p.p50)
      parts.push(`<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${barW.toFixed(1)}" height="${Math.max(1, padT + plotH - y).toFixed(1)}" rx="1.5" fill="var(--ok)" fill-opacity="${opacity}" />`)
    }
    const title = escapeXml(
      `${p.label}${p.flagged ? ' [flagged/historical]' : ''} — avg: ${p.avg != null ? `${p.avg.toFixed(1)} ms${p.avgEstimated ? ' (est)' : ''}` : 'n/a'}, p50: ${p.p50 != null ? `${p.p50.toFixed(1)} ms` : 'n/a'}, p95: ${p.p95 != null ? `${p.p95.toFixed(1)} ms` : 'n/a'}, p99: ${p.p99 != null ? `${p.p99.toFixed(1)} ms` : 'n/a'}`,
    )
    const showXLabel = points.length <= 8 || i === 0 || i === points.length - 1
    const xLabel = showXLabel
      ? `<text x="${cx.toFixed(1)}" y="${height - 5}" text-anchor="middle" fill="var(--fg-subtle)" font-size="8.5">${escapeXml(p.label.slice(0, 8))}</text>`
      : ''
    return `<g><title>${title}</title>${parts.join('')}${xLabel}</g>`
  }).join('')

  const avgPts = points
    .map((p, i) => (p.avg != null ? { x: padL + i * slotW + slotW / 2, y: yFor(p.avg), est: p.avgEstimated } : null))
    .filter((v): v is { x: number; y: number; est: boolean } => v != null)
  const hasEstimatedPoints = avgPts.some(p => p.est)
  const avgLine = avgPts.length >= 2
    ? `<polyline fill="none" stroke="var(--accent)" stroke-width="1.6"${hasEstimatedPoints ? ' stroke-dasharray="4 2"' : ''} points="${avgPts.map(p => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(' ')}" />`
    : ''
  const avgDots = avgPts
    .map(p => `<circle cx="${p.x.toFixed(1)}" cy="${p.y.toFixed(1)}" r="2" fill="var(--accent)" />`)
    .join('')

  const flaggedCount = points.filter(p => p.flagged).length
  const clippedNote = rawMax > scaleMaxMs ? ` · capped at ${scaleMaxMs} ms (peak ${rawMax.toFixed(0)} ms)` : ''
  const aria = escapeXml(`Frame-time history across ${points.length} window(s); ${flaggedCount} flagged or historical; scale 0 to ${scaleMaxMs} milliseconds`)

  const html = `
    <div class="cc-chart">
      <div class="cc-chart-head">
        <span>Frame-Time History (${points.length} window${points.length === 1 ? '' : 's'}, ms)</span>
        <span>${isStale ? 'Historical / stale' : `${points.length - flaggedCount} reproducible · ${flaggedCount} flagged`}${clippedNote}</span>
      </div>
      <svg class="cc-chart-svg" viewBox="0 0 ${width} ${height}" role="img" aria-label="${aria}">
        <title>${aria}</title>
        ${guides}
        ${bars}
        ${avgLine}
        ${avgDots}
      </svg>
      <div class="cc-chart-legend">
        <span><i class="cc-chart-swatch p50"></i>P50</span>
        <span><i class="cc-chart-swatch p95"></i>P95</span>
        <span><i class="cc-chart-swatch p99"></i>P99</span>
        <span><i class="cc-chart-swatch avg"></i>Avg${hasEstimatedPoints ? ' (dashed = est. from native FPS)' : ''}</span>
        ${flaggedCount > 0 ? '<span><i class="cc-chart-swatch flagged"></i>Flagged / Historical</span>' : ''}
      </div>
    </div>`

  return {
    html,
    renderedCount: points.length,
    flaggedCount,
    scaleMaxMs,
    hasEstimatedPoints,
  }
}
