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
