// A read-only, current-profile recommendation. Reuse the original VRAM
// model instead of guessing a preset from the GPU name or VRAM size alone.
import { evaluateConfigFit, trimEdits, type VramObserved } from './budget'
import { optimizationSupported, type OptimizerHardware } from './optimizer-policy'
import type { Config, Values } from './types'

export function graphicsAdvice(probe: OptimizerHardware, config: Config, values: Values, observed?: VramObserved) {
  const fit = evaluateConfigFit(probe.hardware, config, values, observed)
  const candidate = { ...config, launch: { ...config.launch } }
  const settings = { ...values }
  let result = fit
  if (optimizationSupported(probe) && fit.budget_gb > 0 && fit.verdict !== 'fits') {
    for (const action of fit.trim_actions) {
      // Do not suggest a different console or FG multiplier here. Those
      // have broader implications; keep the player's existing preferences.
      if (action.key === 'console' || action.key === 'frame_generation') continue
      const { apply } = trimEdits(candidate, settings, [action])
      const next = { ...candidate, launch: { ...candidate.launch, ...apply.launch } }
      const nextValues = { ...settings, ...apply.settings }
      const estimate = evaluateConfigFit(probe.hardware, next, nextValues, observed)
      // A compute-heavy preset can be worth changing without lowering VRAM.
      if (estimate.estimated_gb >= result.estimated_gb &&
          !(estimate.verdict === 'fits' && result.verdict !== 'fits')) continue
      Object.assign(candidate.launch, apply.launch)
      Object.assign(settings, apply.settings)
      result = estimate
      if (result.verdict === 'fits') break
    }
  }
  const changes = [
    ...Object.entries(candidate.launch).filter(([key, value]) => config.launch[key as keyof Config['launch']] !== value)
      .map(([key, after]) => ({ key, before: config.launch[key as keyof Config['launch']], after })),
    ...Object.entries(settings).filter(([key, value]) => values[key] !== value)
      .map(([key, after]) => ({ key, before: values[key] ?? 'default', after })),
  ]
  return { fit, result, changes }
}
