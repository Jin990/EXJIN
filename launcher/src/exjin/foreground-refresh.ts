// SPDX-License-Identifier: GPL-3.0-or-later
// EXJIN-owned launcher scheduling. No engine changes or settings writes.
export interface LauncherVisibility {
  hidden: boolean
  focused: boolean
}

export function shouldPollSettings(view: LauncherVisibility, tab: string): boolean {
  return !view.hidden && view.focused && (tab === 'Settings' || tab === 'Play')
}

// Coalesce automatic refresh requests. Explicit user reloads remain independent.
export function createForegroundRefresh(task: () => Promise<void>) {
  let inFlight: Promise<void> | undefined
  return (view: LauncherVisibility): Promise<void> => {
    if (view.hidden || !view.focused) return Promise.resolve()
    if (inFlight) return inFlight
    const started = Promise.resolve().then(task)
    const tracked = started.finally(() => {
      if (inFlight === tracked) inFlight = undefined
    })
    inFlight = tracked
    return tracked
  }
}

export function settingsReadStillCurrent(
  requestedDirectory: string, currentDirectory: string,
  request: number, currentRequest: number, savingCount: number, pendingCount: number,
): boolean {
  return requestedDirectory === currentDirectory && request === currentRequest
    && savingCount === 0 && pendingCount === 0
}
