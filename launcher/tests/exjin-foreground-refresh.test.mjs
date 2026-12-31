import assert from 'node:assert/strict'
import test from 'node:test'
import { createForegroundRefresh, settingsReadStillCurrent, shouldPollSettings } from '../src/exjin/foreground-refresh.ts'
const foreground = {hidden: false, focused: true}
const background = {hidden: false, focused: false}
const minimized = {hidden: true, focused: false}

test('background gameplay does not trigger periodic settings I/O', async () => {
  let calls = 0
  const refresh = createForegroundRefresh(async () => { calls++ })
  for (let i = 0; i < 240; i++) {
    await refresh(background)
    await refresh(minimized)
  }
  assert.equal(calls, 0)
  assert.equal(shouldPollSettings(background, 'Play'), false)
  assert.equal(shouldPollSettings(minimized, 'Settings'), false)
  assert.equal(shouldPollSettings(foreground, 'Play'), true)
  assert.equal(shouldPollSettings(foreground, 'Logs'), false)
  await refresh(foreground)
  assert.equal(calls, 1)
})

test('overlapping foreground polls share a single asynchronous read and recover after errors', async () => {
  let calls = 0
  let finish
  const refresh = createForegroundRefresh(() => {
    calls++
    if (calls === 1) return new Promise(resolve => { finish = resolve })
    if (calls === 2) return Promise.reject(new Error('test failure'))
    return Promise.resolve()
  })
  const a = refresh(foreground)
  const b = refresh(foreground)
  assert.equal(a, b)
  await Promise.resolve()
  assert.equal(calls, 1)
  finish()
  await a
  await assert.rejects(refresh(foreground), /test failure/)
  await refresh(foreground)
  assert.equal(calls, 3)
})

test('old install and stale reads cannot replace current settings', () => {
  assert.equal(settingsReadStillCurrent('a', 'b', 1, 1, 0, 0), false)
  assert.equal(settingsReadStillCurrent('a', 'a', 1, 2, 0, 0), false)
  assert.equal(settingsReadStillCurrent('a', 'a', 1, 1, 1, 0), false)
  assert.equal(settingsReadStillCurrent('a', 'a', 1, 1, 0, 1), false)
  assert.equal(settingsReadStillCurrent('a', 'a', 1, 1, 0, 0), true)
})
