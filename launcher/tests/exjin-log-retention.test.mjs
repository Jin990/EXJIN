import assert from 'node:assert/strict'
import test from 'node:test'
import { LogBuffer, MAX_LOG_LINES, MAX_LOG_TEXT_CHARS } from '../src/pages/log-buffer.ts'
const line = (text, level = 'info', category = 'game') => ({ text, level, category, source: 'test' })

test('circular retention preserves absolute indices and counts after wrapping', () => {
  const b = new LogBuffer()
  b.append(Array.from({length: MAX_LOG_LINES}, (_, i) => line(String(i), i === 0 ? 'warn' : 'info')), 't')
  for (let i = 0; i < 100; i++) b.append([line('new', 'error', 'launcher')], 't2')
  assert.equal(b.length, MAX_LOG_LINES)
  assert.equal(b.at(0).index, 100)
  assert.equal(b.at(MAX_LOG_LINES - 1).index, MAX_LOG_LINES + 99)
  assert.equal(b.counts.game, MAX_LOG_LINES - 100)
  assert.equal(b.counts.launcher, 100)
  assert.equal(b.counts.problems, 100)
  assert.equal(b.lines.length, b.length)
})

test('oversized input batch skips obsolete entries and normalizes only retained input', () => {
  const b = new LogBuffer()
  b.append([line('old')], 't')
  let normalized = 0
  b.append(Array.from({length: MAX_LOG_LINES + 3}, (_, i) => line(String(i))), 't2', text => {
    normalized++
    return text.toUpperCase()
  })
  assert.equal(normalized, MAX_LOG_LINES)
  assert.equal(b.at(0).index, 4)
  assert.equal(b.nextIndex, MAX_LOG_LINES + 4)
  assert.equal(b.counts.all, MAX_LOG_LINES)
})

test('text memory is bounded even for long entries and keeps newest lines', () => {
  const b = new LogBuffer()
  for (let i = 0; i < 5; i++) b.append([line('x'.repeat(500_000), 'warn')], 't')
  assert.equal(b.length, 4)
  assert.equal(b.at(0).index, 1)
  assert.equal(b.counts.problems, 4)
  b.append([line('z'.repeat(MAX_LOG_TEXT_CHARS + 100))], 't')
  assert.equal(b.length, 1)
  assert.equal(b.at(0).text.length, MAX_LOG_TEXT_CHARS)
  assert.match(b.at(0).text, /\[truncated in UI\]$/)
  assert.equal(b.counts.problems, 0)
  assert.equal(b.nextIndex, 6)
})
