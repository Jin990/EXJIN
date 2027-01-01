# EXJIN v0.1.16 — rendering correctness and Signature interface

Development pass on parent `052f77cab3288a8e4c23c3a16a2b5c46c277811c`, which includes
FPS/pacing pass `6bd0d765b5755430b740de09b920095da856f668`. No merge, release,
version bump, or build dispatch is implied.

## Rechecked earlier changes

- Render recording fallback indexing, FG-owned optional pacing, and presentation
  allocation reductions remain present. Native performance benefits have not
  been measured.
- Low-headroom idle upload heap limits, hysteresis, earlier retirement of
  fully empty cold local heaps and telemetry-dropout protection remain present.
  Live resources are not forcibly evicted and texture quality is unchanged.
- Weather and clock requests remain independent and use the existing consumer.
  The new acknowledgement revision makes a repeated identical request eligible
  for acknowledgement again without forcing repeated writes. Time freeze remains
  a clock hold, not a world freeze, and no new freeze feature is introduced.
  Rain particles, storm cloud cover, fog and time-of-day appearance still
  require runtime visual confirmation.

## New runtime and interface work

- Expand the existing resolution-dependent lens-flare buffer floor from 2–3 to
  2–4, keeping 1080p/1440p/4K behavior and bounding the buffer at supported
  5K/8K output sizes. Avoid overflow in the dimension arithmetic, ignore unknown
  output dimensions, preserve opt-out and explicit higher divisor.
- Explicitly request SDR color space after both HDR negotiations fail; clear
  stale HDR metadata when transitioning to SDR on swap-chain setup/resize.
  Not a general scene-lighting fix; existing HDR negotiation policy and frame
  hot path are preserved.
- Provide a real lens-flare resolution selector in Graphics, validate through
  the schema, use the existing serialized settings writer and prevent writes
  for busy/unloaded/pinned/profile-editing conditions. Show the requested
  value separately from the unverified effective value.
- Existing bloom, glare, scattering, flare intensity and volumetric fog
  intensity contracts do not have independently verified runtime shader
  consumers. No fake slider or brightness substitution. These controls are
  explicitly unavailable; flare resolution does not change bloom intensity.
- F9 performance panel makes real title FPS primary and displayed FPS separate
  when frame generation is active, retaining existing frame interval and
  memory statistics. If real FPS is unavailable it shows an unavailable value;
  it does not relabel generated FPS as native. Same draw path and panel bounds.
- F10 changes the selection styling without changing hit targets or setting
  handlers; existing settings remain accessible.
- Original EXJIN Signature dashboard uses the current EXJIN wordmark and logo,
  existing theme tokens, static machined-glass edges and a hardware column.
  Removes large live backdrop filters in the updated surfaces. No external
  UI assets, recurring animation, or competitor layout copied. Retains the
  actionbar, settings/navigation and update paths. VRAM estimate and budget
  indicator now use the same scale, avoiding misleading relative bar lengths.

## Validation

- 32 launcher tests (including 4 new tests), 8 Python tests passed in the
  partial checkout. Diff whitespace check passed. Dashboard and lighting HTML
  rendering with fixture data succeeded; this is not a complete Tauri build.
- Local Chromium wrapper has no browser binary. Visual layout, real device
  interaction, complete TypeScript build, Windows/Rust compilation, and
  gameplay validation could not be executed here. New Rust tests are included
  but not executed.
- Earlier work and this pass require a single final validation after all
  remaining changes are integrated. No measured FPS, VRAM ceiling, corrected
  road/pop-in, or weather/time appearance claims without matched gameplay.
- Rendering research: generic color-space and HDR metadata behavior, documented
  by Microsoft (IDXGISwapChain3::SetColorSpace1; IDXGISwapChain4::SetHDRMetaData).
  Supplied Suspect and Tequila screenshots informed hierarchy, status clarity
  and visual finish only. Preserve existing licenses/provenance.
