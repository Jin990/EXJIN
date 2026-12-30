// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.10).
// Cache Manager: classifies shader, pipeline, streaming, and temporary caches,
// totals disk usage, and builds safe selective cleanup plans. Never deletes
// compatible caches automatically and blocks cleanup while the game or shader
// preparation is running.

export type CacheCategory = 'shader-cache' | 'pipeline-cache' | 'streaming-cache' | 'temporary' | 'unknown'
export type CacheProtection = 'protected' | 'rebuildable' | 'temporary'

export interface CacheBucket {
  id: string
  label: string
  category: CacheCategory
  path: string
  bytes: number
  fileCount: number
  compatibleWithCurrentBuild: boolean
  protection: CacheProtection
  description: string
}

export interface CacheSummary {
  totalBytes: number
  shaderBytes: number
  pipelineBytes: number
  streamingBytes: number
  temporaryBytes: number
  protectedBytes: number
  reclaimableTemporaryBytes: number
  buckets: CacheBucket[]
}

export interface CleanupPlan {
  allowed: boolean
  blockedReason?: string
  selectedIds: string[]
  reclaimBytes: number
  skippedProtectedIds: string[]
  requiresConfirmation: true
  automaticDeletion: false
  warnings: string[]
}

export function classifyCacheEntry(fileNameOrRelPath: string, compatible = true): {
  category: CacheCategory
  protection: CacheProtection
} {
  const lower = fileNameOrRelPath.toLowerCase().replace(/\\/g, '/')
  if (lower.includes('tmp') || lower.includes('temp') || lower.endsWith('.part') || lower.endsWith('.partial') || lower.endsWith('.lock')) {
    return { category: 'temporary', protection: 'temporary' }
  }
  if (lower.includes('pipeline') || lower.endsWith('.pso') || lower.includes('dxbc') || lower.includes('dxil-cache')) {
    return { category: 'pipeline-cache', protection: compatible ? 'protected' : 'rebuildable' }
  }
  if (lower.includes('shader') || lower.endsWith('.shcache') || lower.endsWith('.spv')) {
    return { category: 'shader-cache', protection: compatible ? 'protected' : 'rebuildable' }
  }
  if (lower.includes('stream') || lower.includes('texture-cache') || lower.includes('texcache')) {
    return { category: 'streaming-cache', protection: compatible ? 'protected' : 'rebuildable' }
  }
  return { category: 'unknown', protection: 'protected' }
}

export function summarizeCaches(buckets: readonly CacheBucket[]): CacheSummary {
  let shaderBytes = 0
  let pipelineBytes = 0
  let streamingBytes = 0
  let temporaryBytes = 0
  let protectedBytes = 0
  let reclaimableTemporaryBytes = 0

  for (const bucket of buckets) {
    const bytes = Math.max(0, bucket.bytes)
    if (bucket.category === 'shader-cache') shaderBytes += bytes
    else if (bucket.category === 'pipeline-cache') pipelineBytes += bytes
    else if (bucket.category === 'streaming-cache') streamingBytes += bytes
    else if (bucket.category === 'temporary') {
      temporaryBytes += bytes
      reclaimableTemporaryBytes += bytes
    }
    if (bucket.protection === 'protected') protectedBytes += bytes
  }

  const totalBytes = buckets.reduce((sum, b) => sum + Math.max(0, b.bytes), 0)
  return {
    totalBytes,
    shaderBytes,
    pipelineBytes,
    streamingBytes,
    temporaryBytes,
    protectedBytes,
    reclaimableTemporaryBytes,
    buckets: [...buckets],
  }
}

export function planSelectiveCleanup(
  buckets: readonly CacheBucket[],
  requestedIds: readonly string[],
  context: {
    gameRunning: boolean
    shaderPrepRunning: boolean
    updateInstalling: boolean
    userConfirmed: boolean
    allowCompatibleCacheDelete?: boolean
  },
): CleanupPlan {
  const warnings: string[] = []
  if (context.gameRunning) {
    return {
      allowed: false,
      blockedReason: 'Stop the game before cleaning any cache files.',
      selectedIds: [],
      reclaimBytes: 0,
      skippedProtectedIds: [],
      requiresConfirmation: true,
      automaticDeletion: false,
      warnings,
    }
  }
  if (context.shaderPrepRunning) {
    return {
      allowed: false,
      blockedReason: 'Wait for shader preparation to finish before cleaning caches.',
      selectedIds: [],
      reclaimBytes: 0,
      skippedProtectedIds: [],
      requiresConfirmation: true,
      automaticDeletion: false,
      warnings,
    }
  }
  if (context.updateInstalling) {
    return {
      allowed: false,
      blockedReason: 'Wait for the active update to finish before cleaning caches.',
      selectedIds: [],
      reclaimBytes: 0,
      skippedProtectedIds: [],
      requiresConfirmation: true,
      automaticDeletion: false,
      warnings,
    }
  }

  const wanted = new Set(requestedIds)
  const selectedIds: string[] = []
  const skippedProtectedIds: string[] = []
  let reclaimBytes = 0

  for (const bucket of buckets) {
    if (!wanted.has(bucket.id)) continue
    const isProtected = bucket.protection === 'protected' && bucket.compatibleWithCurrentBuild
    if (isProtected && !context.allowCompatibleCacheDelete) {
      skippedProtectedIds.push(bucket.id)
      warnings.push(`Kept compatible cache "${bucket.label}" — compatible caches are never deleted unless explicitly unlocked.`)
      continue
    }
    if (isProtected && context.allowCompatibleCacheDelete) {
      warnings.push(`Deleting "${bucket.label}" will require rebuilding shaders/pipelines on next launch.`)
    }
    selectedIds.push(bucket.id)
    reclaimBytes += Math.max(0, bucket.bytes)
  }

  if (!context.userConfirmed) {
    return {
      allowed: false,
      blockedReason: 'Explicit user confirmation is required before deleting cache files.',
      selectedIds,
      reclaimBytes,
      skippedProtectedIds,
      requiresConfirmation: true,
      automaticDeletion: false,
      warnings,
    }
  }

  return {
    allowed: selectedIds.length > 0,
    blockedReason: selectedIds.length === 0 ? 'No eligible cache buckets selected for cleanup.' : undefined,
    selectedIds,
    reclaimBytes,
    skippedProtectedIds,
    requiresConfirmation: true,
    automaticDeletion: false,
    warnings,
  }
}

export function formatCacheSize(bytes: number): string {
  const safe = Math.max(0, bytes)
  if (safe < 1024) return `${safe} B`
  if (safe < 1024 ** 2) return `${(safe / 1024).toFixed(1)} KB`
  if (safe < 1024 ** 3) return `${(safe / 1024 ** 2).toFixed(1)} MB`
  return `${(safe / 1024 ** 3).toFixed(2)} GB`
}

export type CacheHealthStatus = 'healthy' | 'attention' | 'rebuild-available' | 'empty'

export interface CacheHealthReport {
  status: CacheHealthStatus
  compatibleBytes: number
  incompatibleBytes: number
  unknownBytes: number
  temporaryBytes: number
  reclaimableSafeBytes: number
  headline: string
  explanations: string[]
}

export function assessCacheHealth(
  buckets: ReadonlyArray<{
    category: string
    bytes: number
    protection: string
    compatibility?: string
    compatibleWithCurrentBuild?: boolean
  }>,
  skippedLinks = 0,
): CacheHealthReport {
  let compatibleBytes = 0
  let incompatibleBytes = 0
  let unknownBytes = 0
  let temporaryBytes = 0
  let reclaimableSafeBytes = 0
  let totalBytes = 0

  for (const b of buckets) {
    const bytes = Math.max(0, b.bytes || 0)
    totalBytes += bytes
    if (b.category === 'temporary' || b.protection === 'temporary') {
      temporaryBytes += bytes
      reclaimableSafeBytes += bytes
      continue
    }
    const state = b.compatibility ?? (b.compatibleWithCurrentBuild ? 'compatible' : 'unknown')
    if (state === 'compatible') {
      compatibleBytes += bytes
    } else if (state === 'incompatible') {
      incompatibleBytes += bytes
      reclaimableSafeBytes += bytes
    } else {
      unknownBytes += bytes
    }
  }

  const explanations: string[] = []
  if (compatibleBytes > 0) {
    explanations.push(`Compatible shader/pipeline caches (${formatCacheSize(compatibleBytes)}) are reused across updates and protected from accidental cleanup.`)
  }
  if (unknownBytes > 0) {
    explanations.push(`${formatCacheSize(unknownBytes)} has no verified compatibility metadata and stays protected by default to avoid unnecessary rebuilds.`)
  }
  if (incompatibleBytes > 0) {
    explanations.push(`${formatCacheSize(incompatibleBytes)} is marked incompatible by cache metadata and can be selectively removed.`)
  }
  if (temporaryBytes > 0) {
    explanations.push(`${formatCacheSize(temporaryBytes)} of temporary/partial files can be safely removed once the game and shader prep stop.`)
  }
  if (skippedLinks > 0) {
    explanations.push(`${skippedLinks} symlink/reparse entry(s) were skipped for security and never scanned or deleted.`)
  }

  let status: CacheHealthStatus = 'healthy'
  let headline = 'Valid caches are protected and ready for reuse.'
  if (totalBytes === 0 && skippedLinks === 0) {
    status = 'empty'
    headline = 'No cache files found yet — caches will build during preparation or gameplay.'
  } else if (skippedLinks > 0 || incompatibleBytes > 0) {
    status = 'attention'
    headline = incompatibleBytes > 0
      ? 'Incompatible entries detected — review before selective cleanup.'
      : 'Skipped symlink/reparse entries inside cache folder.'
  } else if (temporaryBytes > 0) {
    status = 'rebuild-available'
    headline = 'Compatible caches intact; temporary leftovers can be cleaned selectively.'
  }

  return {
    status,
    compatibleBytes,
    incompatibleBytes,
    unknownBytes,
    temporaryBytes,
    reclaimableSafeBytes,
    headline,
    explanations,
  }
}

