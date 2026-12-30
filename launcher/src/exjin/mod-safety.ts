// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.10).
// Safe local mod import validation, archive inspection, compatibility manifest
// parsing, conflict/dependency/integrity checks, and non-execution guarantees.
// No external mod catalog API or API key is required.

import type { ModList } from '../mods'

export type AllowedModExtension = '.dll' | '.asi' | '.luau' | '.zip'
export type LocalModCategory = 'native' | 'script' | 'asset' | 'weather' | 'time-control' | 'other'
export type RequiredModLoader = 'none' | 'native' | 'vise' | 'vise-luau'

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

/** Optional read-only compatibility metadata embedded inside local packages (`exjin-mod.json`). */
export interface LocalModManifest {
  schema: 'exjin.mod.manifest.v1'
  id: string
  name: string
  version: string
  author?: string
  category: LocalModCategory
  requiredLoader: RequiredModLoader
  minExjinVersion?: string
  compatibleConsoles?: string[]
  sha256?: string
  notes?: string
}

export interface ArchiveEntryCandidate {
  path: string
  uncompressedBytes: number
  compressedBytes: number
  isSymlink?: boolean
}

export interface ArchiveInspectionResult {
  safe: boolean
  entryCount: number
  totalUncompressedBytes: number
  executableEntries: string[]
  scriptEntries: string[]
  errors: string[]
  warnings: string[]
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

const MAX_ARCHIVE_ENTRIES = 512
const MAX_ARCHIVE_UNCOMPRESSED_BYTES = 256 * 1024 * 1024
const MAX_COMPRESSION_RATIO = 100
const VALID_CATEGORIES = new Set<LocalModCategory>(['native', 'script', 'asset', 'weather', 'time-control', 'other'])
const VALID_LOADERS = new Set<RequiredModLoader>(['none', 'native', 'vise', 'vise-luau'])

/**
 * Parses an optional read-only `exjin-mod.json` compatibility manifest from a local package.
 * Weather and time-control plugin categories are preserved as metadata only until
 * verified runtime APIs exist — no in-game controls are fabricated or executed.
 */
export function parseModManifest(rawJson: string): { manifest: LocalModManifest | null; errors: string[]; warnings: string[] } {
  const errors: string[] = []
  const warnings: string[] = []
  let parsed: unknown
  try {
    parsed = JSON.parse(rawJson)
  } catch {
    return { manifest: null, errors: ['Compatibility manifest JSON is malformed.'], warnings }
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
    return { manifest: null, errors: ['Compatibility manifest must be a JSON object.'], warnings }
  }
  const obj = parsed as Record<string, unknown>
  const id = typeof obj.id === 'string' ? obj.id.trim() : ''
  const name = typeof obj.name === 'string' ? obj.name.trim() : ''
  const version = typeof obj.version === 'string' ? obj.version.trim() : ''
  if (!id || !/^[a-zA-Z0-9._-]{2,64}$/.test(id)) {
    errors.push('Manifest "id" must be 2–64 alphanumeric, dot, dash, or underscore characters.')
  }
  if (!name) errors.push('Manifest "name" is required.')
  if (!version) errors.push('Manifest "version" is required.')
  const categoryRaw = typeof obj.category === 'string' ? obj.category.trim().toLowerCase() : 'other'
  const category: LocalModCategory = VALID_CATEGORIES.has(categoryRaw as LocalModCategory)
    ? (categoryRaw as LocalModCategory)
    : 'other'
  const loaderRaw = typeof obj.requiredLoader === 'string' ? obj.requiredLoader.trim().toLowerCase() : 'none'
  const requiredLoader: RequiredModLoader = VALID_LOADERS.has(loaderRaw as RequiredModLoader)
    ? (loaderRaw as RequiredModLoader)
    : 'none'
  if (category === 'weather' || category === 'time-control') {
    warnings.push(`Plugin category "${category}" is recorded as metadata only; authorized in-game controls require a verified runtime plugin interface.`)
  }
  const sha256 = typeof obj.sha256 === 'string' && SHA256_RE.test(obj.sha256.trim())
    ? obj.sha256.trim().toLowerCase()
    : undefined
  if (typeof obj.sha256 === 'string' && obj.sha256.trim() && !sha256) {
    errors.push('Manifest "sha256" must be a valid 64-character hex digest.')
  }
  if (errors.length) return { manifest: null, errors, warnings }
  return {
    manifest: {
      schema: 'exjin.mod.manifest.v1',
      id,
      name,
      version,
      author: typeof obj.author === 'string' ? obj.author.trim() : undefined,
      category,
      requiredLoader,
      minExjinVersion: typeof obj.minExjinVersion === 'string' ? obj.minExjinVersion.trim() : undefined,
      compatibleConsoles: Array.isArray(obj.compatibleConsoles)
        ? obj.compatibleConsoles.filter((c): c is string => typeof c === 'string')
        : undefined,
      sha256,
      notes: typeof obj.notes === 'string' ? obj.notes.trim() : undefined,
    },
    errors,
    warnings,
  }
}

/**
 * Inspects archive entries for path traversal, drive/root escapes, symlinks,
 * reserved Windows device names, zip-bomb ratios, and executable payloads.
 */
export function inspectArchiveEntries(entries: readonly ArchiveEntryCandidate[]): ArchiveInspectionResult {
  const errors: string[] = []
  const warnings: string[] = []
  const executableEntries: string[] = []
  const scriptEntries: string[] = []
  let totalUncompressedBytes = 0

  if (entries.length > MAX_ARCHIVE_ENTRIES) {
    errors.push(`Archive contains ${entries.length} entries (exceeds safety limit of ${MAX_ARCHIVE_ENTRIES}).`)
  }

  for (const entry of entries) {
    const raw = entry.path
    const normalized = raw.replace(/\\/g, '/')
    if (entry.isSymlink) {
      errors.push(`Archive entry "${raw}" is a symlink and is rejected.`)
      continue
    }
    if (!normalized || normalized.startsWith('/') || /^[a-zA-Z]:/.test(normalized) || /[\x00-\x1f\x7f]/.test(normalized)) {
      errors.push(`Archive entry "${raw}" escapes the target directory or contains control characters.`)
      continue
    }
    const parts = normalized.split('/').filter(Boolean)
    if (parts.some(p => p === '..' || !isSafeModFileName(p).ok)) {
      errors.push(`Archive entry "${raw}" contains unsafe path segments or a reserved Windows name.`)
      continue
    }
    const uncomp = Math.max(0, entry.uncompressedBytes || 0)
    const comp = Math.max(0, entry.compressedBytes || 0)
    totalUncompressedBytes += uncomp
    if (comp > 0 && uncomp / comp > MAX_COMPRESSION_RATIO && uncomp > 1024 * 1024) {
      errors.push(`Archive entry "${raw}" has an excessive compression ratio (${Math.round(uncomp / comp)}:1).`)
    }
    const ext = fileExtension(parts[parts.length - 1] ?? '')
    if (ext && ['.dll', '.asi', '.exe', '.bat', '.cmd', '.ps1'].includes(ext)) {
      executableEntries.push(normalized)
    } else if (ext === '.luau') {
      scriptEntries.push(normalized)
    }
  }

  if (totalUncompressedBytes > MAX_ARCHIVE_UNCOMPRESSED_BYTES) {
    errors.push(`Archive expands past the 256 MiB safety cap (${Math.round(totalUncompressedBytes / (1024 * 1024))} MiB).`)
  }
  if (executableEntries.length > 0) {
    warnings.push(`Archive contains ${executableEntries.length} executable/native file(s): ${executableEntries.slice(0, 5).join(', ')}. Inspect before enabling.`)
  }
  if (scriptEntries.length > 0) {
    warnings.push(`Archive contains ${scriptEntries.length} Luau script(s); requires VISE and vise-luau.asi.`)
  }

  return {
    safe: errors.length === 0,
    entryCount: entries.length,
    totalUncompressedBytes,
    executableEntries,
    scriptEntries,
    errors,
    warnings,
  }
}
