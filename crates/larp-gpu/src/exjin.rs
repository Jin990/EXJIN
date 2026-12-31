//! EXJIN original runtime subsystems and adaptive performance architecture
//! (GPL-3.0-or-later).
//!
//! Subsystems under `crates/larp-gpu/src/exjin/`:
//! - [`pulse`]: alignment-safe OS CPU topology detection (hybrid P/E cores,
//!   multi-group >64 CPUs) and bounded async telemetry/advisory pipeline keeping
//!   sorting, OS memory polling, and logging off `Present()`.
//! - [`pacing`]: hysteretic bottleneck classifier and hybrid-CPU worker budget planner.
//! - [`reserve`]: frame-generation-aware adaptive VRAM reserve (prevents double
//!   counting, scales by backend, multiplier, resolution, and adapter budget).
//! - [`memory_policy`]: fragmentation-first VRAM + physical RAM + commit residency
//!   controller with fence-safe reclamation ordering and `Option` unknown semantics.
//! - [`stream`]: generic priority-based, frame-time-adaptive resource-streaming controller.
//! - [`shader_mgr`]: deduplicated compilation scheduler, RAM admission guard,
//!   compatibility validator, selective corruption recovery, and atomic writer.
//! - [`cadence`]: native vs generated vs displayed frame separation and GPU-saturation guard.
//! - [`schema`]: versioned telemetry contract (`schema_version = 1`) aligned with
//!   Antigravity_FK's launcher parser.
//! - [`telemetry`]: fixed-capacity ring buffer for exact `p50`/`p95`/`p99`/`p99.9`/`max`.
//!
//! Runtime modes (`EXJIN_MODE=off|observe|experimental`, default `off`):
//! - `off`: exact v0.1.9 runtime behavior. Explicit off takes precedence;
//!   legacy opt-ins are used only when no recognized EXJIN_MODE is specified.
//! - `observe`: evaluates Adaptive Reserve, Memory Policy, Stream, Shader, Cadence,
//!   and Pulse telemetry without mutating allocation/reserve decisions.
//! - `experimental`: enables bounded Adaptive Reserve placement caps and idle
//!   read-pool trimming. Streaming upload caps remain advisory.
//!
//! All switches use the `EXJIN_` prefix, leaving `v0.7.2` cache identities and
//! original shaders completely unchanged.

pub mod cadence;
pub mod lighting_variant;
pub mod memory_policy;
pub mod pacing;
pub mod pulse;
pub mod reserve;
pub mod schema;
pub mod shader_mgr;
pub mod stream;
pub mod stream_diag;
pub mod telemetry;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub use cadence::{
    CadenceReport, CadenceSample, CadenceTracker, DEFAULT_SPAN_CAP, DoubleBufferedSpanQueue,
    GpuIntervalMerger, GpuSpanWindow, GpuTimestampRing, PredictionMode, RawSpanBatch, merge_raw_batch,
};
pub use memory_policy::{
    BudgetInput, BudgetPlan, MemoryAction, MemoryConfig, MemoryPolicyController, MemorySample,
    PressureState, ResidencyZone, ResourceBudgetCoordinator, can_reclaim_after_fence,
};
pub use pacing::{
    Bottleneck, CpuTopology, FlowScheduler, FramePacingMode, LimiterOwner, PacingControls,
    PacingController, PolicyMode, ScheduleAdvice, Thresholds, WorkerBudgetPlan,
    dominant_spike_cause, effective_code, effective_from_code, resolve_pacing_controls,
    skip_drain_flips,
};
pub use pulse::{PulseMsg, PulseProcessor, PulseProducer, PulseReport, pulse_channel};
pub use reserve::{AdaptiveReserve, FgBackend, FgState, OutputExtent, ReserveDecision, VramSnapshot};
pub use schema::{ControllerMode, SettingAckState, TELEMETRY_SCHEMA_VERSION, TelemetrySnapshotV1};
pub use shader_mgr::{CacheHealthTracker, CacheIdentity, CompatVerdict, CompilePriority, CompileScheduler, EntryHealth};
pub use stream::{
    DeadlineBatch, DeadlineClass, DeadlineRequest, FrameBudget, MAX_RT_BEFORE_AGED,
    PromoteDecision, StreamConfig, StreamController, StreamPolicyMode, StreamPriority,
    StreamRequest, deadline_age_escalated, plan_deadline_batch, select_lane_tier,
};
pub use stream_diag::{DecompressKind, StreamingDiagnostics, StreamingSnapshot};
pub use telemetry::{FrameRing, FrameSample, Summary};

const DEFAULT_REPORT_FRAMES: u64 = 300;
const MIN_REPORT_FRAMES: u64 = 30;
const MAX_REPORT_FRAMES: u64 = 3_600;
const DEFAULT_RAM_SAMPLE_MS: u64 = 1_000;
const PULSE_QUEUE_CAP: usize = 256;

fn parse_bool_opt_in(raw: Option<&str>) -> bool {
    raw.is_some_and(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes" | "observe"))
}

fn parse_bool_default_on(raw: Option<&str>) -> bool {
    !raw.is_some_and(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

fn parse_bool_explicit(raw: Option<&str>) -> Option<bool> {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "yes" | "observe") => Some(true),
        Some("0" | "off" | "false" | "no") => Some(false),
        _ => None,
    }
}

/// Resolves telemetry emission independently from `EXJIN_MODE` policy authority:
/// - Explicit `EXJIN_TELEMETRY=0|off|false|no` disables log emission even when
///   `EXJIN_MODE=observe|experimental` runs background controllers.
/// - Explicit `EXJIN_TELEMETRY=1|on|true|yes` enables telemetry even when
///   `EXJIN_MODE=off` (policy stays strictly `Off`).
/// - Unset/unrecognized `EXJIN_TELEMETRY` preserves legacy coupling to `controller_mode()`.
fn resolve_telemetry_enabled(
    explicit_telemetry: Option<&str>,
    explicit_mode: Option<&str>,
    legacy_policy: Option<&str>,
) -> bool {
    if let Some(flag) = parse_bool_explicit(explicit_telemetry) {
        return flag;
    }
    resolve_controller_mode(explicit_mode, explicit_telemetry, legacy_policy) != ControllerMode::Off
}

fn parse_report_frames(raw: Option<&str>) -> u64 {
    raw.and_then(|s| s.trim().parse::<u64>().ok())
        .map_or(DEFAULT_REPORT_FRAMES, |v| v.clamp(MIN_REPORT_FRAMES, MAX_REPORT_FRAMES))
}

fn parse_ram_sample_ms(raw: Option<&str>) -> u64 {
    raw.and_then(|s| s.trim().parse::<u64>().ok())
        .map_or(DEFAULT_RAM_SAMPLE_MS, |v| v.clamp(250, 10_000))
}

/// Resolve explicit mode before legacy flags. An unset or unrecognized value
/// preserves compatibility with existing legacy opt-ins.
fn explicit_controller_mode(raw: Option<&str>) -> Option<ControllerMode> {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("off" | "0" | "false" | "no") => Some(ControllerMode::Off),
        Some("observe" | "log" | "1") => Some(ControllerMode::Observe),
        Some("experimental" | "exp") => Some(ControllerMode::Experimental),
        _ => None,
    }
}

fn resolve_controller_mode(
    explicit: Option<&str>,
    legacy_telemetry: Option<&str>,
    legacy_policy: Option<&str>,
) -> ControllerMode {
    if let Some(mode) = explicit_controller_mode(explicit) {
        return mode;
    }
    if parse_bool_opt_in(legacy_telemetry) || PolicyMode::parse(legacy_policy) != PolicyMode::Off {
        ControllerMode::Observe
    } else {
        ControllerMode::Off
    }
}

/// Active EXJIN runtime mode. Explicit EXJIN_MODE wins over legacy opt-ins.
pub fn controller_mode() -> ControllerMode {
    static MODE: OnceLock<ControllerMode> = OnceLock::new();
    *MODE.get_or_init(|| resolve_controller_mode(
        std::env::var("EXJIN_MODE").ok().as_deref(),
        std::env::var("EXJIN_TELEMETRY").ok().as_deref(),
        std::env::var("EXJIN_ADAPTIVE_POLICY").ok().as_deref(),
    ))
}

/// Whether opt-in per-session telemetry emission is active (independent of policy authority).
pub fn telemetry_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| resolve_telemetry_enabled(
        std::env::var("EXJIN_TELEMETRY").ok().as_deref(),
        std::env::var("EXJIN_MODE").ok().as_deref(),
        std::env::var("EXJIN_ADAPTIVE_POLICY").ok().as_deref(),
    ))
}

/// Whether the async `exjin-pulse` loop should accept frames and run registered providers.
/// True when either telemetry emission **or** a non-`Off` `EXJIN_MODE` controller is active.
pub fn pulse_active() -> bool {
    telemetry_enabled() || controller_mode() != ControllerMode::Off
}

/// Build fingerprint embedded at compile time via `VODKA_BUILD_ID` (`"unknown"` when unset).
pub fn build_fingerprint() -> &'static str {
    option_env!("VODKA_BUILD_ID").filter(|s| !s.is_empty()).unwrap_or("unknown")
}

/// Unique per-process session identifier (`sess-<pid>-<unix_ms>`).
pub fn session_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        format!("sess-{}-{ms}", std::process::id())
    }).as_str()
}

/// Whether zero-wait list-level GPU execution timestamps are active
/// (enabled whenever telemetry is active unless `EXJIN_GPU_TIMESTAMPS=0`).
pub fn gpu_exec_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        telemetry_enabled() && parse_bool_default_on(std::env::var("EXJIN_GPU_TIMESTAMPS").ok().as_deref())
    })
}

fn resolve_policy_mode(explicit: Option<&str>, legacy_policy: Option<&str>, controller: ControllerMode) -> PolicyMode {
    // Explicit mode is authoritative. Legacy flags still work when no
    // recognized mode is set, but cannot accidentally reactivate explicit Off.
    if explicit_controller_mode(explicit).is_none() {
        let legacy = PolicyMode::parse(legacy_policy);
        if legacy != PolicyMode::Off {
            return legacy;
        }
    }
    match controller {
        ControllerMode::Off => PolicyMode::Off,
        ControllerMode::Observe => PolicyMode::Observe,
        ControllerMode::Experimental => PolicyMode::Advisory,
    }
}

/// Configured adaptive scheduling policy mode.
pub fn policy_mode() -> PolicyMode {
    static MODE: OnceLock<PolicyMode> = OnceLock::new();
    *MODE.get_or_init(|| resolve_policy_mode(
        std::env::var("EXJIN_MODE").ok().as_deref(),
        std::env::var("EXJIN_ADAPTIVE_POLICY").ok().as_deref(),
        controller_mode(),
    ))
}

/// Configured active frame-pacing mode (`EXJIN_FRAME_PACING_MODE`, default `default`).
pub fn frame_pacing_mode() -> FramePacingMode {
    static MODE: OnceLock<FramePacingMode> = OnceLock::new();
    *MODE.get_or_init(|| {
        FramePacingMode::parse(std::env::var("EXJIN_FRAME_PACING_MODE").ok().as_deref())
    })
}

/// Configured DirectStorage queue policy (`EXJIN_STREAM_POLICY`, default `baseline`).
pub fn stream_policy_mode() -> StreamPolicyMode {
    static MODE: OnceLock<StreamPolicyMode> = OnceLock::new();
    *MODE.get_or_init(|| {
        StreamPolicyMode::parse(std::env::var("EXJIN_STREAM_POLICY").ok().as_deref())
    })
}

static ADAPTIVE_HOLD_SUPPRESSED: AtomicBool = AtomicBool::new(false);
static ADAPTIVE_HOLD_UPDATED_MS: AtomicU64 = AtomicU64::new(0);
static ADAPTIVE_HOLD_TIMEOUT_MS: AtomicU64 = AtomicU64::new(MIN_STALE_HOLD_TIMEOUT_MS);
static ADAPTIVE_CALM_STREAK: AtomicU32 = AtomicU32::new(0);
static FP_EFFECTIVE: AtomicU8 = AtomicU8::new(0);
static FP_OWNER: AtomicU8 = AtomicU8::new(0);
static SETTINGS_TRANSITION_SEEN: AtomicBool = AtomicBool::new(false);
static OVERLAY_MENU_FN: OnceLock<fn() -> bool> = OnceLock::new();
const MIN_STALE_HOLD_TIMEOUT_MS: u64 = 15_000;
const MAX_STALE_HOLD_TIMEOUT_MS: u64 = 600_000;
const ADAPTIVE_RESUME_CONFIRM_WINDOWS: u32 = 2;

/// Registers the lock-free overlay menu visibility check (`overlay::menu_shown`).
pub fn register_overlay_menu_provider(provider: fn() -> bool) {
    let _ = OVERLAY_MENU_FN.set(provider);
}

/// Records that the runtime applied settings during the current Pulse window.
pub fn note_settings_transition() {
    if telemetry_enabled() {
        SETTINGS_TRANSITION_SEEN.store(true, Ordering::Relaxed);
    }
}

fn take_settings_transition_seen() -> bool {
    SETTINGS_TRANSITION_SEEN.swap(false, Ordering::Relaxed)
}

/// Computes the adaptive hold stale timeout (ms) from the configured telemetry
/// window and observed native FPS: `2x` expected window duration, clamped to
/// `[15 s, 600 s]`. Invalid/non-positive/NaN FPS falls back to `15 s`.
fn stale_hold_timeout_ms(window_frames: u64, native_fps: f64) -> u64 {
    if window_frames == 0 || !native_fps.is_finite() || native_fps <= 0.0 {
        return MIN_STALE_HOLD_TIMEOUT_MS;
    }
    let expected_ms = (window_frames as f64 * 1_000.0) / native_fps;
    let scaled_ms = expected_ms * 2.0;
    if !scaled_ms.is_finite() || scaled_ms >= MAX_STALE_HOLD_TIMEOUT_MS as f64 {
        MAX_STALE_HOLD_TIMEOUT_MS
    } else {
        (scaled_ms.ceil() as u64).max(MIN_STALE_HOLD_TIMEOUT_MS)
    }
}

fn exjin_now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

/// Records the actual runtime limiter decision computed on the blocking FLIP path.
pub fn record_frame_pacing_effective(effective: &str) {
    FP_EFFECTIVE.store(effective_code(effective), Ordering::Relaxed);
}

/// Records the active [`LimiterOwner`] computed on the blocking FLIP path.
pub fn record_frame_pacing_owner(owner: LimiterOwner) {
    let code = match owner {
        LimiterOwner::None => 1,
        LimiterOwner::EngineFlipPacer => 2,
        LimiterOwner::DxgiVsync => 3,
        LimiterOwner::XessFgProxy => 4,
        LimiterOwner::DlssFgPacer => 5,
        LimiterOwner::ReflexLimit => 6,
        LimiterOwner::AdaptiveYield => 7,
    };
    FP_OWNER.store(code, Ordering::Relaxed);
}

/// Returns the active [`LimiterOwner`] string last applied on the FLIP path
/// (`"unknown"` before the first flip executes).
pub fn frame_pacing_owner() -> &'static str {
    match FP_OWNER.load(Ordering::Relaxed) {
        1 => "none",
        2 => "engine_flip_pacer",
        3 => "dxgi_vsync",
        4 => "xess_fg_proxy",
        5 => "dlss_fg_pacer",
        6 => "reflex_limit",
        7 => "adaptive_yield",
        _ => "unknown",
    }
}

/// Returns the actual effective frame-pacing state last applied on the FLIP path
/// (`"unobserved"` before the first flip executes).
pub fn frame_pacing_effective() -> &'static str {
    effective_from_code(FP_EFFECTIVE.load(Ordering::Relaxed))
}

fn adaptive_hold_suppressed_at(now_ms: u64) -> bool {
    if !ADAPTIVE_HOLD_SUPPRESSED.load(Ordering::Relaxed) {
        return false;
    }
    let updated = ADAPTIVE_HOLD_UPDATED_MS.load(Ordering::Relaxed);
    let timeout_ms = ADAPTIVE_HOLD_TIMEOUT_MS.load(Ordering::Relaxed).max(MIN_STALE_HOLD_TIMEOUT_MS);
    if updated == 0 || now_ms.saturating_sub(updated) > timeout_ms {
        // Stale sample fallback: do not stay stuck suppressing flip hold after telemetry loss.
        ADAPTIVE_HOLD_SUPPRESSED.store(false, Ordering::Relaxed);
        ADAPTIVE_CALM_STREAK.store(0, Ordering::Relaxed);
        return false;
    }
    true
}

/// Lock-free flag written by `exjin-pulse` in `EXJIN_FRAME_PACING_MODE=adaptive`
/// when `PresentBound` or `GpuBound` is confirmed, read on the blocking flip path.
/// Automatically falls back to `false` when telemetry exceeds the dynamic
/// window/FPS-scaled stale timeout (`2x` expected window, clamped `[15 s, 600 s]`).
pub fn adaptive_hold_suppressed() -> bool {
    adaptive_hold_suppressed_at(exjin_now_ms())
}

fn update_adaptive_hold_at(
    mode: FramePacingMode,
    telemetry_on: bool,
    advice: ScheduleAdvice,
    now_ms: u64,
    window_frames: u64,
    native_fps: f64,
) -> &'static str {
    if mode != FramePacingMode::Adaptive {
        ADAPTIVE_HOLD_SUPPRESSED.store(false, Ordering::Relaxed);
        ADAPTIVE_CALM_STREAK.store(0, Ordering::Relaxed);
        return resolve_pacing_controls(mode, true, true, false, false, false, telemetry_on).effective;
    }
    if !telemetry_on {
        ADAPTIVE_HOLD_SUPPRESSED.store(false, Ordering::Relaxed);
        ADAPTIVE_CALM_STREAK.store(0, Ordering::Relaxed);
        return "fallback_missing_telemetry";
    }
    let timeout_ms = stale_hold_timeout_ms(window_frames, native_fps);
    ADAPTIVE_HOLD_TIMEOUT_MS.store(timeout_ms, Ordering::Relaxed);
    ADAPTIVE_HOLD_UPDATED_MS.store(now_ms, Ordering::Relaxed);
    match advice {
        ScheduleAdvice::InspectGpuOrPresent { .. } => {
            ADAPTIVE_CALM_STREAK.store(0, Ordering::Relaxed);
            ADAPTIVE_HOLD_SUPPRESSED.store(true, Ordering::Relaxed);
            "adaptive_hold_yielded"
        }
        ScheduleAdvice::KeepDefault => {
            if ADAPTIVE_HOLD_SUPPRESSED.load(Ordering::Relaxed) {
                let streak = ADAPTIVE_CALM_STREAK.fetch_add(1, Ordering::Relaxed) + 1;
                if streak >= ADAPTIVE_RESUME_CONFIRM_WINDOWS {
                    ADAPTIVE_CALM_STREAK.store(0, Ordering::Relaxed);
                    ADAPTIVE_HOLD_SUPPRESSED.store(false, Ordering::Relaxed);
                    "adaptive_balanced"
                } else {
                    "adaptive_hold_yielded"
                }
            } else {
                ADAPTIVE_CALM_STREAK.store(0, Ordering::Relaxed);
                "adaptive_balanced"
            }
        }
        _ => {
            if adaptive_hold_suppressed_at(now_ms) {
                "adaptive_hold_yielded"
            } else {
                "adaptive_balanced"
            }
        }
    }
}

fn update_adaptive_hold(
    mode: FramePacingMode,
    telemetry_on: bool,
    advice: ScheduleAdvice,
    window_frames: u64,
    native_fps: f64,
) -> &'static str {
    update_adaptive_hold_at(mode, telemetry_on, advice, exjin_now_ms(), window_frames, native_fps)
}

fn report_every_frames() -> u64 {
    static N: OnceLock<u64> = OnceLock::new();
    *N.get_or_init(|| parse_report_frames(std::env::var("EXJIN_TELEMETRY_WINDOW").ok().as_deref()))
}

fn ram_sample_interval() -> Duration {
    static D: OnceLock<Duration> = OnceLock::new();
    *D.get_or_init(|| Duration::from_millis(parse_ram_sample_ms(std::env::var("EXJIN_RAM_SAMPLE_MS").ok().as_deref())))
}

/// Detects physical/logical CPU topology including hybrid P/E cores and
/// multi-group (>64 CPU) systems where reported by the OS.
pub fn detect_cpu_topology() -> CpuTopology {
    static TOPO: OnceLock<CpuTopology> = OnceLock::new();
    *TOPO.get_or_init(|| {
        let fallback = std::thread::available_parallelism().map_or(4, |n| n.get() as u32);
        #[cfg(windows)]
        {
            query_windows_topology().unwrap_or(CpuTopology {
                logical_cores: fallback,
                p_cores: 0,
                e_cores: 0,
            })
        }
        #[cfg(not(windows))]
        {
            pulse::detect_topology_linux_or_fallback(fallback)
        }
    })
}

#[cfg(windows)]
fn query_windows_topology() -> Option<CpuTopology> {
    #[link(name = "kernel32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn GetLogicalProcessorInformationEx(
            relationship_type: u32,
            buffer: *mut u8,
            returned_length: *mut u32,
        ) -> i32;
    }
    const RELATION_PROCESSOR_CORE: u32 = 0;
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    const MAX_BYTES: usize = 1 << 20;

    let mut needed = 0u32;
    // SAFETY: passing null with length 0 queries the required buffer size.
    unsafe { GetLogicalProcessorInformationEx(RELATION_PROCESSOR_CORE, std::ptr::null_mut(), &mut needed) };
    if needed == 0 || needed as usize > MAX_BYTES {
        return None;
    }
    // Retry up to 3 times with a u64-aligned buffer in case topology size grows.
    for _ in 0..3 {
        let word_len = (needed as usize).div_ceil(8);
        let mut words = vec![0u64; word_len];
        let mut len = (word_len * 8) as u32;
        // SAFETY: `words` provides `len` writable, 8-byte-aligned bytes.
        let ok = unsafe {
            GetLogicalProcessorInformationEx(
                RELATION_PROCESSOR_CORE,
                words.as_mut_ptr().cast::<u8>(),
                &mut len,
            )
        };
        if ok != 0 {
            return pulse::parse_windows_topology_words(&words, len as usize);
        }
        let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32;
        if err != ERROR_INSUFFICIENT_BUFFER || len == 0 || len as usize > MAX_BYTES {
            return None;
        }
        needed = len;
    }
    None
}

/// Optional host memory query provider `(ram_free_bytes, commit_free_bytes)`.
/// Polled on the background `exjin-pulse` thread so `Present()` executes zero
/// OS memory syscalls.
pub type HostMemoryFn = fn() -> Option<(u64, u64)>;

static HOST_MEM_FN: OnceLock<HostMemoryFn> = OnceLock::new();
static PROCESS_MEM_FN: OnceLock<HostMemoryFn> = OnceLock::new();
static TRIM_READ_POOL_FN: OnceLock<fn() -> usize> = OnceLock::new();

pub fn register_host_memory_provider(provider: HostMemoryFn) {
    let _ = HOST_MEM_FN.set(provider);
}

/// Registers an optional process memory provider `(working_set_bytes, commit_bytes)`
/// polled on the background `exjin-pulse` thread.
pub fn register_process_memory_provider(provider: HostMemoryFn) {
    let _ = PROCESS_MEM_FN.set(provider);
}

/// Registers a bounded, lock-safe read-pool trim callback returning the number
/// of idle blocks actually released (`0` on contention or no work). Invoked only
/// in `EXJIN_MODE=experimental` when [`MemoryPolicyController`] signals pressure.
/// Distinguishes asynchronously queued heap offers from synchronously completed releases.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReclaimCounts {
    /// Idle card/PC heaps offered to the async release queue (not yet freed).
    pub queued: usize,
    /// Scratch arenas/buffers actually dropped immediately on the Pulse thread.
    pub released: usize,
}

static RELEASE_EMPTY_HEAPS_FN: OnceLock<fn()> = OnceLock::new();
static RELEASE_EMPTY_HEAPS_COUNTED_FN: OnceLock<fn() -> usize> = OnceLock::new();
static RELEASE_EMPTY_HEAPS_SPLIT_FN: OnceLock<fn() -> ReclaimCounts> = OnceLock::new();
static SHARED_VRAM_FN: OnceLock<fn() -> Option<u32>> = OnceLock::new();

pub fn register_trim_read_pool(trim_fn: fn() -> usize) {
    let _ = TRIM_READ_POOL_FN.set(trim_fn);
}

/// Registers the idle/empty-heap and scratch reclamation hook
/// (`heaps::try_trim_idle_card_spare` + `heaps::offer_idle_pc_spares` + `detile_gpu::try_trim_idle`),
/// invoked only in `EXJIN_MODE=experimental` when [`MemoryPolicyController`] signals pressure.
pub fn register_release_empty_heaps(release_fn: fn()) {
    let _ = RELEASE_EMPTY_HEAPS_FN.set(release_fn);
}

/// Counted variant of [`register_release_empty_heaps`]: returns the number of
/// idle heaps/arenas actually offered or released (`0` on contention or no work)
/// so telemetry never reports `"empty_heaps_released"` when nothing was freed.
pub fn register_release_empty_heaps_counted(release_fn: fn() -> usize) {
    let _ = RELEASE_EMPTY_HEAPS_COUNTED_FN.set(release_fn);
}

/// Split variant distinguishing async queued heap releases (`empty_heaps_queued`)
/// from completed immediate buffer drops (`scratch_arenas_released`).
pub fn register_release_empty_heaps_split(release_fn: fn() -> ReclaimCounts) {
    let _ = RELEASE_EMPTY_HEAPS_SPLIT_FN.set(release_fn);
}

/// Registers the lock-free DXGI `NON_LOCAL` (shared GPU memory) usage provider (MiB).
pub fn register_shared_vram_provider(provider: fn() -> Option<u32>) {
    let _ = SHARED_VRAM_FN.set(provider);
}

/// Optional queue timestamp frequency lookup (`queue: 0 = graphics, 1 = compute`).
pub type QueueFreqFn = fn(usize) -> Option<u64>;

static QUEUE_FREQ_FN: OnceLock<QueueFreqFn> = OnceLock::new();
static GPU_SPANS: [OnceLock<DoubleBufferedSpanQueue>; 2] = [OnceLock::new(), OnceLock::new()];

pub fn register_queue_freq_provider(provider: QueueFreqFn) {
    let _ = QUEUE_FREQ_FN.set(provider);
}

/// Records one landed command-list timestamp span `[start_ticks, end_ticks]`
/// on host queue `queue` (`0 = graphics`, `1 = compute`) tagged with engine `frame`.
/// Never blocks flight landing; contention drops are counted lock-free inside
/// [`DoubleBufferedSpanQueue`].
pub fn record_gpu_exec_span(queue: usize, start_ticks: u64, end_ticks: u64, frame: u64) {
    if queue >= GPU_SPANS.len() || !gpu_exec_enabled() {
        return;
    }
    record_gpu_exec_span_inner(queue, start_ticks, end_ticks, frame);
}

fn record_gpu_exec_span_inner(queue: usize, start_ticks: u64, end_ticks: u64, frame: u64) {
    let q = GPU_SPANS[queue].get_or_init(|| DoubleBufferedSpanQueue::new(DEFAULT_SPAN_CAP));
    q.push_at(start_ticks, end_ticks, frame);
}

fn drain_gpu_exec_window(
    queue: usize,
    frames: u64,
    hz: u64,
    expected_window: Option<(u64, u64)>,
) -> (GpuSpanWindow, u64) {
    let Some(q) = GPU_SPANS.get(queue).and_then(OnceLock::get) else {
        return (GpuSpanWindow::default(), 0);
    };
    q.drain_window_aligned(frames, hz, expected_window)
}

static GPU_EXEC_SKIPPED_LISTS: AtomicU64 = AtomicU64::new(0);

/// Records a marked command list that could not emit a GPU execution span at landing.
pub fn note_gpu_exec_skipped_list() {
    if gpu_exec_enabled() {
        GPU_EXEC_SKIPPED_LISTS.fetch_add(1, Ordering::Relaxed);
    }
}

/// Coherent per-window XeSS FG `PresentStatus` telemetry delta drained off-lock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XefgTelemetryDelta {
    pub presents: u64,
    pub shown: u64,
    pub shown_valid_presents: u64,
    pub generated: u64,
    pub untagged: u64,
    pub pauses: u64,
    pub failed: u64,
    pub invalid_status: u64,
    pub sleep_us_total: u64,
    pub sleep_max_us: u64,
    pub last_result: Option<i32>,
    pub last_enabled: Option<bool>,
    /// Telemetry events dropped due to `try_lock()` contention on `WIN_TELEMETRY`.
    pub contention_drops: u64,
}

/// Lock-free DXGI adapter-wide `LOCAL` snapshot (process usage & assigned budget,
/// plus device physical dedicated capacity — distinct from the title texture pool).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AdapterVramSnapshot {
    pub used_mb: Option<u32>,
    pub budget_mb: Option<u32>,
    pub dedicated_mb: Option<u32>,
}

pub type XefgTelemetryFn = fn() -> Option<XefgTelemetryDelta>;
pub type AdapterVramFn = fn() -> AdapterVramSnapshot;

static XEFG_TELEMETRY_FN: OnceLock<XefgTelemetryFn> = OnceLock::new();
static ADAPTER_VRAM_FN: OnceLock<AdapterVramFn> = OnceLock::new();

pub fn register_xefg_telemetry_provider(provider: XefgTelemetryFn) {
    let _ = XEFG_TELEMETRY_FN.set(provider);
}

pub fn register_adapter_vram_provider(provider: AdapterVramFn) {
    let _ = ADAPTER_VRAM_FN.set(provider);
}

/// Derives `(generated_fps, displayed_fps)` strictly from valid measured
/// `PresentStatus` counts (`shown_valid_presents > 0`) relative to `native_fps`.
/// Never fabricates counts when status is invalid or zero frames were generated.
pub(crate) fn compute_fg_fps(
    native_fps: f64,
    shown_valid_presents: u64,
    shown: u64,
    generated: u64,
) -> (Option<f64>, Option<f64>) {
    if !native_fps.is_finite()
        || native_fps <= 0.0
        || shown_valid_presents == 0
        || shown == 0
        || generated == 0
    {
        return (None, None);
    }
    let denom = shown_valid_presents as f64;
    let gen_fps = native_fps * (generated as f64 / denom);
    let disp_fps = native_fps * (shown as f64 / denom);
    (Some(gen_fps), Some(disp_fps))
}

/// Measured XeSS output multiplier, independent of adaptive reserve authority.
fn observed_xefg_multiplier(delta: XefgTelemetryDelta) -> Option<u32> {
    if delta.last_enabled != Some(true)
        || delta.shown_valid_presents == 0
        || delta.contention_drops != 0
        || delta.invalid_status != 0
        || delta.failed != 0
        || delta.shown.checked_sub(delta.generated) != Some(delta.shown_valid_presents)
        || delta.shown % delta.shown_valid_presents != 0
    {
        return None;
    }
    let mult = delta.shown / delta.shown_valid_presents;
    (2..=6).contains(&mult).then_some(mult as u32)
}

/// Classifies the session phase strictly from actually observed runtime signals.
/// Never claims `"steady_gameplay"` when pause, menu, or settings-transition
/// signals are unobserved (`None`).
pub fn classify_session_phase(
    frames: u64,
    warmup_frames: u64,
    non_warmup_frames: u64,
    settings_transition: Option<bool>,
    paused: Option<bool>,
    menu: Option<bool>,
) -> &'static str {
    if frames == 0 {
        return "unknown";
    }
    let mixed_warmup = warmup_frames > 0 && non_warmup_frames > 0;
    let all_warmup = warmup_frames > 0 && non_warmup_frames == 0;
    let active_flags = u8::from(all_warmup)
        + u8::from(settings_transition == Some(true))
        + u8::from(paused == Some(true))
        + u8::from(menu == Some(true));
    if mixed_warmup || active_flags > 1 {
        "mixed"
    } else if all_warmup {
        "loading"
    } else if settings_transition == Some(true) {
        "settings_transition"
    } else if paused == Some(true) {
        "pause"
    } else if menu == Some(true) {
        "menu"
    } else if settings_transition == Some(false) && paused == Some(false) && menu == Some(false) {
        "steady_gameplay"
    } else {
        "unknown"
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostMemorySnapshot {
    pub ram_free_mb: Option<u32>,
    pub commit_free_mb: Option<u32>,
}

/// Periodically cached host RAM & commit snapshot helper (unknown = `None`).
pub fn cached_host_memory_mb(query: impl FnOnce() -> Option<(u64, u64)>) -> HostMemorySnapshot {
    struct Cache {
        last_at: Option<Instant>,
        value: HostMemorySnapshot,
    }
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let mutex = CACHE.get_or_init(|| Mutex::new(Cache { last_at: None, value: HostMemorySnapshot::default() }));
    let Ok(mut guard) = mutex.try_lock() else {
        return HostMemorySnapshot::default();
    };
    let now = Instant::now();
    let stale = guard
        .last_at
        .is_none_or(|prev| now.saturating_duration_since(prev) >= ram_sample_interval());
    if stale {
        guard.last_at = Some(now);
        guard.value = match query() {
            Some((ram_free_bytes, commit_free_bytes)) => HostMemorySnapshot {
                ram_free_mb: Some((ram_free_bytes >> 20).min(u64::from(u32::MAX)) as u32),
                commit_free_mb: Some((commit_free_bytes >> 20).min(u64::from(u32::MAX)) as u32),
            },
            None => HostMemorySnapshot::default(),
        };
    }
    guard.value
}

#[derive(Clone, Copy, Debug, Default)]
struct PublishedReserve {
    decision: ReserveDecision,
    backend: &'static str,
    shared_used_mb: Option<u32>,
}

static RESERVE_CTRL: OnceLock<Mutex<(AdaptiveReserve, PublishedReserve)>> = OnceLock::new();
static STREAM_CAP: AtomicU32 = AtomicU32::new(0);
static COORD_UPLOAD_SPARES: AtomicUsize = AtomicUsize::new(usize::MAX);
static COORD_PC_HEAP_MB: AtomicU32 = AtomicU32::new(u32::MAX);
static COORD_ALLOW_PRELOAD: AtomicBool = AtomicBool::new(true);

const MAX_SETTINGS_ACKS: usize = 64;
static SETTINGS_ACKS: OnceLock<Mutex<BTreeMap<&'static str, String>>> = OnceLock::new();
static SETTINGS_ACK_SEQ: AtomicU64 = AtomicU64::new(0);

fn sanitize_ack_value(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        .take(32)
        .collect()
}

/// Records an actual runtime-applied setting value with an explicit [`SettingAckState`].
/// Wire format is `"<value>@<state>"` (`received|applied|pending_reset|pending_restart|unsupported`).
/// Bounded to `MAX_SETTINGS_ACKS` keys; never called on hot rendering paths.
pub fn record_setting_ack_state(key: &'static str, value: impl AsRef<str>, state: SettingAckState) {
    let clean = sanitize_ack_value(value.as_ref());
    if clean.is_empty() {
        return;
    }
    let tagged = format!("{clean}@{}", state.as_str());
    let map = SETTINGS_ACKS.get_or_init(|| Mutex::new(BTreeMap::new()));
    if let Ok(mut guard) = map.lock() {
        if guard.contains_key(key) || guard.len() < MAX_SETTINGS_ACKS {
            if guard.get(key).map(String::as_str) != Some(tagged.as_str()) {
                guard.insert(key, tagged);
                SETTINGS_ACK_SEQ.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// Monotonic sequence counter bumped on every distinct `settings_ack` change.
pub fn settings_ack_seq() -> u64 {
    SETTINGS_ACK_SEQ.load(Ordering::Relaxed)
}

/// Records a runtime setting acknowledgment as [`SettingAckState::Applied`].
pub fn record_setting_ack(key: &'static str, value: impl AsRef<str>) {
    record_setting_ack_state(key, value, SettingAckState::Applied);
}

/// Capture sequence and values while holding the same lock as the writer.
fn try_settings_acks_with_seq() -> Option<(Vec<(String, String)>, u64)> {
    let map = SETTINGS_ACKS.get()?;
    let guard = map.try_lock().ok()?;
    let seq = SETTINGS_ACK_SEQ.load(Ordering::Relaxed);
    Some((guard.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect(), seq))
}

/// Returns deterministic sorted `(key, value)` pairs of runtime-acknowledged settings.
pub fn settings_acks_snapshot() -> Vec<(String, String)> {
    try_settings_acks_with_seq().map(|(acks, _)| acks).unwrap_or_default()
}

fn record_runtime_env_acks(ctrl_mode: ControllerMode, mode: PolicyMode, emit_telemetry: bool, report_every: u64) {
    record_setting_ack("controller_mode", ctrl_mode.as_str());
    record_setting_ack("policy_mode", match mode { PolicyMode::Off => "off", PolicyMode::Observe => "observe", PolicyMode::Advisory => "advisory" });
    record_setting_ack("telemetry_active", if emit_telemetry { "true" } else { "false" });
    record_setting_ack("frame_pacing_mode", frame_pacing_mode().as_str());
    record_setting_ack("stream_policy", stream_policy_mode().as_str());
    record_setting_ack("telemetry_window", report_every.to_string());
    record_setting_ack("gpu_timestamps", if gpu_exec_enabled() { "on" } else { "off" });
}
static LAST_PULSE_OVERHEAD_US: AtomicU64 = AtomicU64::new(0);
static PULSE_DROPPED: AtomicU64 = AtomicU64::new(0);
static DEMAND_PSO_STALLS: AtomicU64 = AtomicU64::new(0);
static DEMAND_PSO_MAX_MS: AtomicU64 = AtomicU64::new(0);

/// Records a demand pipeline creation/wait stall (`>= 50 ms`) off the lock path.
///
/// Called from `pipeline/make.rs` outside all cache-key sections so telemetry
/// and diagnostics track severe live PSO stalls without altering cache identity
/// or the physical RAM preload safety floor.
pub fn note_demand_pso_stall(stall_ms: u64) {
    if stall_ms < 50 {
        return;
    }
    DEMAND_PSO_STALLS.fetch_add(1, Ordering::Relaxed);
    DEMAND_PSO_MAX_MS.fetch_max(stall_ms, Ordering::Relaxed);
}

/// Returns `(stall_count, max_stall_ms)` observed for demand PSO stalls (`>= 50 ms`).
pub fn demand_pso_stall_stats() -> (u64, u64) {
    (
        DEMAND_PSO_STALLS.load(Ordering::Relaxed),
        DEMAND_PSO_MAX_MS.load(Ordering::Relaxed),
    )
}

static STREAM_DIAG: StreamingDiagnostics = StreamingDiagnostics::new();

pub fn note_storage_read_us(us: u64) {
    STREAM_DIAG.note_storage_read_us(us);
}

pub fn note_decompress_us(kind: DecompressKind, us: u64) {
    STREAM_DIAG.note_decompress_us(kind, us);
}

pub fn note_storage_queue(waiting: u64, running: u64, oldest_wait_ms: u64) {
    STREAM_DIAG.note_storage_queue(waiting, running, oldest_wait_ms);
}

pub fn note_staging_refusal() {
    STREAM_DIAG.note_staging_refusal();
}

pub fn note_head_bypass(cumulative: u64) {
    STREAM_DIAG.note_head_bypass(cumulative);
}

pub fn note_pending_texture_loaded(count: u64) {
    if telemetry_enabled() {
        STREAM_DIAG.note_pending_texture_loaded(count);
    }
}

pub fn note_geometry_uploads(copies: u64, bytes: u64) {
    if telemetry_enabled() {
        STREAM_DIAG.note_geometry_uploads(copies, bytes);
    }
}

pub fn note_gpu_residency_us(us: u64) {
    if telemetry_enabled() {
        STREAM_DIAG.note_gpu_residency_us(us);
    }
}

pub fn note_late_resource() {
    if telemetry_enabled() {
        STREAM_DIAG.note_late_resource();
    }
}

pub fn note_missing_resource() {
    if telemetry_enabled() {
        STREAM_DIAG.note_missing_resource();
    }
}

pub fn note_residency_churn() {
    if telemetry_enabled() {
        STREAM_DIAG.note_residency_churn();
    }
}

static PRELOAD_RAM_SKIPPED_EXJIN: AtomicU64 = AtomicU64::new(0);
static PRELOAD_RAM_RECOVERIES: AtomicU64 = AtomicU64::new(0);
/// Per-tier paused bitmask (tiers `0..32`) so one tier resuming never clears
/// another tier's paused state or inflates recovery counts.
static PRELOAD_RAM_PAUSED_MASK: AtomicU32 = AtomicU32::new(0);

fn record_preload_ram_decision(tier: u8, allowed: bool) {
    let bit = 1u32 << (u32::from(tier) & 31);
    if allowed {
        let prev = PRELOAD_RAM_PAUSED_MASK.fetch_and(!bit, Ordering::Relaxed);
        if prev & bit != 0 {
            PRELOAD_RAM_RECOVERIES.fetch_add(1, Ordering::Relaxed);
        }
    } else {
        PRELOAD_RAM_SKIPPED_EXJIN.fetch_add(1, Ordering::Relaxed);
        PRELOAD_RAM_PAUSED_MASK.fetch_or(bit, Ordering::Relaxed);
    }
}

/// Records a RAM-floor preload admission outcome without relaxing the safety floor.
/// Performs only a single relaxed load when telemetry is disabled.
pub fn note_preload_ram_decision(tier: u8, allowed: bool) {
    if !telemetry_enabled() {
        return;
    }
    record_preload_ram_decision(tier, allowed);
}

/// Returns `(skipped_count, recovery_transitions, any_tier_paused)`.
pub fn preload_ram_stats() -> (u64, u64, bool) {
    (
        PRELOAD_RAM_SKIPPED_EXJIN.load(Ordering::Relaxed),
        PRELOAD_RAM_RECOVERIES.load(Ordering::Relaxed),
        PRELOAD_RAM_PAUSED_MASK.load(Ordering::Relaxed) != 0,
    )
}

pub fn streaming_snapshot() -> StreamingSnapshot {
    STREAM_DIAG.snapshot()
}

fn backend_name(b: FgBackend) -> &'static str {
    match b {
        FgBackend::None => "none",
        FgBackend::Dlss => "dlss",
        FgBackend::Fsr => "fsr",
        FgBackend::XeSs => "xess",
    }
}

/// Evaluates [`AdaptiveReserve`] safely via `try_lock` (never blocks `LOOK`).
/// Returns `None` when `controller_mode() == Off` or on contention.
pub fn evaluate_adaptive_reserve(snap: VramSnapshot, fg: FgState) -> Option<ReserveDecision> {
    if controller_mode() == ControllerMode::Off {
        return None;
    }
    let mutex = RESERVE_CTRL.get_or_init(|| {
        Mutex::new((AdaptiveReserve::default(), PublishedReserve::default()))
    });
    let mut guard = mutex.try_lock().ok()?;
    let decision = guard.0.evaluate(snap, fg);
    guard.1 = PublishedReserve {
        decision,
        backend: backend_name(fg.backend),
        shared_used_mb: snap.shared_used_mb,
    };
    Some(decision)
}

fn budget_overrides_for_mode(
    mode: ControllerMode,
    spares: usize,
    pc_heap_mb: u32,
) -> (Option<usize>, Option<u32>) {
    if mode != ControllerMode::Experimental {
        return (None, None);
    }
    (
        (spares != usize::MAX).then_some(spares),
        (pc_heap_mb != u32::MAX).then_some(pc_heap_mb),
    )
}

fn publish_budget_overrides(
    mode: ControllerMode,
    spares: Option<usize>,
    pc_heap_mb: Option<u32>,
    allow_preload: bool,
) {
    if mode == ControllerMode::Experimental {
        COORD_UPLOAD_SPARES.store(spares.unwrap_or(usize::MAX), Ordering::Relaxed);
        COORD_PC_HEAP_MB.store(pc_heap_mb.unwrap_or(u32::MAX), Ordering::Relaxed);
        COORD_ALLOW_PRELOAD.store(allow_preload, Ordering::Relaxed);
    } else {
        COORD_UPLOAD_SPARES.store(usize::MAX, Ordering::Relaxed);
        COORD_PC_HEAP_MB.store(u32::MAX, Ordering::Relaxed);
        COORD_ALLOW_PRELOAD.store(true, Ordering::Relaxed);
    }
}

/// Returns whether speculative background preloads are allowed under the active
/// `ResourceBudgetCoordinator` plan (`true` in `Off`/`Observe` or when RAM telemetry is healthy/unknown).
pub fn experimental_preload_allowed() -> bool {
    if controller_mode() != ControllerMode::Experimental {
        return true;
    }
    COORD_ALLOW_PRELOAD.load(Ordering::Relaxed)
}

/// Returns active experimental `(upload_spares_cap, pc_heap_mb_cap)` from
/// [`ResourceBudgetCoordinator`]. Each field stays `None` in `Off`/`Observe` or
/// whenever its underlying telemetry signal is unavailable.
pub(crate) fn experimental_budget_overrides() -> (Option<usize>, Option<u32>) {
    budget_overrides_for_mode(
        controller_mode(),
        COORD_UPLOAD_SPARES.load(Ordering::Relaxed),
        COORD_PC_HEAP_MB.load(Ordering::Relaxed),
    )
}

/// Returns the active experimental per-frame streaming upload cap (`None` in `Off`/`Observe`).
pub fn experimental_stream_cap() -> Option<u32> {
    if controller_mode() != ControllerMode::Experimental {
        return None;
    }
    let cap = STREAM_CAP.load(Ordering::Relaxed);
    (cap > 0).then_some(cap)
}

/// Checks whether a streaming upload may legally replace a resident fallback.
pub fn check_stream_promotion(complete: bool, has_resident_fallback: bool) -> PromoteDecision {
    let mut sc = StreamController::new(StreamConfig::default());
    sc.can_promote(&StreamRequest {
        id: 0,
        priority: StreamPriority::Nearby,
        size_bytes: 0,
        queued_frame: 0,
        complete,
        has_resident_fallback,
    })
}

/// Returns whether a background shader preload is admissible under current RAM headroom.
pub fn shader_preload_allowed(ram_free_mb: Option<u32>, presentation_busy: bool) -> bool {
    let mut sched = CompileScheduler::new(memory_policy::DEFAULT_RAM_FLOOR_MB);
    let _ = sched.submit("preload".to_owned(), CompilePriority::Preload);
    sched.next_job(ram_free_mb, presentation_busy).is_some()
}

const RECLAIM_COOLDOWN: Duration = Duration::from_secs(2);

fn reclaim_cooldown_ready(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|prev| now.saturating_duration_since(prev) >= RECLAIM_COOLDOWN)
}

fn smooth_frame_p50_us(prev: Option<f64>, sample_us: u32) -> f64 {
    let x = f64::from(sample_us);
    match prev {
        None => x,
        Some(p) => {
            // Brake quickly on slowdown, recover gradually when frames speed up.
            let alpha = if x > p { 0.5 } else { 0.25 };
            p + alpha * (x - p)
        }
    }
}

fn should_release_empty_heaps(
    mode: ControllerMode,
    action: MemoryAction,
    ram_free_mb: Option<u32>,
    commit_free_mb: Option<u32>,
) -> bool {
    if mode != ControllerMode::Experimental {
        return false;
    }
    if matches!(
        action,
        MemoryAction::ReleaseEmptyHeaps
            | MemoryAction::ReclaimCompletedUploads
            | MemoryAction::TrimTempUploads
            | MemoryAction::PausePreloads
    ) {
        return true;
    }
    let ram_low = ram_free_mb.is_some_and(|free| free < memory_policy::DEFAULT_RAM_FLOOR_MB);
    let commit_low = commit_free_mb.is_some_and(|free| free < memory_policy::DEFAULT_COMMIT_FLOOR_MB);
    ram_low || commit_low
}

fn should_trim_read_pool(
    mode: ControllerMode,
    action: MemoryAction,
    ram_free_mb: Option<u32>,
    commit_free_mb: Option<u32>,
) -> bool {
    if mode != ControllerMode::Experimental {
        return false;
    }
    if matches!(
        action,
        MemoryAction::ReclaimCompletedUploads
            | MemoryAction::ReleaseEmptyHeaps
            | MemoryAction::TrimTempUploads
            | MemoryAction::PausePreloads
    ) {
        return true;
    }
    let ram_low = ram_free_mb.is_some_and(|free| free < memory_policy::DEFAULT_RAM_FLOOR_MB);
    let commit_low = commit_free_mb.is_some_and(|free| free < memory_policy::DEFAULT_COMMIT_FLOOR_MB);
    ram_low || commit_low
}

fn pulse_producer() -> &'static PulseProducer {
    static PROD: OnceLock<PulseProducer> = OnceLock::new();
    PROD.get_or_init(|| {
        let (prod, rx) = pulse_channel(PULSE_QUEUE_CAP);
        let topo = detect_cpu_topology();
        let mode = policy_mode();
        let ctrl_mode = controller_mode();
        let emit_telemetry = telemetry_enabled();
        let report_every = report_every_frames();
        record_runtime_env_acks(ctrl_mode, mode, emit_telemetry, report_every);
        let _ = std::thread::Builder::new()
            .name("exjin-pulse".into())
            .spawn(move || {
                let mut processor = PulseProcessor::new(topo, 0, mode, report_every);
                let mut flow_sched = FlowScheduler::new(4);
                let mut mem_ctrl = MemoryPolicyController::new(MemoryConfig::default());
                let mut budget_coord = ResourceBudgetCoordinator::new();
                let stream_ctrl = StreamController::new(StreamConfig::default());
                let mut last_mem = HostMemorySnapshot::default();
                let mut last_proc: (Option<u32>, Option<u32>) = (None, None);
                let mut queue_hz: [u64; 2] = [0; 2];
                let mut last_mem_at: Option<Instant> = None;
                let mut last_reclaim_at: Option<Instant> = None;
                let mut smoothed_p50_us: Option<f64> = None;
                let mut last_warmup = false;
                // Retain the last coherent acknowledgment on transient contention.
                // Never attach a new sequence number to an old or empty list.
                let mut last_ack_snapshot: (Vec<(String, String)>, u64) = (Vec::new(), 0);
                let mem_interval = ram_sample_interval();

                tracing::info!(
                    schema_version = TELEMETRY_SCHEMA_VERSION,
                    controller_mode = ctrl_mode.as_str(),
                    logical = topo.logical_cores,
                    p_cores = topo.p_cores,
                    e_cores = topo.e_cores,
                    report_every,
                    "exjin-pulse: async runtime hub started"
                );
                while let Ok(msg) = rx.recv() {
                    let t0 = Instant::now();
                    if let PulseMsg::Shutdown = msg {
                        flow_sched.reset();
                        let _ = processor.handle(msg);
                        break;
                    }
                    if let PulseMsg::Frame(s) = msg {
                        if s.warmup != last_warmup {
                            flow_sched.reset();
                            last_warmup = s.warmup;
                        }
                        if !s.warmup {
                            let _ = flow_sched.observe_native_frame(s.dt_us);
                        }
                    }
                    // Refresh OS RAM/commit and process memory periodically on
                    // the background thread, never on Present().
                    if last_mem_at.is_none_or(|p| t0.saturating_duration_since(p) >= mem_interval)
                        && (HOST_MEM_FN.get().is_some() || PROCESS_MEM_FN.get().is_some())
                    {
                        last_mem_at = Some(t0);
                        if let Some(provider) = HOST_MEM_FN.get() {
                            last_mem = match provider() {
                                Some((r, c)) => HostMemorySnapshot {
                                    ram_free_mb: Some((r >> 20).min(u64::from(u32::MAX)) as u32),
                                    commit_free_mb: Some((c >> 20).min(u64::from(u32::MAX)) as u32),
                                },
                                None => HostMemorySnapshot::default(),
                            };
                        }
                        if let Some(provider) = PROCESS_MEM_FN.get() {
                            last_proc = match provider() {
                                Some((ws, commit)) => (
                                    Some((ws >> 20).min(u64::from(u32::MAX)) as u32),
                                    Some((commit >> 20).min(u64::from(u32::MAX)) as u32),
                                ),
                                None => (None, None),
                            };
                        }
                    }
                    let enriched = match msg {
                        PulseMsg::Frame(mut s) => {
                            if s.ram_free_mb.is_none() {
                                s.ram_free_mb = last_mem.ram_free_mb;
                            }
                            if s.commit_free_mb.is_none() {
                                s.commit_free_mb = last_mem.commit_free_mb;
                            }
                            PulseMsg::Frame(s)
                        }
                        other => other,
                    };
                    if let Some(report) = processor.handle(enriched) {
                        if let Some(freq_fn) = QUEUE_FREQ_FN.get() {
                            for (q, slot) in queue_hz.iter_mut().enumerate() {
                                if *slot == 0 {
                                    *slot = freq_fn(q).unwrap_or(0);
                                }
                            }
                        }
                        let window_frames = report.summary.frames as u64;
                        let expected_window = (report.window_end_frame > 0
                            && report.window_start_frame <= report.window_end_frame)
                            .then_some((report.window_start_frame, report.window_end_frame));
                        let (gfx_win, gfx_contention) = drain_gpu_exec_window(0, window_frames, queue_hz[0], expected_window);
                        let (cmp_win, cmp_contention) = drain_gpu_exec_window(1, window_frames, queue_hz[1], expected_window);
                        let gpu_exec_overflow_drops = gfx_win
                            .overflow_drops
                            .saturating_add(cmp_win.overflow_drops);
                        let gpu_exec_contention_drops = gfx_contention.saturating_add(cmp_contention);
                        let gpu_exec_dropped_spans = gpu_exec_overflow_drops
                            .saturating_add(gpu_exec_contention_drops);
                        let gpu_exec_out_of_window_spans = gfx_win
                            .out_of_window_spans
                            .saturating_add(cmp_win.out_of_window_spans);
                        let gpu_exec_skipped_lists = GPU_EXEC_SKIPPED_LISTS.swap(0, Ordering::Relaxed);
                        let gpu_exec_span_count = gfx_win.span_count.saturating_add(cmp_win.span_count);
                        let gpu_exec_min_frame = match (gfx_win.min_frame, cmp_win.min_frame) {
                            (Some(a), Some(b)) => Some(a.min(b)),
                            (a, b) => a.or(b),
                        };
                        let gpu_exec_max_frame = match (gfx_win.max_frame, cmp_win.max_frame) {
                            (Some(a), Some(b)) => Some(a.max(b)),
                            (a, b) => a.or(b),
                        };
                        let gpu_on = gpu_exec_enabled();
                        let gpu_exec_mode = if gpu_on { "list_span_approx" } else { "disabled" };
                        let gpu_exec_alignment = if gpu_on {
                            if gpu_exec_out_of_window_spans > 0 {
                                "mismatched_window"
                            } else {
                                "recorded_frame_aligned"
                            }
                        } else {
                            "none"
                        };
                        let gpu_exec_incomplete = gfx_win.incomplete
                            || cmp_win.incomplete
                            || gpu_exec_skipped_lists > 0
                            || gpu_exec_out_of_window_spans > 0;
                        let adapter_vram = ADAPTER_VRAM_FN
                            .get()
                            .map(|f| f())
                            .unwrap_or_default();
                        let xefg_delta = XEFG_TELEMETRY_FN.get().and_then(|f| f());
                        let (generated_fps, displayed_fps) = xefg_delta
                            .map(|d| compute_fg_fps(report.summary.real_fps, d.shown_valid_presents, d.shown, d.generated))
                            .unwrap_or((None, None));
                        let (xefg_sleep_ms, xefg_sleep_max_ms) = xefg_delta.map_or((None, None), |d| {
                            if d.presents > 0 {
                                (
                                    Some((d.sleep_us_total as f64 / d.presents as f64) / 1_000.0),
                                    Some(d.sleep_max_us as f64 / 1_000.0),
                                )
                            } else {
                                (None, None)
                            }
                        });
                        let res = RESERVE_CTRL
                            .get()
                            .and_then(|m| m.try_lock().ok().map(|g| g.1))
                            .unwrap_or_default();
                        let window_elapsed_ms = ((report.summary.mean_us * window_frames as f64) / 1_000.0)
                            .max(0.0)
                            .min(u64::MAX as f64) as u64;
                        let shared_used_mb = res
                            .shared_used_mb
                            .or_else(|| SHARED_VRAM_FN.get().and_then(|f| f()));
                        let mem_action = mem_ctrl.step_with_optional_vram(
                            adapter_vram.used_mb,
                            adapter_vram.budget_mb,
                            shared_used_mb,
                            MemorySample {
                                fg_reserve_mb: res.decision.net_reserve_mb,
                                ram_free_mb: report.summary.ram_free_mb_min,
                                commit_free_mb: report.summary.commit_free_mb_min,
                                elapsed_ms: window_elapsed_ms,
                                ..MemorySample::default()
                            },
                            false,
                        );
                        let budget_plan = budget_coord.plan(BudgetInput {
                            vram_budget_mb: adapter_vram.budget_mb,
                            vram_used_mb: adapter_vram.used_mb,
                            shared_budget_mb: None,
                            shared_used_mb,
                            fg_net_reserve_mb: res.decision.net_reserve_mb,
                            ram_free_mb: report.summary.ram_free_mb_min,
                            commit_free_mb: report.summary.commit_free_mb_min,
                            process_commit_mb: last_proc.1,
                        });
                        publish_budget_overrides(
                            ctrl_mode,
                            budget_plan.recommended_upload_spares,
                            budget_plan.recommended_pc_heap_mb,
                            budget_plan.allow_speculative_preload,
                        );
                        let sm = smooth_frame_p50_us(smoothed_p50_us, report.summary.p50_us);
                        smoothed_p50_us = Some(sm);
                        let stream_budget = stream_ctrl.adapt_budget(sm.round().max(0.0) as u32, false);
                        STREAM_CAP.store(stream_budget.max_uploads as u32, Ordering::Relaxed);

                        let fp_mode = frame_pacing_mode();
                        let flow_deadline_ms = flow_sched.deadline_us().map(|us| us / 1_000.0);
                        let flow_spike_active = flow_deadline_ms.map(|_| flow_sched.spike_active());
                        // Active FlowScheduler integration: keep Adaptive hold suppressed while
                        // sustained spikes are active so recovery cannot snap back prematurely.
                        let effective_advice = if flow_spike_active == Some(true)
                            && matches!(report.advice, ScheduleAdvice::KeepDefault)
                        {
                            ScheduleAdvice::InspectGpuOrPresent {
                                bottleneck: Bottleneck::PresentBound,
                                reason: "flow_spike_active",
                            }
                        } else {
                            report.advice
                        };
                        let fp_policy_state = update_adaptive_hold(
                            fp_mode,
                            telemetry_enabled(),
                            effective_advice,
                            report_every,
                            report.summary.real_fps,
                        );
                        // Preserve "unobserved" until the blocking FLIP path actually executes.
                        let fp_effective = frame_pacing_effective();
                        let flow_owner = frame_pacing_owner();
                        // Count coverage strictly from distinct frames inside `[window_start_frame, window_end_frame]`.
                        let gpu_exec_coverage_pct = (gpu_on && window_frames > 0 && gfx_win.in_window_frames > 0)
                            .then(|| ((gfx_win.in_window_frames.min(window_frames) as f64) * 100.0) / window_frames as f64);
                        let settings_seen = take_settings_transition_seen();
                        let menu_seen = OVERLAY_MENU_FN.get().map(|f| f());
                        // Game pause state has no verified runtime signal; keep strictly `None` (unknown).
                        let phase = classify_session_phase(
                            window_frames,
                            report.warmup_frames,
                            report.non_warmup_frames,
                            Some(settings_seen),
                            None,
                            menu_seen,
                        );
                        let stream_snap = streaming_snapshot();

                        let mut actions = Vec::new();
                        if fp_mode == FramePacingMode::Adaptive && fp_policy_state == "adaptive_hold_yielded" {
                            actions.push("adaptive_hold_yielded".to_owned());
                        }
                        if ctrl_mode == ControllerMode::Observe {
                            actions.push("observe_only".to_owned());
                        } else if ctrl_mode == ControllerMode::Experimental {
                            if budget_plan.pressure.is_some() {
                                actions.push("budget_coordinator_active".to_owned());
                            }
                            let want_trim = should_trim_read_pool(
                                ctrl_mode,
                                mem_action,
                                report.summary.ram_free_mb_min,
                                report.summary.commit_free_mb_min,
                            );
                            let want_release = should_release_empty_heaps(
                                ctrl_mode,
                                mem_action,
                                report.summary.ram_free_mb_min,
                                report.summary.commit_free_mb_min,
                            );
                            if (want_trim || want_release) && reclaim_cooldown_ready(last_reclaim_at, t0) {
                                last_reclaim_at = Some(t0);
                                if want_trim
                                    && let Some(trim_fn) = TRIM_READ_POOL_FN.get()
                                    && trim_fn() > 0
                                {
                                    actions.push("read_pool_trimmed".to_owned());
                                }
                                if want_release {
                                    if let Some(release_split) = RELEASE_EMPTY_HEAPS_SPLIT_FN.get() {
                                        let counts = release_split();
                                        if counts.queued > 0 {
                                            actions.push("empty_heaps_queued".to_owned());
                                        }
                                        if counts.released > 0 {
                                            actions.push("scratch_arenas_released".to_owned());
                                        }
                                    } else if let Some(release_counted) = RELEASE_EMPTY_HEAPS_COUNTED_FN.get() {
                                        if release_counted() > 0 {
                                            actions.push("empty_heaps_released".to_owned());
                                        }
                                    } else if let Some(release_fn) = RELEASE_EMPTY_HEAPS_FN.get() {
                                        release_fn();
                                        actions.push("empty_heaps_released".to_owned());
                                    }
                                }
                            }
                        }
                        let overhead_us = t0.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
                        LAST_PULSE_OVERHEAD_US.store(overhead_us, Ordering::Relaxed);

                        let observed_mult = xefg_delta.and_then(observed_xefg_multiplier);
                        let (fg_backend, mult) = match observed_mult {
                            Some(mult) => ("xess", mult),
                            None if res.backend.is_empty() => ("unknown", 1),
                            None => (res.backend, res.decision.effective_multiplier.max(1)),
                        };
                        if emit_telemetry {
                            if let Some(snapshot) = try_settings_acks_with_seq() {
                                last_ack_snapshot = snapshot;
                            }
                        }
                        let snapshot = TelemetrySnapshotV1 {
                            schema_version: TELEMETRY_SCHEMA_VERSION,
                            controller_mode: ctrl_mode,
                            frames: window_frames,
                            window_id: report.window_id,
                            window_samples: report.window_samples,
                            window_start_frame: report.window_start_frame,
                            window_end_frame: report.window_end_frame,
                            window_mode: report.window_mode,
                            warmup: report.warmup,
                            native_fps: report.summary.real_fps,
                            generated_fps,
                            displayed_fps,
                            p50_ms: f64::from(report.summary.p50_us) / 1e3,
                            p95_ms: f64::from(report.summary.p95_us) / 1e3,
                            p99_ms: f64::from(report.summary.p99_us) / 1e3,
                            max_ms: f64::from(report.summary.max_us) / 1e3,
                            jitter_ms: f64::from(report.summary.median_delta_us) / 1e3,
                            stalls_50: report.summary.stalls_50ms,
                            stalls_100: report.summary.stalls_100ms,
                            stalls_250: report.summary.stalls_250ms,
                            thin_inline_ms: report.summary.avg_thin_inline_us / 1e3,
                            thin_sleep_ms: report.summary.avg_thin_sleep_us / 1e3,
                            thin_close_ms: report.summary.avg_thin_close_us / 1e3,
                            gpu_exec_ms: gfx_win.busy_ms,
                            compute_exec_ms: cmp_win.busy_ms,
                            gpu_exec_mode,
                            gpu_exec_alignment,
                            gpu_exec_incomplete,
                            gpu_exec_span_count,
                            gpu_exec_contention_drops,
                            gpu_exec_dropped_spans,
                            gpu_exec_min_frame,
                            gpu_exec_max_frame,
                            gpu_wait_ms: report.summary.avg_gpu_wait_us / 1e3,
                            present_ms: report.summary.avg_present_us / 1e3,
                            residency_ms: report.summary.avg_residency_us / 1e3,
                            // Legacy keys retained for FK parser compatibility: reflect title texture pool.
                            vram_peak_mb: report.summary.vram_used_mb_peak,
                            vram_budget_min_mb: report.summary.vram_budget_mb_min,
                            shared_gpu_mem_mb: shared_used_mb,
                            fg_backend,
                            fg_effective_multiplier: mult,
                            fg_reserve_mb: (!res.backend.is_empty()
                                && (res.decision.net_reserve_mb > 0 || res.backend != "none"))
                                .then_some(res.decision.net_reserve_mb),
                            fg_memory_overhead_mb: None, // Untracked VRAM is not an FG-specific measurement.
                            ram_free_min_mb: report.summary.ram_free_mb_min,
                            commit_free_min_mb: report.summary.commit_free_mb_min,
                            process_working_set_mb: last_proc.0,
                            process_commit_mb: last_proc.1,
                            pressure_max: report.summary.max_pressure_level,
                            raises: report.summary.pressure_raises,
                            recoveries: report.summary.pressure_recoveries,
                            dropped_samples: PULSE_DROPPED.load(Ordering::Relaxed),
                            pulse_overhead_us: LAST_PULSE_OVERHEAD_US.load(Ordering::Relaxed),
                            applied_actions: actions,
                            mean_ms: report.summary.mean_us / 1e3,
                            low_1pct_fps: report.summary.low_1pct_fps,
                            low_01pct_fps: report.summary.low_01pct_fps,
                            prep_ms: report.summary.avg_prep_us / 1e3,
                            pso_wait_ms: report.summary.avg_pso_wait_us / 1e3,
                            dominant_spike_cause: report.summary.hitch_spike_cause,
                            gpu_exec_coverage_pct,
                            frame_pacing_mode: fp_mode.as_str(),
                            frame_pacing_effective: fp_effective,
                            gpu_exec_overflow_drops,
                            gpu_exec_skipped_lists,
                            adapter_vram_used_mb: adapter_vram.used_mb,
                            adapter_vram_budget_mb: adapter_vram.budget_mb,
                            adapter_vram_dedicated_mb: adapter_vram.dedicated_mb,
                            xefg_presents: xefg_delta.map(|d| d.presents),
                            xefg_untagged: xefg_delta.map(|d| d.untagged),
                            xefg_pauses: xefg_delta.map(|d| d.pauses),
                            xefg_failed: xefg_delta.map(|d| d.failed),
                            xefg_sleep_ms,
                            xefg_sleep_max_ms,
                            xefg_last_result: xefg_delta.and_then(|d| d.last_result),
                            xefg_last_enabled: xefg_delta.and_then(|d| d.last_enabled),
                            phase,
                            title_pool_used_mb: report.summary.vram_used_mb_peak,
                            title_pool_budget_mb: report.summary.vram_budget_mb_min,
                            gpu_exec_out_of_window_spans,
                            xefg_invalid_status: xefg_delta.map(|d| d.invalid_status),
                            xefg_shown_valid_presents: xefg_delta.map(|d| d.shown_valid_presents),
                            stream_read_avg_ms: stream_snap.read_avg_ms,
                            stream_q_oldest_ms: stream_snap.oldest_wait_ms,
                            stream_late_resources: stream_snap.late_resources,
                            stream_missing_resources: stream_snap.missing_resources,
                            flow_deadline_ms,
                            flow_spike_active,
                            flow_owner,
                            xefg_telemetry_drops: xefg_delta.map(|d| d.contention_drops),
                            telemetry_active: emit_telemetry,
                            policy_mode: match mode { PolicyMode::Off => "off", PolicyMode::Observe => "observe", PolicyMode::Advisory => "advisory" },
                            build_fingerprint: build_fingerprint(),
                            session_id: session_id(),
                            settings_ack: last_ack_snapshot.0.clone(),
                            settings_ack_seq: last_ack_snapshot.1,
                        };
                        if !emit_telemetry {
                            continue;
                        }
                        let (demand_pso_stalls, demand_pso_max_ms) = demand_pso_stall_stats();
                        let (preload_ram_skipped, preload_ram_recoveries, _) = preload_ram_stats();
                        let streaming = stream_snap.to_log_line();
                        tracing::info!(
                            advice = ?report.advice,
                            demand_pso_stalls,
                            demand_pso_max_ms,
                            preload_ram_skipped,
                            preload_ram_recoveries,
                            budget_pressure = ?budget_plan.pressure,
                            budget_upload_spares = ?budget_plan.recommended_upload_spares,
                            budget_pc_heap_mb = ?budget_plan.recommended_pc_heap_mb,
                            budget_preload_advisory = budget_plan.allow_speculative_preload,
                            telemetry = %snapshot.to_log_line(),
                            streaming = %streaming,
                            "exjin-pulse: session telemetry snapshot"
                        );
                    }
                }
            });
        prod
    })
}

/// Submits one presented frame to the async EXJIN Pulse thread without blocking.
///
/// Sorting, percentile computation, OS RAM/commit polling, bottleneck
/// classification, and logging all execute off the presentation-critical thread.
pub fn record_frame(sample: FrameSample) {
    if !pulse_active() {
        return;
    }
    if !pulse_producer().try_send_frame(sample) {
        PULSE_DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_flags_default_off_and_clamp_intervals() {
        for off in [None, Some(""), Some("0"), Some("off"), Some("false")] {
            assert!(!parse_bool_opt_in(off));
        }
        for on in [Some("1"), Some("on"), Some("TRUE"), Some(" observe ")] {
            assert!(parse_bool_opt_in(on));
        }
        assert_eq!(parse_report_frames(None), DEFAULT_REPORT_FRAMES);
        assert_eq!(parse_report_frames(Some("5")), MIN_REPORT_FRAMES);
        assert_eq!(parse_report_frames(Some("99999")), MAX_REPORT_FRAMES);
        assert_eq!(parse_report_frames(Some("120")), 120);
        assert_eq!(parse_ram_sample_ms(None), DEFAULT_RAM_SAMPLE_MS);
        assert_eq!(parse_ram_sample_ms(Some("10")), 250);
        assert_eq!(parse_ram_sample_ms(Some("99999")), 10_000);
    }

    #[test]
    fn cached_host_memory_returns_none_when_unavailable_and_caches_reads() {
        let mut calls = 0u32;
        let first = cached_host_memory_mb(|| {
            calls += 1;
            Some((6_144u64 << 20, 8_192u64 << 20))
        });
        assert_eq!(first.ram_free_mb, Some(6_144));
        assert_eq!(first.commit_free_mb, Some(8_192));
        let second = cached_host_memory_mb(|| {
            calls += 1;
            None
        });
        assert_eq!(calls, 1);
        assert_eq!(second, first);
    }

    #[test]
    fn stream_promotion_and_shader_admission_helpers_preserve_safety() {
        assert!(matches!(
            check_stream_promotion(false, true),
            PromoteDecision::KeepResidentFallback { .. }
        ));
        assert_eq!(check_stream_promotion(true, true), PromoteDecision::Promote);
        assert!(!shader_preload_allowed(Some(3_000), false));
        assert!(shader_preload_allowed(Some(6_000), false));
        assert!(shader_preload_allowed(None, false));
    }

    #[test]
    fn demand_pso_stall_tracking_ignores_short_waits_and_keeps_max() {
        let (before_count, before_max) = demand_pso_stall_stats();
        note_demand_pso_stall(10);
        note_demand_pso_stall(49);
        assert_eq!(demand_pso_stall_stats(), (before_count, before_max));

        note_demand_pso_stall(50);
        note_demand_pso_stall(918);
        note_demand_pso_stall(250);
        let (after_count, after_max) = demand_pso_stall_stats();
        assert_eq!(after_count, before_count + 3);
        assert_eq!(after_max, before_max.max(918));
    }

    #[test]
    fn preload_ram_decision_tracks_skips_and_recoveries_per_tier() {
        let (skip0, rec0, paused0) = preload_ram_stats();
        if !telemetry_enabled() {
            note_preload_ram_decision(1, false);
            assert_eq!(preload_ram_stats(), (skip0, rec0, paused0));
        }

        // Pause tier 1 twice, allow tier 2 -> must NOT clear tier 1 or count recovery.
        record_preload_ram_decision(1, false);
        record_preload_ram_decision(1, false);
        record_preload_ram_decision(2, true);
        let (skip1, rec1, paused1) = preload_ram_stats();
        assert_eq!(skip1, skip0 + 2);
        assert_eq!(rec1, rec0);
        assert!(paused1);

        // Resuming tier 1 emits exactly one recovery transition and clears pause.
        record_preload_ram_decision(1, true);
        record_preload_ram_decision(1, true);
        let (skip2, rec2, paused2) = preload_ram_stats();
        assert_eq!(skip2, skip0 + 2);
        assert_eq!(rec2, rec0 + 1);
        assert!(!paused2);
    }

    #[test]
    fn should_trim_read_pool_only_in_experimental_on_pressure() {
        assert!(!should_trim_read_pool(
            ControllerMode::Off,
            MemoryAction::PausePreloads,
            Some(512),
            Some(512),
        ));
        assert!(!should_trim_read_pool(
            ControllerMode::Observe,
            MemoryAction::ReclaimCompletedUploads,
            Some(512),
            Some(512),
        ));
        assert!(!should_trim_read_pool(
            ControllerMode::Experimental,
            MemoryAction::Hold,
            None,
            None,
        ));
        assert!(!should_trim_read_pool(
            ControllerMode::Experimental,
            MemoryAction::Hold,
            Some(8_192),
            Some(8_192),
        ));
        assert!(should_trim_read_pool(
            ControllerMode::Experimental,
            MemoryAction::PausePreloads,
            None,
            None,
        ));
        assert!(should_trim_read_pool(
            ControllerMode::Experimental,
            MemoryAction::TrimTempUploads,
            Some(8_192),
            Some(8_192),
        ));
        assert!(should_trim_read_pool(
            ControllerMode::Experimental,
            MemoryAction::Hold,
            Some(2_048),
            None,
        ));
        assert!(should_trim_read_pool(
            ControllerMode::Experimental,
            MemoryAction::Hold,
            None,
            Some(2_048),
        ));
    }

    #[test]
    fn explicit_mode_overrides_conflicting_legacy_flags() {
        for raw in [Some("off"), Some(" OFF "), Some("0"), Some("false")] {
            let mode = resolve_controller_mode(raw, Some("1"), Some("advisory"));
            assert_eq!(mode, ControllerMode::Off);
            assert_eq!(resolve_policy_mode(raw, Some("advisory"), mode), PolicyMode::Off);
        }
        let mode = resolve_controller_mode(Some("observe"), None, Some("advisory"));
        assert_eq!(mode, ControllerMode::Observe);
        assert_eq!(resolve_policy_mode(Some("observe"), Some("advisory"), mode), PolicyMode::Observe);
        let mode = resolve_controller_mode(Some("experimental"), None, Some("observe"));
        assert_eq!(mode, ControllerMode::Experimental);
        assert_eq!(resolve_policy_mode(Some("experimental"), Some("observe"), mode), PolicyMode::Advisory);
        let mode = resolve_controller_mode(None, Some("1"), Some("advisory"));
        assert_eq!(mode, ControllerMode::Observe);
        assert_eq!(resolve_policy_mode(None, Some("advisory"), mode), PolicyMode::Advisory);
        assert_eq!(resolve_controller_mode(None, None, None), ControllerMode::Off);
    }

    #[test]
    fn gpu_exec_span_recording_and_opt_out_flag() {
        for on in [None, Some(""), Some("1"), Some("on"), Some("true")] {
            assert!(parse_bool_default_on(on));
        }
        for off in [Some("0"), Some("OFF"), Some("false"), Some(" no ")] {
            assert!(!parse_bool_default_on(off));
        }
        // Unknown queue index is ignored safely.
        record_gpu_exec_span(2, 0, 1_000_000, 1);
        let (w, contention) = drain_gpu_exec_window(2, 1, 1_000_000_000, None);
        assert_eq!((w, contention), (GpuSpanWindow::default(), 0));

        // Overlapping spans on queue 0 merge cleanly, keep frame bounds, and reset after drain.
        record_gpu_exec_span_inner(0, 10_000_000, 30_000_000, 101);
        record_gpu_exec_span_inner(0, 20_000_000, 50_000_000, 104);
        let (w, contention) = drain_gpu_exec_window(0, 2, 1_000_000_000, None);
        assert_eq!(contention, 0);
        assert_eq!(w.overflow_drops, 0);
        assert!(!w.incomplete);
        assert_eq!(w.span_count, 2);
        assert_eq!((w.min_frame, w.max_frame), (Some(101), Some(104)));
        assert!((w.busy_ms.unwrap() - 20.0).abs() < 0.001);
        assert_eq!(drain_gpu_exec_window(0, 2, 1_000_000_000, None).0, GpuSpanWindow::default());

        // Second consecutive window writes to flipped slot and recovers cleanly.
        record_gpu_exec_span_inner(0, 5_000_000, 15_000_000, 300);
        let (clean, drops_clean) = drain_gpu_exec_window(0, 1, 1_000_000_000, None);
        assert_eq!(drops_clean, 0);
        assert!(!clean.incomplete);
        assert!((clean.busy_ms.unwrap() - 10.0).abs() < 0.001);
    }

    #[test]
    fn budget_overrides_gated_to_experimental_mode() {
        assert_eq!(budget_overrides_for_mode(ControllerMode::Off, 0, 32), (None, None));
        assert_eq!(budget_overrides_for_mode(ControllerMode::Observe, 0, 32), (None, None));
        assert_eq!(budget_overrides_for_mode(ControllerMode::Experimental, usize::MAX, 32), (None, Some(32)));
        assert_eq!(budget_overrides_for_mode(ControllerMode::Experimental, 1, u32::MAX), (Some(1), None));
        assert_eq!(budget_overrides_for_mode(ControllerMode::Experimental, usize::MAX, u32::MAX), (None, None));
        assert_eq!(budget_overrides_for_mode(ControllerMode::Experimental, 1, 32), (Some(1), Some(32)));
        assert_eq!(budget_overrides_for_mode(ControllerMode::Experimental, 4, 64), (Some(4), Some(64)));
    }

    #[test]
    fn adaptive_hold_transitions_and_fallbacks() {
        let gpu_advice = ScheduleAdvice::InspectGpuOrPresent {
            bottleneck: Bottleneck::PresentBound,
            reason: "test",
        };
        assert_eq!(update_adaptive_hold_at(FramePacingMode::Default, true, gpu_advice, 1_000, 300, 20.0), "baseline");
        assert!(!adaptive_hold_suppressed_at(1_000));
        assert_eq!(update_adaptive_hold_at(FramePacingMode::Balanced, true, gpu_advice, 1_000, 300, 20.0), "flip_pacer");
        assert!(!adaptive_hold_suppressed_at(1_000));
        assert_eq!(
            update_adaptive_hold_at(FramePacingMode::Adaptive, false, gpu_advice, 1_000, 300, 20.0),
            "fallback_missing_telemetry"
        );
        assert!(!adaptive_hold_suppressed_at(1_000));

        // Confirmed GPU/Present bottleneck suppresses immediately.
        assert_eq!(
            update_adaptive_hold_at(FramePacingMode::Adaptive, true, gpu_advice, 2_000, 300, 60.0),
            "adaptive_hold_yielded"
        );
        assert!(adaptive_hold_suppressed_at(2_000));
        // Hysteresis: first calm window holds suppression; second restores balanced.
        assert_eq!(
            update_adaptive_hold_at(FramePacingMode::Adaptive, true, ScheduleAdvice::KeepDefault, 3_000, 300, 60.0),
            "adaptive_hold_yielded"
        );
        assert!(adaptive_hold_suppressed_at(3_000));
        assert_eq!(
            update_adaptive_hold_at(FramePacingMode::Adaptive, true, ScheduleAdvice::KeepDefault, 4_000, 300, 60.0),
            "adaptive_balanced"
        );
        assert!(!adaptive_hold_suppressed_at(4_000));

        // Effective state preserves "unobserved" before any runtime FLIP decision executes.
        record_frame_pacing_effective("unknown");
        assert_eq!(frame_pacing_effective(), "unobserved");
        record_frame_pacing_effective("yielded_to_fg");
        assert_eq!(frame_pacing_effective(), "yielded_to_fg");
        record_frame_pacing_effective("yielded_to_reflex_limit");
        assert_eq!(frame_pacing_effective(), "yielded_to_reflex_limit");
        record_frame_pacing_effective("fallback_stale_telemetry");
        assert_eq!(frame_pacing_effective(), "fallback_stale_telemetry");
        // Exact timeout scaling for a 300-frame window across 10, 15, 20, and 30 FPS.
        for (fps, expected_timeout_ms) in [
            (10.0, 60_000u64),
            (15.0, 40_000u64),
            (20.0, 30_000u64),
            (30.0, 20_000u64),
        ] {
            assert_eq!(stale_hold_timeout_ms(300, fps), expected_timeout_ms);
            assert_eq!(
                update_adaptive_hold_at(FramePacingMode::Adaptive, true, gpu_advice, 1_000, 300, fps),
                "adaptive_hold_yielded"
            );
            // Must remain active throughout the expected window and up to timeout boundary.
            let one_window_ms = ((300.0 * 1_000.0) / fps) as u64;
            assert!(adaptive_hold_suppressed_at(1_000 + one_window_ms));
            assert!(adaptive_hold_suppressed_at(1_000 + expected_timeout_ms));
            // Telemetry loss past the dynamic timeout clears hold suppression.
            assert!(!adaptive_hold_suppressed_at(1_000 + expected_timeout_ms + 1));
        }

        // Floor, ceiling, and invalid/zero/NaN FPS fallbacks.
        assert_eq!(stale_hold_timeout_ms(300, 120.0), MIN_STALE_HOLD_TIMEOUT_MS);
        assert_eq!(stale_hold_timeout_ms(300, 0.0), MIN_STALE_HOLD_TIMEOUT_MS);
        assert_eq!(stale_hold_timeout_ms(300, f64::NAN), MIN_STALE_HOLD_TIMEOUT_MS);
        assert_eq!(stale_hold_timeout_ms(0, 15.0), MIN_STALE_HOLD_TIMEOUT_MS);
        assert_eq!(stale_hold_timeout_ms(3_600, 10.0), MAX_STALE_HOLD_TIMEOUT_MS);
    }

    #[test]
    fn xefg_multiplier_is_measured_even_without_policy_reserve() {
        let delta = XefgTelemetryDelta {
            shown_valid_presents: 300,
            shown: 600,
            generated: 300,
            last_enabled: Some(true),
            ..Default::default()
        };
        assert_eq!(observed_xefg_multiplier(delta), Some(2));
        assert_eq!(observed_xefg_multiplier(XefgTelemetryDelta { last_enabled: Some(false), ..delta }), None);
        assert_eq!(observed_xefg_multiplier(XefgTelemetryDelta { contention_drops: 1, ..delta }), None);
        assert_eq!(observed_xefg_multiplier(XefgTelemetryDelta { shown: 599, generated: 299, ..delta }), None);
        assert_eq!(observed_xefg_multiplier(XefgTelemetryDelta::default()), None);
    }

    #[test]
    fn compute_fg_fps_separates_native_and_never_fabricates_when_inactive() {
        assert_eq!(compute_fg_fps(18.0, 0, 0, 0), (None, None));
        assert_eq!(compute_fg_fps(18.0, 100, 100, 0), (None, None));
        assert_eq!(compute_fg_fps(0.0, 100, 200, 100), (None, None));
        assert_eq!(compute_fg_fps(f64::NAN, 100, 200, 100), (None, None));
        // Full 2x generation.
        let (gen_fps, disp) = compute_fg_fps(18.0, 100, 200, 100);
        assert!((gen_fps.unwrap() - 18.0).abs() < 1e-6);
        assert!((disp.unwrap() - 36.0).abs() < 1e-6);
        // Partial generation (e.g. 50 of 100 frames generated 2x).
        let (gen_p, disp_p) = compute_fg_fps(20.0, 100, 150, 50);
        assert!((gen_p.unwrap() - 10.0).abs() < 1e-6);
        assert!((disp_p.unwrap() - 30.0).abs() < 1e-6);
    }

    #[test]
    fn classify_session_phase_covers_all_states() {
        assert_eq!(classify_session_phase(0, 0, 0, Some(false), Some(false), Some(false)), "unknown");
        // Missing pause/menu observation MUST report unknown, never steady_gameplay.
        assert_eq!(classify_session_phase(300, 0, 300, Some(false), None, Some(false)), "unknown");
        assert_eq!(classify_session_phase(300, 0, 300, Some(false), Some(false), None), "unknown");
        assert_eq!(classify_session_phase(300, 0, 300, Some(false), Some(false), Some(false)), "steady_gameplay");
        assert_eq!(classify_session_phase(300, 300, 0, Some(false), None, Some(false)), "loading");
        assert_eq!(classify_session_phase(300, 10, 290, Some(false), None, Some(false)), "mixed");
        assert_eq!(classify_session_phase(300, 0, 300, Some(true), None, Some(false)), "settings_transition");
        assert_eq!(classify_session_phase(300, 0, 300, Some(false), Some(true), Some(false)), "pause");
        assert_eq!(classify_session_phase(300, 0, 300, Some(false), None, Some(true)), "menu");
        assert_eq!(classify_session_phase(300, 0, 300, Some(true), None, Some(true)), "mixed");

        record_frame_pacing_owner(LimiterOwner::XessFgProxy);
        assert_eq!(frame_pacing_owner(), "xess_fg_proxy");
        record_frame_pacing_owner(LimiterOwner::ReflexLimit);
        assert_eq!(frame_pacing_owner(), "reflex_limit");
        record_frame_pacing_owner(LimiterOwner::EngineFlipPacer);
        assert_eq!(frame_pacing_owner(), "engine_flip_pacer");
    }

    #[test]
    fn telemetry_and_policy_authority_are_independent() {
        // Explicit EXJIN_TELEMETRY=0 turns telemetry off even in experimental/observe modes.
        assert!(!resolve_telemetry_enabled(Some("0"), Some("experimental"), None));
        assert!(!resolve_telemetry_enabled(Some("off"), Some("observe"), None));
        // Explicit EXJIN_TELEMETRY=1 turns telemetry on even when EXJIN_MODE=off.
        assert!(resolve_telemetry_enabled(Some("1"), Some("off"), None));
        // Unset EXJIN_TELEMETRY preserves legacy coupling to EXJIN_MODE.
        assert!(!resolve_telemetry_enabled(None, Some("off"), None));
        assert!(resolve_telemetry_enabled(None, Some("observe"), None));
        assert!(resolve_telemetry_enabled(None, Some("experimental"), None));
        assert!(!resolve_telemetry_enabled(None, None, None));
        assert!(resolve_telemetry_enabled(None, None, Some("advisory")));
    }

    #[test]
    fn settings_acks_session_id_and_release_empty_heaps_trim() {
        assert!(session_id().starts_with("sess-"));
        assert!(!build_fingerprint().is_empty());
        record_setting_ack("frame_pacing", "off;inject=1");
        record_setting_ack_state("stream_policy", "deadline", SettingAckState::Applied);
        record_setting_ack_state("upscaler", "1", SettingAckState::PendingReset);
        record_setting_ack_state("texture_sharpness", "2", SettingAckState::PendingRestart);
        record_setting_ack_state("rain_fix", "1", SettingAckState::Unsupported);
        record_setting_ack_state("draw_scale", "0.8", SettingAckState::Received);
        let acks = settings_acks_snapshot();
        let find = |key: &str| acks.iter().find(|(k, _)| k == key).unwrap().1.as_str();
        assert_eq!(find("frame_pacing"), "offinject1@applied");
        assert_eq!(find("stream_policy"), "deadline@applied");
        assert_eq!(find("upscaler"), "1@pending_reset");
        assert_eq!(find("texture_sharpness"), "2@pending_restart");
        assert_eq!(find("rain_fix"), "1@unsupported");
        assert_eq!(find("draw_scale"), "0.8@received");
        // Strict Off / Observe non-mutation proof for every reclamation gate.
        for non_exp in [ControllerMode::Off, ControllerMode::Observe] {
            assert!(!should_trim_read_pool(non_exp, MemoryAction::ReleaseEmptyHeaps, Some(256), Some(256)));
            assert!(!should_release_empty_heaps(non_exp, MemoryAction::ReleaseEmptyHeaps, Some(256), Some(256)));
            assert_eq!(budget_overrides_for_mode(non_exp, 2, 32), (None, None));
        }
        assert!(should_trim_read_pool(ControllerMode::Experimental, MemoryAction::ReleaseEmptyHeaps, None, None));
        assert!(should_release_empty_heaps(ControllerMode::Experimental, MemoryAction::ReleaseEmptyHeaps, None, None));
        // Written and Effective states plus monotonic seq on distinct updates.
        let seq0 = settings_ack_seq();
        record_setting_ack_state("vsync", "1", SettingAckState::Written);
        let seq1 = settings_ack_seq();
        assert!(seq1 > seq0);
        record_setting_ack_state("vsync", "1", SettingAckState::Written);
        assert_eq!(settings_ack_seq(), seq1, "unchanged ack must not bump seq");
        record_setting_ack_state("vsync", "1", SettingAckState::Effective);
        assert!(settings_ack_seq() > seq1);
        let acks2 = settings_acks_snapshot();
        assert!(acks2.iter().any(|(k, v)| k == "vsync" && v == "1@effective"));
    }

    #[test]
    fn reclaim_cooldown_and_stream_ewma_prevent_thrashing() {
        let t0 = Instant::now();
        assert!(reclaim_cooldown_ready(None, t0));
        assert!(!reclaim_cooldown_ready(Some(t0), t0 + Duration::from_millis(500)));
        assert!(reclaim_cooldown_ready(Some(t0), t0 + RECLAIM_COOLDOWN));
        // Asymmetric EWMA brakes faster on slow frames than it recovers on fast frames.
        let base = smooth_frame_p50_us(None, 20_000);
        assert_eq!(base, 20_000.0);
        let slowed = smooth_frame_p50_us(Some(base), 60_000);
        assert_eq!(slowed, 40_000.0); // alpha = 0.5
        let recovered = smooth_frame_p50_us(Some(slowed), 20_000);
        assert_eq!(recovered, 35_000.0); // alpha = 0.25
    }
}
