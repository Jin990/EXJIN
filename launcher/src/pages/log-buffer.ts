import type { DiagnosticLogLine } from '../api/diagnostics'
import type { LogFilter } from '../types'

export const MAX_LOG_LINES = 8000
// Bound retained UI text independently of line count. This is UTF-16 code
// units, not a measurement of total WebView memory or the on-disk logs.
export const MAX_LOG_TEXT_CHARS = 2_000_000

export interface StoredLogLine extends DiagnosticLogLine {
  timestamp: string
  index: number
}

function problem(line: DiagnosticLogLine): boolean {
  return line.level === 'warn' || line.level === 'error'
}

// Count the retained history independently of the current search. Absolute
// indices let a filtered view evict rows even when no new lines match.
export class LogBuffer {
  private readonly slots: (StoredLogLine | undefined)[] = new Array(MAX_LOG_LINES)
  private head = 0
  private size = 0
  private textChars = 0
  readonly counts: Record<LogFilter, number> = { all: 0, game: 0, shaders: 0, launcher: 0, problems: 0 }
  nextIndex = 0

  get length(): number { return this.size }

  at(index: number): StoredLogLine | undefined {
    if (!Number.isInteger(index) || index < 0 || index >= this.size) return undefined
    return this.slots[(this.head + index) % MAX_LOG_LINES]
  }

  // Compatibility snapshot for explicit copying, not for incoming logs or
  // routine incremental rendering.
  get lines(): StoredLogLine[] {
    return Array.from({ length: this.size }, (_, i) => this.at(i)!)
  }

  private count(line: DiagnosticLogLine, delta: number): void {
    this.counts.all += delta
    this.counts[line.category] += delta
    if (problem(line)) this.counts.problems += delta
  }

  private evictOldest(): void {
    if (!this.size) return
    const line = this.slots[this.head]!
    this.count(line, -1)
    this.textChars -= line.text.length
    this.slots[this.head] = undefined
    this.head = (this.head + 1) % MAX_LOG_LINES
    this.size--
  }

  append(batch: DiagnosticLogLine[], timestamp: string, normalize: (text: string) => string = text => text): void {
    // Skip input that cannot survive the line cap, while maintaining the
    // absolute indices used by incremental rendering.
    const skip = Math.max(0, batch.length - MAX_LOG_LINES)
    this.nextIndex += skip
    if (skip) while (this.size) this.evictOldest()
    for (let i = skip; i < batch.length; i++) {
      const input = batch[i]
      let text = normalize(input.text)
      if (text.length > MAX_LOG_TEXT_CHARS) {
        const suffix = ' [truncated in UI]'
        text = text.slice(0, MAX_LOG_TEXT_CHARS - suffix.length) + suffix
      }
      while (this.size && (this.size === MAX_LOG_LINES || this.textChars + text.length > MAX_LOG_TEXT_CHARS)) {
        this.evictOldest()
      }
      const line = { ...input, text, timestamp, index: this.nextIndex++ }
      this.slots[(this.head + this.size) % MAX_LOG_LINES] = line
      this.size++
      this.textChars += text.length
      this.count(line, 1)
    }
  }
}

export function logSearch(query: string): RegExp | undefined {
  // Treat paths, brackets and other punctuation literally. Use the same
  // Unicode-aware comparison for filtering and highlighting.
  return query ? new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'iu') : undefined
}

export function matchesLog(line: StoredLogLine, filter: LogFilter, search?: RegExp): boolean {
  const included = filter === 'problems' ? problem(line) : filter === 'all' || filter === line.category
  return included && (!search || search.test(line.text))
}
