import assert from 'node:assert/strict'
import { registerHooks } from 'node:module'
import test from 'node:test'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('.') && !specifier.endsWith('.ts') ? specifier + '.ts' : specifier, context)
  },
})

const {
  OFFICIAL_RELEASE_POLICY,
  advanceUpdateSession,
  createUpdateSession,
  isAllowedAssetRedirect,
  isOfficialAssetDownloadUrl,
  isOfficialReleasePageUrl,
  meetsMinVersion,
  validateRollbackTarget,
  validateUpdateCandidate,
  verifyChecksumManifest,
} = await import('../src/exjin/update-guard.ts')

function makeCandidate(overrides = {}) {
  const ver = overrides.latestVersion ?? '0.1.14'
  return {
    source: 'api.github.com',
    latestVersion: ver,
    releaseUrl: `https://github.com/Jin990/EXJIN/releases/tag/v${ver}`,
    assetUrl: `https://github.com/Jin990/EXJIN/releases/download/v${ver}/exjin-win64.zip`,
    checksumsUrl: `https://github.com/Jin990/EXJIN/releases/download/v${ver}/SHA256SUMS.txt`,
    assetSize: 42 * 1024 * 1024,
    notes: 'Test fixture',
    publishedAt: '2026-12-30T00:00:00Z',
    ...overrides,
  }
}

const VALID_HASH = 'a'.repeat(64)
const WRONG_HASH = 'b'.repeat(64)

test('multi-version jump from official Jin990/EXJIN is allowed while fork/test repos are rejected', () => {
  assert.equal(OFFICIAL_RELEASE_POLICY.repository, 'Jin990/EXJIN')
  assert.equal(meetsMinVersion('0.1.9'), true)
  assert.equal(meetsMinVersion('0.1.14'), true)
  assert.equal(meetsMinVersion('0.1.4'), false)

  const jump = validateUpdateCandidate(makeCandidate({ latestVersion: '0.1.14' }))
  assert.equal(jump.allowed, true)
  assert.equal(jump.channel, 'stable')
  assert.ok(jump.preservedPaths.includes('shaders/cache/'))
  assert.ok(jump.preservedPaths.includes('pipeline_cache/'))
  assert.ok(jump.preservedPaths.includes('saves/'))
  assert.ok(jump.preservedPaths.includes('settings.ini'))

  const testRepo = validateUpdateCandidate(makeCandidate({
    latestVersion: '0.1.14',
    releaseUrl: 'https://github.com/ss-kit/EXJIN-Test/releases/tag/v0.1.14',
    assetUrl: 'https://github.com/ss-kit/EXJIN-Test/releases/download/v0.1.14/exjin-win64.zip',
    checksumsUrl: 'https://github.com/ss-kit/EXJIN-Test/releases/download/v0.1.14/SHA256SUMS.txt',
  }))
  assert.equal(testRepo.allowed, false)
  assert.ok(testRepo.reasons.some(r => /Jin990\/EXJIN/.test(r)))
  assert.equal(isOfficialReleasePageUrl('https://github.com/ss-kit/EXJIN-Test/releases'), false)
  assert.equal(isOfficialAssetDownloadUrl('http://github.com/Jin990/EXJIN/releases/download/v0.1.14/exjin-win64.zip'), false)
})

test('beta prerelease requires explicit opt-in and stable rejects prereleases', () => {
  const beta = makeCandidate({ latestVersion: '0.1.14-beta.1' })

  const deniedStable = validateUpdateCandidate(beta, { channel: 'stable' })
  assert.equal(deniedStable.allowed, false)
  assert.equal(deniedStable.isPrerelease, true)
  assert.ok(deniedStable.reasons.some(r => /Beta update channel is not opted in/i.test(r)))

  const deniedNoOptIn = validateUpdateCandidate(beta, { channel: 'beta', allowBetaOptIn: false })
  assert.equal(deniedNoOptIn.allowed, false)
  assert.equal(deniedNoOptIn.channel, 'stable')

  const allowedBeta = validateUpdateCandidate(beta, { channel: 'beta', allowBetaOptIn: true })
  assert.equal(allowedBeta.allowed, true)
  assert.equal(allowedBeta.channel, 'beta')
})

test('checksum verification rejects mismatch, missing entries, duplicates, and bad digests', () => {
  const manifest = `${VALID_HASH}  exjin-win64.zip\n`
  assert.equal(verifyChecksumManifest(manifest, 'exjin-win64.zip', VALID_HASH).ok, true)

  const mismatch = verifyChecksumManifest(manifest, 'exjin-win64.zip', WRONG_HASH)
  assert.equal(mismatch.ok, false)
  assert.match(mismatch.reason, /mismatch/i)

  const missing = verifyChecksumManifest(`${VALID_HASH}  other.zip\n`, 'exjin-win64.zip', VALID_HASH)
  assert.equal(missing.ok, false)
  assert.match(missing.reason, /does not contain/i)

  const dup = verifyChecksumManifest(`${VALID_HASH}  exjin-win64.zip\n${WRONG_HASH} *exjin-win64.zip\n`, 'exjin-win64.zip', VALID_HASH)
  assert.equal(dup.ok, false)
  assert.match(dup.reason, /duplicate/i)

  const malformed = verifyChecksumManifest(manifest, 'exjin-win64.zip', 'not-a-hash')
  assert.equal(malformed.ok, false)
})

test('redirects allow only official GitHub asset CDNs within hop cap', () => {
  assert.equal(isAllowedAssetRedirect('https://release-assets.githubusercontent.com/pkg/exjin-win64.zip', 1), true)
  assert.equal(isAllowedAssetRedirect('https://objects.githubusercontent.com/pkg/exjin-win64.zip', 2), true)
  assert.equal(isAllowedAssetRedirect('https://evil.example.com/exjin-win64.zip', 1), false)
  assert.equal(isAllowedAssetRedirect('http://release-assets.githubusercontent.com/pkg/exjin-win64.zip', 1), false)
  assert.equal(isAllowedAssetRedirect('https://release-assets.githubusercontent.com/pkg/exjin-win64.zip', 4), false)
})

test('interrupted download, checksum failure, rollback confirmation, and user-data preservation', () => {
  let s = createUpdateSession('0.1.12', 'stable')
  s = advanceUpdateSession(s, { type: 'start', targetVersion: '0.1.14' })
  s = advanceUpdateSession(s, { type: 'progress', progress: { stage: 'downloading', bytes: 1024, total: 4096 } })
  s = advanceUpdateSession(s, { type: 'interrupt', reason: 'Connection reset' })
  assert.equal(s.stage, 'interrupted')
  assert.equal(s.canRetry, true)
  assert.equal(s.canRollback, false)
  assert.equal(s.preservedUserData, true)
  assert.ok(!s.history.includes('succeeded'))

  // Retry succeeds only through checking -> downloading -> verifying -> installing -> complete
  s = advanceUpdateSession(s, { type: 'start', targetVersion: '0.1.14' })
  s = advanceUpdateSession(s, { type: 'progress', progress: { stage: 'verifying', bytes: 4096, total: 4096 } })
  s = advanceUpdateSession(s, { type: 'fail', reason: 'SHA-256 mismatch' })
  assert.equal(s.stage, 'failed')
  assert.equal(s.checksumVerified, false)
  assert.equal(s.canRetry, true)
  assert.equal(s.preservedUserData, true)
  assert.ok(!s.history.includes('succeeded'))

  // Failure during installing allows explicit rollback
  s = advanceUpdateSession(s, { type: 'start', targetVersion: '0.1.14' })
  s = advanceUpdateSession(s, { type: 'progress', progress: { stage: 'installing', bytes: 4096, total: 4096 } })
  s = advanceUpdateSession(s, { type: 'fail', reason: 'Swap aborted' })
  assert.equal(s.stage, 'failed')
  assert.equal(s.canRollback, true)
  assert.equal(s.preservedUserData, true)

  const rollbackTarget = makeCandidate({ latestVersion: '0.1.11' })
  assert.equal(validateRollbackTarget(rollbackTarget, '0.1.12', false).allowed, false)
  assert.equal(validateRollbackTarget(makeCandidate({ latestVersion: '0.1.12' }), '0.1.12', true).allowed, false)
  assert.equal(validateRollbackTarget(rollbackTarget, '0.1.12', true).allowed, true)
})
