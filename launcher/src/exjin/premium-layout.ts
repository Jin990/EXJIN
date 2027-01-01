// SPDX-License-Identifier: GPL-3.0-or-later
// EXJIN dashboard geometry. Estimated use and actual budget share one scale.
export function memoryBudgetBar(estimated: number, budget: number, total: number): { usage: number; limit: number } {
  const nonnegative = (n: number) => Number.isFinite(n) && n > 0 ? n : 0
  const used = nonnegative(estimated)
  const available = nonnegative(budget)
  const capacity = nonnegative(total)
  const axis = Math.max(used, available, capacity)
  if (!available || !axis) return { usage: 0, limit: 0 }
  return { usage: 100 * used / axis, limit: 100 * available / axis }
}
