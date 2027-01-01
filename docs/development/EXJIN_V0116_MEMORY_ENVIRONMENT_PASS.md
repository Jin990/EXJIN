# EXJIN v0.1.16 memory and environment pass

Development candidate based on the reviewed FPS/pacing commit
`6bd0d765b5755430b740de09b920095da856f668`. No upstream port source
was copied into this pass. Existing provenance and licensing remain intact.

## Runtime changes

- Default allocator: cap idle upload heap reservations at one when physical RAM
  headroom is below 4 GiB or commit headroom below 3 GiB. Keep zero below
  1 GiB or when shared video memory is over its existing threshold. Recover
  with 512 MiB of extra headroom. Unknown samples never increase a restrictive
  cap; only speculative growth is disabled, not required uploads.
- Reuse the bounded background reaper for idle upload retirement under the new
  limit. Refused releases stay available and are offered again. Do not reclaim
  live allocations. Existing critical limits and GPU fences are untouched.
- Tight VRAM budgets: retire fully empty, cold local heaps at 2.5 seconds
  instead of 5 seconds within the last 128 MiB of the budget; existing 1-second
  over-budget behavior and large-card behavior remain unchanged.
- Experimental coordinator: keep a previously restrictive upload cap during
  telemetry dropout and reset its recovery streak.
- Existing environment controller: independently process weather and automatic
  reset when time readings are invalid, avoid nonfinite time snapshots, discard
  stale discovery and acknowledgement cache on load, keep coherent mode/hour
  requests and represent fractional hours consistently to thousandths.
  Existing hooks, preset categories, mission/save behavior and visual
  confirmation requirements are retained. No new title offsets or assets.

## Comparative review

Supplied AMER 7.0.4, Suspect 3.3.0, LARP More Better 0.9.1, Tequila 1.1.0
documentation informed conservative budget handling and bounded queues.
Tequila notes that aggressive early texture eviction caused stutter and was
disabled by default in its native variant. Suspect notes unbounded cache
queue fixes and native/Classic limitations. AMER recommends its 6 GiB mode
for lower-budget GPUs, rather than promising a universal 30 FPS.
These are reported observations, not matched EXJIN performance benchmarks.
EXJIN changes are independently authored and keep the existing quality policy.

## Validation boundary

Source review and launcher tests are available in the partial checkout; no Rust
toolchain, Windows GPU or complete build tree is available here. Runtime Rust
tests are added but not executed. Do not label this a stable release until the
full compile and matched hardware gameplay test (including visible rain/fog and
lighting at each requested time) pass. No claim of FPS, memory, visual weather,
or scene-lighting improvements measured on hardware is made.
