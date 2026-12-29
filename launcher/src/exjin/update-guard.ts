// SPDX-License-Identifier: GPL-3.0-or-later
// Original EXJIN module (Antigravity_FK, v0.1.10).
// Secure Update Manager policy & state machine: enforces official release
// sources (Jin990/EXJIN over HTTPS), validates CDN redirects, SHA-256 checksums,
// package identity, optional beta channel opt-in, provenance/attestation URLs,
// explicit rollback targets, and interrupted-download / failed-install recovery
// without deleting user settings, saves, or compatible caches.

import type { UpdateInfo, UpdateProgress } from '../types'

export type UpdateChannel = 'stable' | 'beta'
export type UpdateOutcomeStage =
  | 'idle'
  | 'checking'
  | 'downloading'
  | 'verifying'
  | 'installing'
  | 'restarting'
  | 'succeeded'
  | 'interrupted'
  | 'failed'
  | 'rolled-back'

export interface OfficialReleasePolicy {
  readonly repository: 'Jin990/EXJIN'
  readonly apiOrigin: 'https://api.github.com'
  readonly webOrigin: 'https://github.com'
  readonly allowedAssetCdnHosts: readonly string[]
  readonly expectedAssetName: 'exjin-win64.zip'
  readonly expectedChecksumsName: 'SHA256SUMS.txt'
  readonly minSupportedVersion: '0.1.5'
  readonly maxAssetBytes: number
  readonly maxRedirectHops: number
}

export const OFFICIAL_RELEASE_POLICY: OfficialReleasePolicy = {
  repository: 'Jin990/EXJIN',
  apiOrigin: 'https://api.github.com',
  webOrigin: 'https://github.com',
  allowedAssetCdnHosts: [
    'release-assets.githubusercontent.com',
    'objects.githubusercontent.com',
  ],
  expectedAssetName: 'exjin-win64.zip',
  expectedChecksumsName: 'SHA256SUMS.txt',
  minSupportedVersion: '0.1.5',
  maxAssetBytes: 256 * 1024 * 1024,
  maxRedirectHops: 3,
}

export interface ChecksumVerification {
  ok: boolean
  reason?: string
  expectedHash?: string
  actualHash?: string
}

export interface ProvenanceCheck {
  present: boolean
  valid: boolean
  reason: string
  attestationUrl?: string
}

export interface UpdateVerificationReport {
  allowed: boolean
  channel: UpdateChannel
  isPrerelease: boolean
  reasons: string[]
  preservedPaths: readonly string[]
  provenance: ProvenanceCheck
}

export interface UpdateSessionState {
  stage: UpdateOutcomeStage
  channel: UpdateChannel
  targetVersion: string | null
  previousVersion: string
  bytesReceived: number
  bytesTotal: number | null
  checksumVerified: boolean
  canRetry: boolean
  canRollback: boolean
  preservedUserData: true
  errorMessage: string | null
  history: UpdateOutcomeStage[]
}

export const PRESERVED_USER_DATA_PATHS: readonly string[] = [
  'settings.ini',
  'launcher-config.json',
  'profiles/',
  'saves/',
  'shaders/cache/',
  'pipeline_cache/',
  'mods/',
]

const SHA256_RE = /^[a-f0-9]{64}$/i
const STABLE_VERSION_RE = /^v?(\d+)\.(\d+)\.(\d+)$/
const BETA_VERSION_RE = /^v?(\d+)\.(\d+)\.(\d+)-(alpha|beta|rc)\.(\d+)$/i

function parseHttpsUrl(raw: string | null | undefined): URL | null {
  if (!raw || typeof raw !== 'string') return null
  try {
    const url = new URL(raw)
    if (url.protocol !== 'https:' || url.username || url.password || url.port) return null
    return url
  } catch {
    return null
  }
}

export function isOfficialReleasePageUrl(raw: string | null | undefined): boolean {
  const url = parseHttpsUrl(raw)
  if (!url) return false
  if (`${url.protocol}//${url.host}` !== OFFICIAL_RELEASE_POLICY.webOrigin) return false
  const prefix = `/${OFFICIAL_RELEASE_POLICY.repository}/releases`
  return url.pathname === prefix || url.pathname.startsWith(`${prefix}/`)
}

export function isOfficialAssetDownloadUrl(raw: string | null | undefined, expectedName?: string): boolean {
  const url = parseHttpsUrl(raw)
  if (!url) return false
  if (`${url.protocol}//${url.host}` !== OFFICIAL_RELEASE_POLICY.webOrigin) return false
  const prefix = `/${OFFICIAL_RELEASE_POLICY.repository}/releases/download/`
  if (!url.pathname.startsWith(prefix)) return false
  const rest = url.pathname.slice(prefix.length).split('/')
  if (rest.length !== 2 || !rest[0] || !rest[1]) return false
  if (expectedName && rest[1] !== expectedName) return false
  return true
}

export function isAllowedAssetRedirect(raw: string | null | undefined, hopCount: number): boolean {
  if (!Number.isInteger(hopCount) || hopCount < 0 || hopCount > OFFICIAL_RELEASE_POLICY.maxRedirectHops) {
    return false
  }
  const url = parseHttpsUrl(raw)
  if (!url) return false
  return OFFICIAL_RELEASE_POLICY.allowedAssetCdnHosts.includes(url.hostname)
}

export function parseChannelVersion(raw: string): {
  valid: boolean
  isPrerelease: boolean
  major: number
  minor: number
  patch: number
  preTag?: string
  preNum?: number
} {
  const trimmed = raw.trim()
  const stable = STABLE_VERSION_RE.exec(trimmed)
  if (stable) {
    return {
      valid: true,
      isPrerelease: false,
      major: Number(stable[1]),
      minor: Number(stable[2]),
      patch: Number(stable[3]),
    }
  }
  const beta = BETA_VERSION_RE.exec(trimmed)
  if (beta) {
    return {
      valid: true,
      isPrerelease: true,
      major: Number(beta[1]),
      minor: Number(beta[2]),
      patch: Number(beta[3]),
      preTag: beta[4].toLowerCase(),
      preNum: Number(beta[5]),
    }
  }
  return { valid: false, isPrerelease: false, major: 0, minor: 0, patch: 0 }
}

export function meetsMinVersion(raw: string, min = OFFICIAL_RELEASE_POLICY.minSupportedVersion): boolean {
  const a = parseChannelVersion(raw)
  const b = parseChannelVersion(min)
  if (!a.valid || !b.valid) return false
  if (a.major !== b.major) return a.major > b.major
  if (a.minor !== b.minor) return a.minor > b.minor
  if (a.patch !== b.patch) return a.patch > b.patch
  return !a.isPrerelease || b.isPrerelease
}

export function verifyChecksumManifest(
  manifestText: string,
  expectedAssetName: string,
  actualSha256: string,
): ChecksumVerification {
  const actual = actualSha256.trim().toLowerCase()
  if (!SHA256_RE.test(actual)) {
    return { ok: false, reason: 'Computed digest is not a valid 64-hex SHA-256 hash.' }
  }
  const matches: string[] = []
  for (const rawLine of manifestText.split(/\r?\n/)) {
    const line = rawLine.trim()
    if (!line || line.startsWith('#')) continue
    // Supports GNU coreutils "hash  filename" and "hash *filename"
    const m = /^([a-fA-F0-9]{64})\s+\*?(\S+)$/.exec(line)
    if (!m) continue
    const file = m[2].replace(/^\.\//, '')
    if (file === expectedAssetName) matches.push(m[1].toLowerCase())
  }
  if (matches.length === 0) {
    return { ok: false, reason: `Checksum manifest does not contain an entry for ${expectedAssetName}.` }
  }
  if (matches.length > 1) {
    return { ok: false, reason: `Checksum manifest contains duplicate entries for ${expectedAssetName}.` }
  }
  const expected = matches[0]
  if (expected !== actual) {
    return {
      ok: false,
      expectedHash: expected,
      actualHash: actual,
      reason: 'SHA-256 digest mismatch — refusing to install the downloaded archive.',
    }
  }
  return { ok: true, expectedHash: expected, actualHash: actual }
}

export function validateProvenanceUrl(attestationUrl?: string | null): ProvenanceCheck {
  if (!attestationUrl) {
    return {
      present: false,
      valid: false,
      reason: 'Release attestation URL not yet published by CI; SHA-256 manifest verification remains enforced.',
    }
  }
  const url = parseHttpsUrl(attestationUrl)
  if (!url) {
    return { present: true, valid: false, reason: 'Attestation URL must use HTTPS without credentials or custom ports.' }
  }
  const expectedPrefix = `/${OFFICIAL_RELEASE_POLICY.repository}/attestations/`
  const isOfficial = `${url.protocol}//${url.host}` === OFFICIAL_RELEASE_POLICY.webOrigin
    && url.pathname.startsWith(expectedPrefix)
  if (!isOfficial) {
    return {
      present: true,
      valid: false,
      reason: `Attestation URL must belong to ${OFFICIAL_RELEASE_POLICY.repository}.`,
    }
  }
  return {
    present: true,
    valid: true,
    reason: 'Attestation URL matches official repository.',
    attestationUrl: url.toString(),
  }
}

export function validateUpdateCandidate(
  info: UpdateInfo,
  options: {
    channel?: UpdateChannel
    allowBetaOptIn?: boolean
    attestationUrl?: string | null
  } = {},
): UpdateVerificationReport {
  const channel: UpdateChannel = options.channel === 'beta' && options.allowBetaOptIn ? 'beta' : 'stable'
  const reasons: string[] = []
  const version = parseChannelVersion(info.latestVersion)

  if (!version.valid) {
    reasons.push(`Invalid release version format: ${info.latestVersion}.`)
  } else if (!meetsMinVersion(info.latestVersion)) {
    reasons.push(`Version ${info.latestVersion} is below minimum auto-update version ${OFFICIAL_RELEASE_POLICY.minSupportedVersion}.`)
  }
  if (version.valid && version.isPrerelease && channel !== 'beta') {
    reasons.push('Pre-release build rejected because the Beta update channel is not opted in.')
  }
  if (info.source !== 'api.github.com') {
    reasons.push(`Untrusted release metadata host: ${info.source || '(empty)'}.`)
  }
  if (!isOfficialReleasePageUrl(info.releaseUrl)) {
    reasons.push('Release page URL does not match official repository Jin990/EXJIN.')
  }
  if (!isOfficialAssetDownloadUrl(info.assetUrl, OFFICIAL_RELEASE_POLICY.expectedAssetName)) {
    reasons.push(`Asset download URL must point to official ${OFFICIAL_RELEASE_POLICY.expectedAssetName}.`)
  }
  if (!isOfficialAssetDownloadUrl(info.checksumsUrl, OFFICIAL_RELEASE_POLICY.expectedChecksumsName)) {
    reasons.push(`Checksums URL must point to official ${OFFICIAL_RELEASE_POLICY.expectedChecksumsName}.`)
  }
  if (info.assetSize == null || info.assetSize <= 0 || info.assetSize > OFFICIAL_RELEASE_POLICY.maxAssetBytes) {
    reasons.push('Package size is missing, zero, or exceeds the 256 MiB safety cap.')
  }

  const provenance = validateProvenanceUrl(options.attestationUrl)
  if (provenance.present && !provenance.valid) {
    reasons.push(provenance.reason)
  }

  return {
    allowed: reasons.length === 0,
    channel,
    isPrerelease: version.isPrerelease,
    reasons,
    preservedPaths: PRESERVED_USER_DATA_PATHS,
    provenance,
  }
}

export function validateRollbackTarget(
  target: UpdateInfo,
  currentVersion: string,
  confirmedExplicitly: boolean,
): { allowed: boolean; reason?: string } {
  if (!confirmedExplicitly) {
    return { allowed: false, reason: 'Rollback requires explicit user confirmation.' }
  }
  if (target.latestVersion.replace(/^v/, '') === currentVersion.replace(/^v/, '')) {
    return { allowed: false, reason: 'Selected version is already installed.' }
  }
  const check = validateUpdateCandidate(target, { channel: 'stable' })
  if (!check.allowed) {
    return { allowed: false, reason: check.reasons[0] }
  }
  return { allowed: true }
}

export function createUpdateSession(previousVersion: string, channel: UpdateChannel = 'stable'): UpdateSessionState {
  return {
    stage: 'idle',
    channel,
    targetVersion: null,
    previousVersion,
    bytesReceived: 0,
    bytesTotal: null,
    checksumVerified: false,
    canRetry: false,
    canRollback: false,
    preservedUserData: true,
    errorMessage: null,
    history: ['idle'],
  }
}

export function advanceUpdateSession(
  session: UpdateSessionState,
  event:
    | { type: 'start'; targetVersion: string }
    | { type: 'progress'; progress: UpdateProgress }
    | { type: 'checksum-ok' }
    | { type: 'interrupt'; reason: string }
    | { type: 'fail'; reason: string }
    | { type: 'complete' }
    | { type: 'rollback-complete'; targetVersion: string },
): UpdateSessionState {
  const push = (stage: UpdateOutcomeStage): UpdateOutcomeStage[] =>
    session.history[session.history.length - 1] === stage ? session.history : [...session.history, stage]

  switch (event.type) {
    case 'start':
      return {
        ...session,
        stage: 'checking',
        targetVersion: event.targetVersion,
        bytesReceived: 0,
        bytesTotal: null,
        checksumVerified: false,
        canRetry: false,
        errorMessage: null,
        history: push('checking'),
      }
    case 'progress': {
      const stage: UpdateOutcomeStage =
        event.progress.stage === 'downloading' ? 'downloading'
          : event.progress.stage === 'verifying' ? 'verifying'
            : event.progress.stage === 'installing' ? 'installing'
              : event.progress.stage === 'restarting' ? 'restarting'
                : 'checking'
      return {
        ...session,
        stage,
        bytesReceived: Math.max(0, event.progress.bytes),
        bytesTotal: event.progress.total != null && event.progress.total > 0 ? event.progress.total : session.bytesTotal,
        history: push(stage),
      }
    }
    case 'checksum-ok':
      return { ...session, checksumVerified: true }
    case 'interrupt':
      return {
        ...session,
        stage: 'interrupted',
        canRetry: true,
        canRollback: false,
        preservedUserData: true,
        errorMessage: event.reason || 'Download interrupted. Existing installation and caches were kept intact.',
        history: push('interrupted'),
      }
    case 'fail':
      return {
        ...session,
        stage: 'failed',
        checksumVerified: false,
        canRetry: true,
        canRollback: session.previousVersion.length > 0 && session.stage === 'installing',
        preservedUserData: true,
        errorMessage: event.reason || 'Update installation failed. Existing settings, saves, and caches were preserved.',
        history: push('failed'),
      }
    case 'complete':
      return {
        ...session,
        stage: 'succeeded',
        canRetry: false,
        canRollback: true,
        preservedUserData: true,
        errorMessage: null,
        history: push('succeeded'),
      }
    case 'rollback-complete':
      return {
        ...session,
        stage: 'rolled-back',
        targetVersion: event.targetVersion,
        canRetry: false,
        canRollback: true,
        preservedUserData: true,
        errorMessage: null,
        history: push('rolled-back'),
      }
  }
}
