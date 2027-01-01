# EXJIN v0.1.16 settings reconciliation and remaining release gates

Parent: 291a99b5aba2dc5ee274dd0e8cdb2f92cb32788f. No version bump, merge or release.

## Original report and confirmed cause
The provided v0.1.15 export used Series S and explicitly saved medium global
illumination, low timecycle/hair/fur and several other overrides. That export
does not establish the exact state of the earlier screenshots. In the existing
runtime, an unset setting inherits the title/profile value, so a Default row
may legitimately show Low or Medium in F10. It is not a request for High.
The earlier legacy reset only removes settings with a sufficiently close
v0.1.8 preset signature and deliberately retains manual overrides. Ordinary
graphics profile application also retains advanced settings.

## Implemented
- Graphics now has Restore inherited quality, covering the 37 existing quality
  keys even when the old signature does not match. Only advertised, active
  overrides are reset. Preserve pinned values, curated Pro values, basic
  texture options, resolution, FG/upscaler, frame cap, density, saves and other
  preferences. Use the existing transactional preset/Undo mechanism; the
  normal Default profile fork rules apply. Do not start while busy/saving.
- Quality rows explicitly label Default (console). Config Readback includes
  these quality settings; it explains inheritance rather than assuming that
  Low/Medium proves a failed reset. No runtime ack means no verified effective
  value; a written ack is not proof of visual application. The validator
  displays notes rather than hiding the difference between saved and effective.
- This does not supply missing shader consumers or claim every experimental
  quality field has a functioning renderer reader.

## Review against supplied ports
- Suspect 3.3.0 ships distinct Native and Classic engine choices, hardware
  compatibility detection, shader preparation and per-shader crash isolation.
  Its own release notes mark many changes as not confirmed in gameplay.
- Tequila 1.1.0 describes a separate native runtime, batching and cache-aware
  scheduling, native shader preparation and memory compaction. Its launcher
  exposes runtime management and a benchmark workflow. EXJIN has no separately
  implemented native D3D12 backend; the current real-FPS profiles are not one.
- AMER 7.0.4 and LARP More Better 0.9.1 provide additional generic pacing and
  memory-management references. The AMER benchmark does not use the user's
  exact RTX 3050 hardware. No matched cross-port benchmark is available.
- Current candidate optimizes existing presentation, scheduling, optional
  memory retention, foreground launcher work and the Signature UI. No competitor
  implementation, UI asset or runtime is imported in this pass.

## Provenance and exact comparison
GitHub comparison of the documented v0.1.15 development baseline
5691d4ab9523407fd2187bd16a86e66b74af6109 to the parent:
65 commits ahead, 0 behind, 52 changed files, +2659/-346 lines.
Source extension filter (excluding test/docs paths and .test. files):
39 files, +1932/-345 lines; seven added source files, 647 added lines.
A separate comparison using the release tag diverges, so do not attribute
its merge-base diff to this development pass. SHA-256 check of the seven new
files plus the new quality-inheritance module against 6593 source files
(each <=100 KB, supported source extensions) in four supplied archives found
no identical full-file match. This is limited evidence of independent work,
not a whole-project originality percentage or a code-similarity audit.

## Release gates
Native FPS/1% lows, frame-time spikes, memory pressure, roads/streaming,
lighting/glare, visible weather and accurate time-of-day remain physical-GPU
acceptance tests. Existing code fixes are real but cannot establish a
minimum 20 FPS, maximum 50 ms or 5.3 GiB ceiling. Real bloom, scatter/fog
intensity controls are not implemented. Do not claim those controls.
F9/F10 changes and the Signature UI exist in source, not a verified Windows
screenshot. No full Windows build or Rust execution was available here.
37 launcher tests and 8 Python tests passed locally; 4 new tests cover
quality reset, scope, truthful readback and action routing. Diff check passed.
