// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.10).
// Safe local mod import validation, conflict/dependency/integrity checks,
// non-execution guarantee, and read-only PortWatch descriptor adapter
// (no unverified external PortWatch API calls are performed).

import type { ModList } from '../mods'

export type AllowedModExtension = '.dll' | '.asi' | '.luau' | '.zip'

export interface LocalImportCandidate {
  fileName: string
  sizeBytes: number
  isSymlinkOrReparse?: boolean
  sha256?: string
  expectedSha256?: string
  sourceOrigin: 'local-file' | 'untrusted-download'
}

export interface ModImportValidation {
  allowed: boolean
  extension: string | null
  autoExecuteAllowed: false
  requiresExplicitConsent: true
  errors: string[]
  warnings: string[]
}

export interface ModHealthIssue {
  severity: 'error' | 'warn' | 'info'
  code:
    | 'file-conflict'
    | 'shadowed-duplicate'
    | 'missing-vise-luau'
    | 'vise-disabled'
    | 'native-mods-disabled'
    | 'integrity-mismatch'
    | 'folder-warning'
  target: string
  diagnostic: string
}

export interface ModHealthReport {
  enabledCount: number
  disabledCount: number
  conflictCount: number
  shadowedCount: number
  issues: ModHealthIssue[]
}

/** Read-only adapter shape for future verified PortWatch metadata integration. */
export interface PortWatchDescriptor {
  id: string
  displayName: string
  version: string
  verifiedSource: false
  downloadUrl: null
  notes: string
}

export interface PortWatchIntegrationStatus {
  available: false
  reason: string
  descriptors: PortWatchDescriptor[]
}

const MAX_MOD_IMPORT_BYTES = 128 * 1024 * 1024
const ALLOWED_EXTENSIONS: readonly AllowedModExtension[] = ['.dll', '.asi', '.luau', '.zip']
const RESERVED_WINDOWS_NAMES = new Set([
  'CON', 'PRN', 'AUX', 'NUL', 'CONIN$', 'CONOUT$',
  'COM1', 'COM2', 'COM3', 'COM4', 'COM5', 'COM6', 'COM7', 'COM8', 'COM9',
  'LPT1', 'LPT2', 'LPT3', 'LPT4', 'LPT5', 'LPT6', 'LPT7', 'LPT8', 'LPT9',
])
const SHA256_RE = /^[a-f0-9]{64}$/i

export function isSafeModFileName(raw: string): { ok: boolean; reason?: string } {
  const name = raw.trim()
  if (!name) return { ok: false, reason: 'Mod file name is empty.' }
  if (name !== raw) return { ok: false, reason: 'Mod file name cannot have leading or trailing whitespace.' }
  if (name.includes('..') || /[\\/:*?"<>|]/.test(name)) {
    return { ok: false, reason: 'Mod file name contains path traversal or forbidden characters.' }
  }
  if (/[\x00-\x1f\x7f]/.test(name)) {
    return { ok: false, reason: 'Mod file name contains control characters.' }
  }
  if (name.endsWith('.') || name.endsWith(' ')) {
    return { ok: false, reason: 'Mod file name cannot end with a dot or space on Windows.' }
  }
  const stem = name.split('.')[0].toUpperCase()
  if (RESERVED_WINDOWS_NAMES.has(stem)) {
    return { ok: false, reason: `Mod file name uses reserved Windows device name "${stem}".` }
  }
  return { ok: true }
}

function fileExtension(fileName: string): string | null {
  const idx = fileName.lastIndexOf('.')
  if (idx <= 0 || idx === fileName.length - 1) return null
  return fileName.slice(idx).toLowerCase()
}

export function validateLocalModImport(
  candidate: LocalImportCandidate,
  existingNames: readonly string[] = [],
  userConfirmed = false,
): ModImportValidation {
  const errors: string[] = []
  const warnings: string[] = []

  const nameCheck = isSafeModFileName(candidate.fileName)
  if (!nameCheck.ok) errors.push(nameCheck.reason!)

  const ext = fileExtension(candidate.fileName)
  if (!ext || !ALLOWED_EXTENSIONS.includes(ext as AllowedModExtension)) {
    errors.push(`Unsupported mod file type (${ext ?? 'none'}). Allowed: ${ALLOWED_EXTENSIONS.join(', ')}.`)
  }
  if (candidate.isSymlinkOrReparse) {
    errors.push('Symlinks, junctions, and reparse points are rejected for security.')
  }
  if (candidate.sizeBytes <= 0) {
    errors.push('Mod file is empty.')
  } else if (candidate.sizeBytes > MAX_MOD_IMPORT_BYTES) {
    errors.push('Mod file exceeds the 128 MiB local import safety cap.')
  }
  if (candidate.sourceOrigin === 'untrusted-download') {
    errors.push('Untrusted downloads are never imported or executed automatically. Verify the source and import locally.')
  }
  if (candidate.expectedSha256) {
    const exp = candidate.expectedSha256.trim().toLowerCase()
    const act = (candidate.sha256 ?? '').trim().toLowerCase()
    if (!SHA256_RE.test(exp) || !SHA256_RE.test(act)) {
      errors.push('Expected or computed SHA-256 integrity hash is malformed.')
    } else if (exp !== act) {
      errors.push('SHA-256 integrity check failed — file contents do not match the expected hash.')
    }
  } else if (ext === '.dll' || ext === '.asi') {
    warnings.push('Native binary mods (.dll/.asi) run with full game permissions. Only import files you trust.')
  }
  if (ext === '.zip') {
    warnings.push('Archive must be inspected and extracted manually before enabling native binaries.')
  }
  const lower = candidate.fileName.toLowerCase()
  if (existingNames.some(name => name.toLowerCase() === lower)) {
    warnings.push(`A mod named "${candidate.fileName}" already exists; importing would create a duplicate or conflict.`)
  }
  if (!userConfirmed) {
    errors.push('Explicit user confirmation is required before importing a mod.')
  }

  return {
    allowed: errors.length === 0,
    extension: ext,
    autoExecuteAllowed: false,
    requiresExplicitConsent: true,
    errors,
    warnings,
  }
}

export function analyzeModHealth(
  list: ModList | undefined,
  nativeDisabled: boolean,
  integrityMismatches: readonly string[] = [],
): ModHealthReport {
  if (!list) {
    return { enabledCount: 0, disabledCount: 0, conflictCount: 0, shadowedCount: 0, issues: [] }
  }
  const issues: ModHealthIssue[] = []
  let enabledCount = 0
  let disabledCount = 0
  let conflictCount = 0
  let shadowedCount = 0

  if (nativeDisabled || list.noMods) {
    issues.push({
      severity: 'info',
      code: 'native-mods-disabled',
      target: 'native',
      diagnostic: list.noMods
        ? 'Native mods are turned off by LARP_NO_MODS=1.'
        : 'Native mods are currently turned off in launcher settings.',
    })
  }
  for (const warning of list.warnings) {
    issues.push({ severity: 'warn', code: 'folder-warning', target: warning, diagnostic: warning })
  }
  for (const mod of list.mods) {
    if (mod.enabled) enabledCount++
    else disabledCount++
    if (mod.conflict) {
      conflictCount++
      issues.push({
        severity: 'error',
        code: 'file-conflict',
        target: mod.path,
        diagnostic: `"${mod.name}" has both enabled and disabled copies on disk.`,
      })
    }
    if (mod.shadowed) {
      shadowedCount++
      issues.push({
        severity: 'warn',
        code: 'shadowed-duplicate',
        target: mod.path,
        diagnostic: `"${mod.name}" is shadowed by a higher-priority folder copy.`,
      })
    }
  }
  if (list.vise) {
    if (!list.vise.enabled && (list.vise.plugins.some(p => p.enabled) || list.vise.scripts.some(s => s.enabled))) {
      issues.push({
        severity: 'warn',
        code: 'vise-disabled',
        target: 'VISE',
        diagnostic: 'VISE loader is disabled, so enabled plugins and scripts will not load.',
      })
    }
    const hasLuau = list.vise.plugins.some(p => p.enabled && p.name.toLowerCase() === 'vise-luau.asi')
    if (list.vise.enabled && list.vise.scripts.some(s => s.enabled) && !hasLuau) {
      issues.push({
        severity: 'warn',
        code: 'missing-vise-luau',
        target: 'vise-luau.asi',
        diagnostic: 'Enabled VISE scripts require vise-luau.asi to be enabled.',
      })
    }
  }
  for (const badPath of integrityMismatches) {
    issues.push({
      severity: 'error',
      code: 'integrity-mismatch',
      target: badPath,
      diagnostic: `Integrity hash mismatch detected for "${badPath}".`,
    })
  }

  return { enabledCount, disabledCount, conflictCount, shadowedCount, issues }
}

/**
 * PortWatch integration status: no verified public API contract is bundled in
 * this repository, so EXJIN intentionally refuses to guess or call unverified
 * endpoints. This returns a safe, read-only status descriptor.
 */
export function getPortWatchStatus(): PortWatchIntegrationStatus {
  return {
    available: false,
    reason: 'PortWatch integration is awaiting a verified, documented API specification. Use local import or trusted GitHub/Forgejo repository links.',
    descriptors: [],
  }
}
