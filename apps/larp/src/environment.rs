//! Independently authored runtime weather and time-of-day control for EXJIN.
//!
//! Uses only verified build `1.0.2.1` hook/table addresses from
//! `larp_game::hooks::Hooks::weather` and `crate::rain`:
//! - Weather categories are discovered dynamically from the title's live loaded
//!   weather-type table by verified `joaat` kind hashes (never guessed indices).
//! - Missing categories (for example, `fog` if absent in the loaded table) and
//!   unsupported builds report `SettingAckState::Unsupported` without writing
//!   to title memory.
//! - Default settings (`dynamic`, `auto`, `freeze=0`) perform zero writes and
//!   zero locks on the steady-state weather tick.
//! - Active overrides yield automatically during story missions/cutscenes and
//!   restore the snapshotted original values before saves (when `weather.rs`
//!   hooks are installed) so saves are never permanently altered.
//! - Time-of-day shifts use `time_offset` (fraction of day in `[0.0, 1.0)`)
//!   rather than mutating `clock` or `clock_paused_flag`, avoiding conflicts
//!   with mission timers. Visual sun/sky linkage to `time_offset` on build
//!   `1.0.2.1` requires Windows GPU verification, so applied writes report
//!   `SettingAckState::Written` rather than `Effective`.
//!
//! Note on post-processing intensity controls: bloom, glare, lens-flare,
//! light-scattering, and volumetric-fog intensity sliders are NOT exposed here
//! because `crates/larp-shader/src/emit/postfx.rs` and `shaders/replace/**`
//! are pinned by `v072_cache_compat` and lack modifiable per-frame intensity
//! root constants.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use larp_game::hooks::Weather;
use larp_gpu::exjin::{SettingAckState, record_setting_ack_state};

/// Executable BLAKE3 for the verified `1.0.2.1` weather/clock layout.
const IMAGE: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

/// Base weather types occupy indices `0..FIRST_CYCLE_TYPE`; cycle variants follow.
const FIRST_CYCLE_TYPE: usize = 17;

/// Minimum `time_offset` delta (fraction of day, ~8.6s) before rewriting.
const TIME_OFFSET_EPS: f32 = 1e-4;
/// Explicit changes use a tighter tolerance than continuous clock holding.
const TIME_REQUEST_EPS: f32 = 1e-5;

/// Supported runtime weather override categories.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum WeatherMode {
    #[default]
    Dynamic = 0,
    Clear = 1,
    Cloudy = 2,
    Overcast = 3,
    Rain = 4,
    Storm = 5,
    Fog = 6,
}

impl WeatherMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dynamic => "dynamic",
            Self::Clear => "clear",
            Self::Cloudy => "cloudy",
            Self::Overcast => "overcast",
            Self::Rain => "rain",
            Self::Storm => "storm",
            Self::Fog => "fog",
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Clear,
            2 => Self::Cloudy,
            3 => Self::Overcast,
            4 => Self::Rain,
            5 => Self::Storm,
            6 => Self::Fog,
            _ => Self::Dynamic,
        }
    }

    pub fn parse(raw: Option<&str>) -> Option<Self> {
        let Some(raw) = raw else {
            return Some(Self::Dynamic);
        };
        let s = raw.trim().to_ascii_lowercase();
        match s.as_str() {
            "" | "dynamic" | "original" | "auto" | "default" => Some(Self::Dynamic),
            "clear" | "sunny" | "extrasunny" => Some(Self::Clear),
            "cloudy" | "clouds" => Some(Self::Cloudy),
            "overcast" => Some(Self::Overcast),
            "rain" | "drizzle" | "shower" | "showers" => Some(Self::Rain),
            "storm" | "thunderstorm" | "thunder" => Some(Self::Storm),
            "fog" | "foggy" | "mist" | "haze" => Some(Self::Fog),
            _ => None,
        }
    }
}

/// Supported runtime time-of-day modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum TimeMode {
    #[default]
    Auto = 0,
    Morning = 1,
    Afternoon = 2,
    Sunset = 3,
    Night = 4,
    Custom = 5,
}

impl TimeMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Morning => "morning",
            Self::Afternoon => "afternoon",
            Self::Sunset => "sunset",
            Self::Night => "night",
            Self::Custom => "custom",
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Morning,
            2 => Self::Afternoon,
            3 => Self::Sunset,
            4 => Self::Night,
            5 => Self::Custom,
            _ => Self::Auto,
        }
    }

    pub fn parse(raw: Option<&str>) -> Option<Self> {
        let Some(raw) = raw else {
            return Some(Self::Auto);
        };
        let s = raw.trim().to_ascii_lowercase();
        match s.as_str() {
            "" | "auto" | "original" | "dynamic" | "default" => Some(Self::Auto),
            "morning" => Some(Self::Morning),
            "afternoon" => Some(Self::Afternoon),
            "sunset" => Some(Self::Sunset),
            "night" => Some(Self::Night),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    /// Target hour in `[0.0, 24.0)` for this mode (`None` for `Auto`).
    pub fn target_hour(self, custom_hour: f32) -> Option<f32> {
        match self {
            Self::Auto => None,
            Self::Morning => Some(8.0),
            Self::Afternoon => Some(14.0),
            Self::Sunset => Some(18.5),
            Self::Night => Some(22.5),
            Self::Custom => Some(sanitize_hour(custom_hour)),
        }
    }
}

/// Sanitize a custom 24-hour clock input into `[0.0, 23.999]`.
pub fn sanitize_hour(hour: f32) -> f32 {
    if hour.is_finite() {
        hour.clamp(0.0, 23.999)
    } else {
        12.0
    }
}

/// Parse `EXJIN_TIME_HOUR` (`0.0..=23.999`, defaulting to `12.0`).
pub fn parse_time_hour(raw: Option<&str>) -> f32 {
    raw.and_then(|s| s.trim().parse::<f32>().ok())
        .map(sanitize_hour)
        .unwrap_or(12.0)
}

/// Parse `EXJIN_TIME_FREEZE` (`1`/`on`/`true`/`yes` enable; default `false`).
pub fn parse_bool_flag(raw: Option<&str>) -> bool {
    raw.is_some_and(|s| {
        matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "1" | "on" | "true" | "yes"
        )
    })
}

/// Lowercase ASCII Jenkins one-at-a-time hash (verified 12/12 against `crate::rain`).
pub const fn joaat_ascii_lower(s: &str) -> u32 {
    let bytes = s.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < bytes.len() {
        let mut b = bytes[i];
        if b >= b'A' && b <= b'Z' {
            b += 32;
        }
        h = h.wrapping_add(b as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h = h.wrapping_add(h << 15);
    h
}

/// Candidate kind-name hashes per weather category in priority order.
/// Entries marked `(verified)` match constants already tested in `crate::rain`.
const CLEAR_HASHES: &[u32] = &[
    joaat_ascii_lower("sunny"), // 0x614A_1F91 (verified in rain.rs)
    joaat_ascii_lower("extrasunny"),
    joaat_ascii_lower("clear"),
    joaat_ascii_lower("clearsky"),
];

const CLOUDY_HASHES: &[u32] = &[
    joaat_ascii_lower("cloudy"),
    joaat_ascii_lower("clouds"),
    joaat_ascii_lower("partlycloudy"),
    joaat_ascii_lower("mostlycloudy"),
];

const OVERCAST_HASHES: &[u32] = &[joaat_ascii_lower("overcast")];

const RAIN_HASHES: &[u32] = &[
    joaat_ascii_lower("rain"), // 0x54A6_9840 (verified in rain.rs)
    joaat_ascii_lower("shower"), // 0xE726_79D5 (verified in rain.rs)
    joaat_ascii_lower("showers"), // 0x031E_5073 (verified in rain.rs)
    joaat_ascii_lower("drizzle"), // 0x995C_7F44 (verified in rain.rs)
    joaat_ascii_lower("heavyrain"), // 0x7D71_0BF6 (verified in rain.rs)
];

const STORM_HASHES: &[u32] = &[
    joaat_ascii_lower("thunderstorm"), // 0x7C1C_4A13 (verified in rain.rs)
    joaat_ascii_lower("tropicalstorm"), // 0x6515_D1FA (verified in rain.rs)
    joaat_ascii_lower("hurricane"), // 0x320D_0951 (verified in rain.rs)
    joaat_ascii_lower("thunderlightning"), // 0x606D_FA69 (verified in rain.rs)
    joaat_ascii_lower("heavyshower"), // 0xE7CB_5783 (verified in rain.rs)
];

const FOG_HASHES: &[u32] = &[
    joaat_ascii_lower("fog"),
    joaat_ascii_lower("foggy"),
    joaat_ascii_lower("smog"),
    joaat_ascii_lower("mist"),
    joaat_ascii_lower("haze"),
];

/// Dynamically discovered weather-type indices from the title's live table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiscoveredWeather {
    pub clear: Option<i32>,
    pub cloudy: Option<i32>,
    pub overcast: Option<i32>,
    pub rain: Option<i32>,
    pub storm: Option<i32>,
    pub fog: Option<i32>,
}

impl DiscoveredWeather {
    /// Discover supported category indices from `(index, kind_hash)` pairs.
    /// Prefers base types (`index < FIRST_CYCLE_TYPE`) and earlier priority hashes.
    pub fn from_entries(entries: &[(usize, u32)]) -> Self {
        let pick = |hashes: &[u32]| -> Option<i32> {
            // Pass 1: canonical base types in priority order.
            for &want in hashes {
                if let Some(&(idx, _)) = entries
                    .iter()
                    .find(|&&(idx, kind)| idx < FIRST_CYCLE_TYPE && kind == want)
                {
                    return i32::try_from(idx).ok();
                }
            }
            // Pass 2: cycle variants in priority order.
            for &want in hashes {
                if let Some(&(idx, _)) = entries.iter().find(|&&(_, kind)| kind == want) {
                    return i32::try_from(idx).ok();
                }
            }
            None
        };
        Self {
            clear: pick(CLEAR_HASHES),
            cloudy: pick(CLOUDY_HASHES),
            overcast: pick(OVERCAST_HASHES),
            rain: pick(RAIN_HASHES),
            storm: pick(STORM_HASHES),
            fog: pick(FOG_HASHES),
        }
    }

    pub fn index_for(self, mode: WeatherMode) -> Option<i32> {
        match mode {
            WeatherMode::Dynamic => None,
            WeatherMode::Clear => self.clear,
            WeatherMode::Cloudy => self.cloudy,
            WeatherMode::Overcast => self.overcast,
            WeatherMode::Rain => self.rain,
            WeatherMode::Storm => self.storm,
            WeatherMode::Fog => self.fog,
        }
    }
}

/// Desired runtime environment configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
struct EnvRequest {
    weather: WeatherMode,
    time_mode: TimeMode,
    custom_hour: f32,
    freeze: bool,
}

impl EnvRequest {
    fn is_default(self) -> bool {
        self.weather == WeatherMode::Dynamic && self.time_mode == TimeMode::Auto && !self.freeze
    }

    fn time_key(self) -> (TimeMode, u32, bool) {
        let hour_bits = if self.time_mode == TimeMode::Custom {
            hour_key(self.custom_hour)
        } else {
            0
        };
        (self.time_mode, hour_bits, self.freeze)
    }
}

/// Live weather/clock globals snapshotted before applying an override.
#[derive(Clone, Copy, Debug, PartialEq)]
struct WeatherBaseline {
    force_type_idx: i32,
    override_type_idx: i32,
    freeze_weather: u8,
}

/// Complete observed globals relevant to `EnvController`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ObservedGlobals {
    weather: WeatherBaseline,
    over_type_idx: i32,
    time_offset: f32,
    clock_frac: Option<f32>,
    mission_or_cutscene: bool,
}

/// Concrete memory operations planned by `EnvController`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct EnvPlan {
    write_weather: Option<WeatherBaseline>,
    clear_forced_call: bool,
    write_time_offset: Option<f32>,
    weather_ack: Option<(WeatherMode, SettingAckState)>,
    time_ack: Option<(TimeMode, f32, bool, SettingAckState)>,
}

/// Pure, unit-testable state machine governing snapshots, mission yields,
/// save isolation, and time-offset freeze/shift behavior.
#[derive(Default)]
struct EnvController {
    weather_baseline: Option<WeatherBaseline>,
    time_baseline: Option<f32>,
    applied_time_key: Option<(TimeMode, u32, bool)>,
    computed_time_offset: Option<f32>,
    freeze_anchor_frac: Option<f32>,
    last_table_root: (usize, u32),
    discovered: DiscoveredWeather,
    table_scanned: bool,
    logged_unsupported_weather: Option<WeatherMode>,
    last_logged_time_key: Option<(TimeMode, u32, bool)>,
    save_suspended: bool,
    last_ack_key: Option<(u64, Option<(WeatherMode, SettingAckState)>, Option<(TimeMode, u32, bool, SettingAckState)>)>,
}

fn hour_key(hour: f32) -> u32 {
    ((sanitize_hour(hour) * 1000.0).round() as u32).min(23_999)
}

fn wrap_unit(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let m = x.rem_euclid(1.0);
    if m >= 1.0 { 0.0 } else { m }
}

fn circular_unit_diff(a: f32, b: f32) -> f32 {
    let d = (wrap_unit(a) - wrap_unit(b)).abs();
    d.min(1.0 - d)
}

impl EnvController {
    fn remember_ack(&mut self, revision: u64, plan: &EnvPlan) -> bool {
        // A repeated UI request is still a new acknowledgement transaction.
        // Do not leave it stuck at Received because the plan matches the last
        // one; the revision distinguishes requests without forcing more writes.
        let key = (revision, plan.weather_ack, plan.time_ack
            .map(|(tm, h, freeze, state)| (tm, hour_key(h), freeze, state)));
        if self.last_ack_key == Some(key) {
            false
        } else {
            self.last_ack_key = Some(key);
            true
        }
    }

    fn owns_weather_lock(&self) -> bool {
        self.weather_baseline.is_some()
    }

    fn on_load(&mut self) {
        // Forget pre-load baselines so the newly loaded save is authoritative.
        self.weather_baseline = None;
        self.time_baseline = None;
        self.applied_time_key = None;
        self.computed_time_offset = None;
        self.freeze_anchor_frac = None;
        self.save_suspended = false;
        // A loaded world may have a different category table, even when the
        // previous lookup used the same request. Discard cached discovery.
        self.last_table_root = (0, 0);
        self.discovered = DiscoveredWeather::default();
        self.table_scanned = false;
        self.logged_unsupported_weather = None;
        self.last_logged_time_key = None;
        self.last_ack_key = None;
    }

    fn before_save(&mut self) -> EnvPlan {
        self.save_suspended = true;
        self.restore_all_plan()
    }

    fn after_save(&mut self) {
        self.save_suspended = false;
        self.applied_time_key = None;
        self.computed_time_offset = None;
        self.freeze_anchor_frac = None;
        self.last_ack_key = None;
    }

    fn restore_weather_plan(&mut self) -> (Option<WeatherBaseline>, bool) {
        if let Some(base) = self.weather_baseline.take() {
            let need_clear = base.force_type_idx < 0 && base.override_type_idx < 0;
            (Some(base), need_clear)
        } else {
            (None, false)
        }
    }

    fn restore_time_plan(&mut self) -> Option<f32> {
        self.applied_time_key = None;
        self.computed_time_offset = None;
        self.freeze_anchor_frac = None;
        self.last_logged_time_key = None;
        self.time_baseline.take()
    }

    fn restore_all_plan(&mut self) -> EnvPlan {
        let (write_weather, clear_forced_call) = self.restore_weather_plan();
        let write_time_offset = self.restore_time_plan();
        EnvPlan {
            write_weather,
            clear_forced_call,
            write_time_offset,
            weather_ack: None,
            time_ack: None,
        }
    }

    fn step(&mut self, req: EnvRequest, obs: ObservedGlobals) -> EnvPlan {
        if self.save_suspended {
            return EnvPlan::default();
        }
        if obs.mission_or_cutscene {
            let mut plan = self.restore_all_plan();
            plan.weather_ack = Some((
                req.weather,
                if req.weather == WeatherMode::Dynamic {
                    SettingAckState::Applied
                } else {
                    SettingAckState::PendingReset
                },
            ));
            let time_active = req.time_mode != TimeMode::Auto || req.freeze;
            plan.time_ack = Some((
                req.time_mode,
                sanitize_hour(req.custom_hour),
                req.freeze,
                if time_active {
                    SettingAckState::PendingReset
                } else {
                    SettingAckState::Applied
                },
            ));
            return plan;
        }

        let mut plan = EnvPlan::default();

        // --- Weather ---
        if req.weather == WeatherMode::Dynamic {
            let (w, clear) = self.restore_weather_plan();
            plan.write_weather = w;
            plan.clear_forced_call = clear;
            self.logged_unsupported_weather = None;
            plan.weather_ack = Some((WeatherMode::Dynamic, SettingAckState::Applied));
        } else if let Some(target_idx) = self.discovered.index_for(req.weather) {
            self.logged_unsupported_weather = None;
            if self.weather_baseline.is_none() {
                self.weather_baseline = Some(obs.weather);
            }
            let desired = WeatherBaseline {
                force_type_idx: target_idx,
                override_type_idx: target_idx,
                freeze_weather: 1,
            };
            if obs.weather != desired {
                plan.write_weather = Some(desired);
            }
            plan.weather_ack = Some((req.weather, SettingAckState::Written));
        } else {
            let (w, clear) = self.restore_weather_plan();
            plan.write_weather = w;
            plan.clear_forced_call = clear;
            let state = if self.table_scanned {
                SettingAckState::Unsupported
            } else {
                SettingAckState::Received
            };
            plan.weather_ack = Some((req.weather, state));
        }

        // --- Time-of-day ---
        let time_active = req.time_mode != TimeMode::Auto || req.freeze;
        if !time_active {
            plan.write_time_offset = self.restore_time_plan();
            plan.time_ack = Some((
                TimeMode::Auto,
                sanitize_hour(req.custom_hour),
                false,
                SettingAckState::Applied,
            ));
        } else {
            // Weather, mission yields, and reset are independent of the
            // clock. A temporarily unavailable clock must not block them;
            // wait for valid time data before taking a baseline or writing.
            let Some(clock_frac) = obs.clock_frac.filter(|c| c.is_finite() && (0.0..1.0).contains(c))
                .filter(|_| obs.time_offset.is_finite()) else {
                plan.time_ack = Some((
                    req.time_mode,
                    sanitize_hour(req.custom_hour),
                    req.freeze,
                    SettingAckState::Received,
                ));
                return plan;
            };
            if self.time_baseline.is_none() {
                self.time_baseline = Some(obs.time_offset);
            }
            let key = req.time_key();
            let changed = self.applied_time_key != Some(key);
            let epsilon = if changed { TIME_REQUEST_EPS } else { TIME_OFFSET_EPS };
            if req.freeze {
                let target_frac = if let Some(h) = req.time_mode.target_hour(req.custom_hour) {
                    self.freeze_anchor_frac = Some(wrap_unit(h / 24.0));
                    wrap_unit(h / 24.0)
                } else if self.applied_time_key != Some(key) {
                    let anchor = wrap_unit(clock_frac + obs.time_offset);
                    self.freeze_anchor_frac = Some(anchor);
                    anchor
                } else {
                    self.freeze_anchor_frac
                        .unwrap_or_else(|| wrap_unit(clock_frac + obs.time_offset))
                };
                let desired = wrap_unit(target_frac - clock_frac);
                if circular_unit_diff(obs.time_offset, desired) > epsilon {
                    plan.write_time_offset = Some(desired);
                }
                self.applied_time_key = Some(key);
                self.computed_time_offset = Some(desired);
            } else {
                self.freeze_anchor_frac = None;
                let desired = if self.applied_time_key != Some(key) || self.computed_time_offset.is_none() {
                    let target_frac = wrap_unit(
                        req.time_mode
                            .target_hour(req.custom_hour)
                            .unwrap_or(12.0)
                            / 24.0,
                    );
                    let off = wrap_unit(target_frac - clock_frac);
                    self.applied_time_key = Some(key);
                    self.computed_time_offset = Some(off);
                    off
                } else {
                    self.computed_time_offset.unwrap_or(0.0)
                };
                if circular_unit_diff(obs.time_offset, desired) > epsilon {
                    plan.write_time_offset = Some(desired);
                }
            }
            plan.time_ack = Some((
                req.time_mode,
                sanitize_hour(req.custom_hour),
                req.freeze,
                SettingAckState::Written,
            ));
        }

        plan
    }
}

// ---------------------------------------------------------------------------
// Live title binding & global controls
// ---------------------------------------------------------------------------

struct EnvSite {
    base: usize,
    w: Weather,
    save_hooks_active: bool,
}

static SITE: OnceLock<EnvSite> = OnceLock::new();
static CONTROLLER: Mutex<EnvController> = Mutex::new(EnvController {
    weather_baseline: None,
    time_baseline: None,
    applied_time_key: None,
    computed_time_offset: None,
    freeze_anchor_frac: None,
    last_table_root: (0, 0),
    discovered: DiscoveredWeather {
        clear: None,
        cloudy: None,
        overcast: None,
        rain: None,
        storm: None,
        fog: None,
    },
    table_scanned: false,
    logged_unsupported_weather: None,
    last_logged_time_key: None,
    save_suspended: false,
    last_ack_key: None,
});

// Lock-free requested state (read first on every weather tick).
static REQ_WEATHER: AtomicU8 = AtomicU8::new(0);
static REQUEST_REVISION: AtomicU64 = AtomicU64::new(0);
// Mode and hour are one transaction: a tick cannot see a mode from one
// request and a custom hour from another.
static REQ_TIME: AtomicU64 = AtomicU64::new(0x4140_0000); // Auto, 12.0f32

fn pack_time(mode: TimeMode, hour: f32) -> u64 {
    ((mode as u64) << 32) | u64::from(sanitize_hour(hour).to_bits())
}

fn unpack_time(value: u64) -> (TimeMode, f32) {
    (TimeMode::from_u8((value >> 32) as u8), sanitize_hour(f32::from_bits(value as u32)))
}
static REQ_TIME_FREEZE: AtomicBool = AtomicBool::new(false);
static OWNS_WEATHER_LOCK: AtomicBool = AtomicBool::new(false);
static ACTIVE_OVERRIDE: AtomicBool = AtomicBool::new(false);

fn current_request() -> EnvRequest {
    let (time_mode, custom_hour) = unpack_time(REQ_TIME.load(Ordering::Relaxed));
    EnvRequest {
        weather: WeatherMode::from_u8(REQ_WEATHER.load(Ordering::Relaxed)),
        time_mode,
        custom_hour,
        freeze: REQ_TIME_FREEZE.load(Ordering::Relaxed),
    }
}

/// True when EXJIN currently holds an explicit player weather lock.
/// `weather.rs` checks this so Fix 7's 120s watchdog never releases user intent.
pub fn owns_weather_lock() -> bool {
    OWNS_WEATHER_LOCK.load(Ordering::Relaxed)
}

/// Live capability snapshot for launcher/F10 UI honesty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnvCapabilities {
    pub build_supported: bool,
    pub save_hooks_active: bool,
    pub table_scanned: bool,
    pub discovered: DiscoveredWeather,
}

/// Returns current live weather/time capabilities without modifying title memory.
pub fn capabilities() -> EnvCapabilities {
    let Some(site) = SITE.get() else {
        return EnvCapabilities::default();
    };
    let (table_scanned, discovered) = CONTROLLER
        .try_lock()
        .map(|c| (c.table_scanned, c.discovered))
        .unwrap_or((false, DiscoveredWeather::default()));
    EnvCapabilities {
        build_supported: true,
        save_hooks_active: site.save_hooks_active,
        table_scanned,
        discovered,
    }
}

/// Live setter for weather override (`Dynamic` restores the original schedule).
pub fn set_weather(mode: WeatherMode) {
    REQ_WEATHER.store(mode as u8, Ordering::Relaxed);
    let state = if SITE.get().is_none() {
        SettingAckState::Unsupported
    } else if mode == WeatherMode::Dynamic && !OWNS_WEATHER_LOCK.load(Ordering::Relaxed) {
        SettingAckState::Applied
    } else {
        SettingAckState::Received
    };
    record_setting_ack_state("env_weather", mode.as_str(), state);
    REQUEST_REVISION.fetch_add(1, Ordering::Release);
}

/// Live setter for time-of-day mode and optional custom hour.
pub fn set_time(mode: TimeMode, custom_hour: f32) {
    let clamped = sanitize_hour(custom_hour);
    REQ_TIME.store(pack_time(mode, clamped), Ordering::Relaxed);
    let idle = !ACTIVE_OVERRIDE.load(Ordering::Relaxed);
    let state = if SITE.get().is_none() {
        SettingAckState::Unsupported
    } else if mode == TimeMode::Auto && !REQ_TIME_FREEZE.load(Ordering::Relaxed) && idle {
        SettingAckState::Applied
    } else {
        SettingAckState::Received
    };
    let hour_state = if SITE.get().is_none() {
        SettingAckState::Unsupported
    } else if mode == TimeMode::Custom {
        state
    } else {
        SettingAckState::Applied
    };
    record_setting_ack_state("env_time_mode", mode.as_str(), state);
    record_setting_ack_state("env_time_hour", format!("{clamped:.3}"), hour_state);
    REQUEST_REVISION.fetch_add(1, Ordering::Release);
}

/// Live setter for time freeze (via continuous `time_offset` holding).
pub fn set_time_freeze(freeze: bool) {
    REQ_TIME_FREEZE.store(freeze, Ordering::Relaxed);
    let state = if SITE.get().is_none() {
        SettingAckState::Unsupported
    } else if !freeze && !ACTIVE_OVERRIDE.load(Ordering::Relaxed) {
        SettingAckState::Applied
    } else {
        SettingAckState::Received
    };
    record_setting_ack_state("env_time_freeze", if freeze { "1" } else { "0" }, state);
    REQUEST_REVISION.fetch_add(1, Ordering::Release);
}

/// Reset all environmental overrides to Original/Dynamic/Automatic.
pub fn reset_all() {
    set_weather(WeatherMode::Dynamic);
    set_time_freeze(false);
    set_time(TimeMode::Auto, 12.0);
}

fn load_env_defaults() {
    let raw_weather = std::env::var("EXJIN_WEATHER").ok();
    let weather = match WeatherMode::parse(raw_weather.as_deref()) {
        Some(m) => m,
        None => {
            tracing::warn!(
                value = ?raw_weather,
                "environment: unrecognized EXJIN_WEATHER; keeping dynamic"
            );
            WeatherMode::Dynamic
        }
    };
    let raw_time = std::env::var("EXJIN_TIME").ok();
    let time_mode = match TimeMode::parse(raw_time.as_deref()) {
        Some(m) => m,
        None => {
            tracing::warn!(
                value = ?raw_time,
                "environment: unrecognized EXJIN_TIME; keeping auto"
            );
            TimeMode::Auto
        }
    };
    let hour = parse_time_hour(std::env::var("EXJIN_TIME_HOUR").ok().as_deref());
    let freeze = parse_bool_flag(std::env::var("EXJIN_TIME_FREEZE").ok().as_deref());

    REQ_WEATHER.store(weather as u8, Ordering::Relaxed);
    REQ_TIME.store(pack_time(time_mode, hour), Ordering::Relaxed);
    REQ_TIME_FREEZE.store(freeze, Ordering::Relaxed);
}

fn publish_acks(req: EnvRequest, plan: &EnvPlan) {
    if let Some((w, state)) = plan.weather_ack {
        record_setting_ack_state("env_weather", w.as_str(), state);
    }
    if let Some((tm, hour, freeze, state)) = plan.time_ack {
        record_setting_ack_state("env_time_mode", tm.as_str(), state);
        let hour_state = if tm == TimeMode::Custom {
            state
        } else {
            SettingAckState::Applied
        };
        record_setting_ack_state("env_time_hour", format!("{hour:.3}"), hour_state);
        let freeze_state = if freeze {
            state
        } else {
            SettingAckState::Applied
        };
        record_setting_ack_state("env_time_freeze", if freeze { "1" } else { "0" }, freeze_state);
    } else {
        if plan.weather_ack.is_none() {
            let st = if req.weather == WeatherMode::Dynamic {
                SettingAckState::Applied
            } else {
                SettingAckState::Received
            };
            record_setting_ack_state("env_weather", req.weather.as_str(), st);
        }
        if plan.time_ack.is_none() {
            let active = req.time_mode != TimeMode::Auto || req.freeze;
            let st = if active {
                SettingAckState::Received
            } else {
                SettingAckState::Applied
            };
            record_setting_ack_state("env_time_mode", req.time_mode.as_str(), st);
            record_setting_ack_state(
                "env_time_hour",
                format!("{:.3}", sanitize_hour(req.custom_hour)),
                if req.time_mode == TimeMode::Custom {
                    SettingAckState::Received
                } else {
                    SettingAckState::Applied
                },
            );
            record_setting_ack_state(
                "env_time_freeze",
                if req.freeze { "1" } else { "0" },
                if req.freeze {
                    SettingAckState::Received
                } else {
                    SettingAckState::Applied
                },
            );
        }
    }
}

fn valid_site(base: usize, size: usize, w: &Weather) -> bool {
    let g = &w.globals;
    let fields = [
        (g.on_mission_flag, 1usize),
        (g.atmos_preset_mgr_ptr, 8),
        (g.force_type_idx, 4),
        (g.override_type_idx, 4),
        (g.freeze_weather, 1),
        (g.over_type_idx, 4),
        (g.time_offset, 4),
        (g.clock, 32),
    ];
    base >= 0x10000
        && base.checked_add(size).is_some()
        && fields.into_iter().all(|(rva, len)| {
            rva.checked_add(len).is_some_and(|end| end <= size) && (base + rva).is_multiple_of(len.min(8))
        })
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DateTime {
    _weekday: i32,
    day: i32,
    month: i32,
    year: i32,
    hour: i32,
    minute: i32,
    second: i32,
    ms: i32,
}

fn clock_fraction(c: &DateTime) -> Option<f32> {
    let valid = (1970..2600).contains(&c.year)
        && (0..12).contains(&c.month)
        && (1..=31).contains(&c.day)
        && (0..24).contains(&c.hour)
        && (0..60).contains(&c.minute)
        && (0..60).contains(&c.second);
    if !valid {
        return None;
    }
    let h = c.hour as f32
        + (c.minute as f32) / 60.0
        + (c.second as f32) / 3600.0
        + (c.ms.clamp(0, 999) as f32) / 3_600_000.0;
    Some(wrap_unit(h / 24.0))
}

/// # Safety
/// `addr` must be readable for `T`.
unsafe fn read_u<T: Copy>(addr: usize) -> T {
    unsafe { (addr as *const T).read_unaligned() }
}

/// # Safety
/// `addr` must be writable for `T`.
unsafe fn write_u<T>(addr: usize, value: T) {
    unsafe { (addr as *mut T).write_unaligned(value) }
}

unsafe fn lock_script_mutex(site: &EnvSite) {
    let f: extern "system" fn(usize) =
        unsafe { std::mem::transmute(site.base + site.w.calls.lock_mutex) };
    f(site.base + site.w.globals.script_mutex);
}

unsafe fn unlock_script_mutex(site: &EnvSite) {
    let f: extern "system" fn(usize) =
        unsafe { std::mem::transmute(site.base + site.w.calls.unlock_mutex) };
    f(site.base + site.w.globals.script_mutex);
}

unsafe fn call_clear_forced_weather(site: &EnvSite) {
    let f: extern "system" fn() -> u64 =
        unsafe { std::mem::transmute(site.base + site.w.calls.clear_forced_weather) };
    f();
}

unsafe fn apply_plan(site: &EnvSite, over_type_idx: i32, plan: &EnvPlan) {
    if plan.write_weather.is_none() && !plan.clear_forced_call && plan.write_time_offset.is_none() {
        return;
    }
    let g = &site.w.globals;
    unsafe {
        lock_script_mutex(site);
        if let Some(wb) = plan.write_weather {
            write_u::<i32>(site.base + g.force_type_idx, wb.force_type_idx);
            write_u::<i32>(site.base + g.override_type_idx, wb.override_type_idx);
            write_u::<u8>(site.base + g.freeze_weather, wb.freeze_weather);
        }
        if plan.clear_forced_call && over_type_idx == -1 {
            call_clear_forced_weather(site);
        }
        if let Some(off) = plan.write_time_offset {
            write_u::<f32>(site.base + g.time_offset, wrap_unit(off));
        }
        unlock_script_mutex(site);
    }
}

/// Initialize environment control capability after `weather::install` and
/// `rain::install`. Does not place any detours of its own: it shares the
/// title's `update_dynamic` hook installed by `weather.rs` or `rain.rs`.
pub fn install(blake3_hex: &str, base: usize, size: usize, save_hooks_active: bool) {
    load_env_defaults();
    let req = current_request();

    let supported = if blake3_hex == IMAGE {
        larp_game::hooks::hooks(blake3_hex).and_then(|h| h.weather)
    } else {
        None
    };

    let Some(w) = supported else {
        record_setting_ack_state("env_weather", req.weather.as_str(), SettingAckState::Unsupported);
        record_setting_ack_state("env_time_mode", req.time_mode.as_str(), SettingAckState::Unsupported);
        record_setting_ack_state(
            "env_time_hour",
            format!("{:.2}", req.custom_hour),
            SettingAckState::Unsupported,
        );
        record_setting_ack_state(
            "env_time_freeze",
            if req.freeze { "1" } else { "0" },
            SettingAckState::Unsupported,
        );
        tracing::info!("environment: weather/time controls unavailable for this build");
        return;
    };

    if !valid_site(base, size, &w) {
        record_setting_ack_state("env_weather", req.weather.as_str(), SettingAckState::Unsupported);
        record_setting_ack_state("env_time_mode", req.time_mode.as_str(), SettingAckState::Unsupported);
        record_setting_ack_state(
            "env_time_hour",
            format!("{:.2}", req.custom_hour),
            SettingAckState::Unsupported,
        );
        record_setting_ack_state(
            "env_time_freeze",
            if req.freeze { "1" } else { "0" },
            SettingAckState::Unsupported,
        );
        tracing::warn!("environment: weather/time globals outside mapped image; controls disabled");
        return;
    }

    if !save_hooks_active {
        record_setting_ack_state("env_weather", req.weather.as_str(), SettingAckState::Unsupported);
        record_setting_ack_state("env_time_mode", req.time_mode.as_str(), SettingAckState::Unsupported);
        record_setting_ack_state(
            "env_time_hour",
            format!("{:.2}", req.custom_hour),
            SettingAckState::Unsupported,
        );
        record_setting_ack_state(
            "env_time_freeze",
            if req.freeze { "1" } else { "0" },
            SettingAckState::Unsupported,
        );
        tracing::info!(
            "environment: controls disabled because LARP_WEATHER_FIX=1 is not active (required for save/load isolation)"
        );
        return;
    }

    let _ = SITE.set(EnvSite {
        base,
        w,
        save_hooks_active,
    });
    larp_hle::settings::register_env_hooks(larp_hle::settings::EnvControlHooks {
        capabilities: || {
            let c = capabilities();
            let mut mask = 0u8;
            if c.discovered.clear.is_some() { mask |= 1 << 0; }
            if c.discovered.cloudy.is_some() { mask |= 1 << 1; }
            if c.discovered.overcast.is_some() { mask |= 1 << 2; }
            if c.discovered.rain.is_some() { mask |= 1 << 3; }
            if c.discovered.storm.is_some() { mask |= 1 << 4; }
            if c.discovered.fog.is_some() { mask |= 1 << 5; }
            larp_hle::settings::EnvCapabilitiesSnapshot {
                build_supported: c.build_supported,
                save_hooks_active: c.save_hooks_active,
                table_scanned: c.table_scanned,
                discovered_mask: mask,
            }
        },
        set_weather: |code| set_weather(WeatherMode::from_u8(code)),
        set_time: |mode, hour| set_time(TimeMode::from_u8(mode), hour),
        set_time_freeze,
    });
    ACTIVE_OVERRIDE.store(!req.is_default(), Ordering::Relaxed);
    publish_acks(req, &EnvPlan::default());
    tracing::info!(
        weather = req.weather.as_str(),
        time_mode = req.time_mode.as_str(),
        time_hour = req.custom_hour,
        time_freeze = req.freeze,
        save_hooks_active,
        "environment: build 1.0.2.1 runtime controls ready"
    );
}

/// # Safety
/// Must be called only synchronously on the title's weather thread immediately
/// after `update_dynamic` (and before `crate::rain::tick()`).
pub(crate) unsafe fn tick() {
    let Some(site) = SITE.get() else { return };
    let revision = REQUEST_REVISION.load(Ordering::Acquire);
    let req = current_request();
    if req.is_default() && !ACTIVE_OVERRIDE.load(Ordering::Relaxed) {
        return;
    }

    let g = &site.w.globals;
    let clk = unsafe { read_u::<DateTime>(site.base + g.clock) };
    let clock_frac = clock_fraction(&clk);
    let on_mission = unsafe { read_u::<u8>(site.base + g.on_mission_flag) } != 0;
    let atmos_mgr = unsafe { read_u::<usize>(site.base + g.atmos_preset_mgr_ptr) };
    let cutscene_presets = atmos_mgr != 0 && unsafe { crate::rain::has_active_atmos_presets(atmos_mgr) };

    let obs = ObservedGlobals {
        weather: WeatherBaseline {
            force_type_idx: unsafe { read_u::<i32>(site.base + g.force_type_idx) },
            override_type_idx: unsafe { read_u::<i32>(site.base + g.override_type_idx) },
            freeze_weather: unsafe { read_u::<u8>(site.base + g.freeze_weather) },
        },
        over_type_idx: unsafe { read_u::<i32>(site.base + g.over_type_idx) },
        time_offset: unsafe { read_u::<f32>(site.base + g.time_offset) },
        clock_frac,
        mission_or_cutscene: on_mission || cutscene_presets,
    };

    let (plan, ack_changed, table_log, unsupported_log, time_notice) = {
        let Ok(mut ctrl) = CONTROLLER.lock() else {
            return;
        };
        let mut table_log = None;
        if req.weather != WeatherMode::Dynamic {
            if let Some((root, count, entries)) =
                unsafe { crate::rain::discover_weather_kinds(site.base, ctrl.last_table_root) }
                && !entries.is_empty()
            {
                let discovered = DiscoveredWeather::from_entries(&entries);
                ctrl.last_table_root = (root, count);
                ctrl.discovered = discovered;
                ctrl.table_scanned = true;
                table_log = Some((count, discovered));
            }
        }
        let plan = ctrl.step(req, obs);
        let ack_changed = ctrl.remember_ack(revision, &plan);
        let owns = ctrl.owns_weather_lock();
        OWNS_WEATHER_LOCK.store(owns, Ordering::Relaxed);
        ACTIVE_OVERRIDE.store(owns || ctrl.time_baseline.is_some(), Ordering::Relaxed);

        let mut unsupported_log = None;
        if req.weather != WeatherMode::Dynamic
            && ctrl.table_scanned
            && ctrl.discovered.index_for(req.weather).is_none()
            && ctrl.logged_unsupported_weather != Some(req.weather)
        {
            ctrl.logged_unsupported_weather = Some(req.weather);
            unsupported_log = Some(req.weather);
        }

        let mut time_notice = None;
        let tkey = req.time_key();
        if plan.write_time_offset.is_some() && ctrl.last_logged_time_key != Some(tkey) {
            ctrl.last_logged_time_key = Some(tkey);
            time_notice = plan.write_time_offset;
        }
        (plan, ack_changed, table_log, unsupported_log, time_notice)
    };

    if let Some((count, d)) = table_log {
        tracing::info!(
            types = count,
            clear = ?d.clear,
            cloudy = ?d.cloudy,
            overcast = ?d.overcast,
            rain = ?d.rain,
            storm = ?d.storm,
            fog = ?d.fog,
            "environment: discovered live weather-type indices"
        );
    }
    if let Some(mode) = unsupported_log {
        tracing::warn!(
            weather = mode.as_str(),
            "environment: requested weather category not found in live table; left unchanged"
        );
    }
    if let Some(off) = time_notice {
        tracing::info!(
            time_mode = req.time_mode.as_str(),
            target_hour = ?req.time_mode.target_hour(req.custom_hour),
            time_freeze = req.freeze,
            time_offset = off,
            clock_frac = ?clock_frac,
            save_hooks_active = site.save_hooks_active,
            "environment: time_offset written (verify sun/sky angle on Windows build 1.0.2.1)"
        );
    }

    unsafe { apply_plan(site, obs.over_type_idx, &plan) };
    if ack_changed {
        publish_acks(req, &plan);
    }
}

/// Temporarily restore original weather/time globals before the title saves.
/// Called from `weather::hook_weather_clock_save`.
/// # Safety
/// Must be called on the title thread inside `hook_weather_clock_save`.
pub(crate) unsafe fn before_save() {
    let Some(site) = SITE.get() else { return };
    let over_type_idx = unsafe { read_u::<i32>(site.base + site.w.globals.over_type_idx) };
    let plan = {
        let Ok(mut ctrl) = CONTROLLER.lock() else {
            return;
        };
        if !ctrl.owns_weather_lock() && ctrl.time_baseline.is_none() {
            ctrl.save_suspended = true;
            return;
        }
        ctrl.before_save()
    };
    OWNS_WEATHER_LOCK.store(false, Ordering::Relaxed);
    unsafe { apply_plan(site, over_type_idx, &plan) };
}

/// Allow overrides to re-engage on the next weather tick after saving returns.
pub(crate) fn after_save() {
    if let Ok(mut ctrl) = CONTROLLER.lock() {
        ctrl.after_save();
    }
}

/// Clear pre-load snapshots when a save is loaded so the loaded save's state
/// becomes the new restoration baseline.
pub(crate) fn on_load() {
    if let Ok(mut ctrl) = CONTROLLER.lock() {
        ctrl.on_load();
    }
    OWNS_WEATHER_LOCK.store(false, Ordering::Relaxed);
    ACTIVE_OVERRIDE.store(!current_request().is_default(), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(force: i32, over: i32, freeze: u8, time_offset: f32, clock_frac: f32) -> ObservedGlobals {
        ObservedGlobals {
            weather: WeatherBaseline {
                force_type_idx: force,
                override_type_idx: over,
                freeze_weather: freeze,
            },
            over_type_idx: -1,
            time_offset,
            clock_frac: Some(clock_frac),
            mission_or_cutscene: false,
        }
    }

    #[test]
    fn joaat_matches_all_twelve_verified_rain_rs_hashes() {
        let cases = [
            ("rain", 0x54A6_9840),
            ("heavyrain", 0x7D71_0BF6),
            ("shower", 0xE726_79D5),
            ("showers", 0x031E_5073),
            ("heavyshower", 0xE7CB_5783),
            ("drizzle", 0x995C_7F44),
            ("thunderstorm", 0x7C1C_4A13),
            ("tropicalstorm", 0x6515_D1FA),
            ("hurricane", 0x320D_0951),
            ("thunder", 0xB677_829F),
            ("thunderlightning", 0x606D_FA69),
            ("sunny", 0x614A_1F91),
        ];
        for (name, expected) in cases {
            assert_eq!(joaat_ascii_lower(name), expected, "mismatch for {name}");
            assert_eq!(
                joaat_ascii_lower(&name.to_ascii_uppercase()),
                expected,
                "case-folding mismatch for {name}"
            );
        }
    }

    #[test]
    fn parsers_enforce_safe_defaults_and_clamping() {
        assert_eq!(WeatherMode::parse(None), Some(WeatherMode::Dynamic));
        assert_eq!(WeatherMode::parse(Some("  SUNNY ")), Some(WeatherMode::Clear));
        assert_eq!(WeatherMode::parse(Some("storm")), Some(WeatherMode::Storm));
        assert_eq!(WeatherMode::parse(Some("fog")), Some(WeatherMode::Fog));
        assert_eq!(WeatherMode::parse(Some("bogus")), None);

        assert_eq!(TimeMode::parse(None), Some(TimeMode::Auto));
        assert_eq!(TimeMode::parse(Some("Sunset")), Some(TimeMode::Sunset));
        assert_eq!(TimeMode::Sunset.target_hour(0.0), Some(18.5));
        assert_eq!(TimeMode::Night.target_hour(0.0), Some(22.5));
        assert_eq!(TimeMode::parse(Some("invalid")), None);

        assert_eq!(parse_time_hour(None), 12.0);
        assert_eq!(parse_time_hour(Some("NaN")), 12.0);
        assert_eq!(parse_time_hour(Some("-5.0")), 0.0);
        assert_eq!(parse_time_hour(Some("29.0")), 23.999);
        assert!((parse_time_hour(Some("17.25")) - 17.25).abs() < 1e-4);

        assert!(!parse_bool_flag(None));
        assert!(!parse_bool_flag(Some("0")));
        assert!(parse_bool_flag(Some("1")));
        assert!(parse_bool_flag(Some(" true ")));
    }

    #[test]
    fn discovery_prefers_base_types_and_never_guesses_missing_categories() {
        let entries = [
            (25, joaat_ascii_lower("sunny")),
            (2, joaat_ascii_lower("sunny")),
            (18, joaat_ascii_lower("overcast")),
            (8, joaat_ascii_lower("rain")),
            (10, joaat_ascii_lower("thunderstorm")),
        ];
        let d = DiscoveredWeather::from_entries(&entries);
        assert_eq!(d.clear, Some(2));
        assert_eq!(d.overcast, Some(18));
        assert_eq!(d.rain, Some(8));
        assert_eq!(d.storm, Some(10));
        assert_eq!(d.cloudy, None);
        assert_eq!(d.fog, None);
    }

    #[test]
    fn invalid_clock_does_not_block_weather_or_reset() {
        let mut ctrl = EnvController::default();
        ctrl.discovered.rain = Some(8);
        let req = EnvRequest { weather: WeatherMode::Rain, time_mode: TimeMode::Night,
            custom_hour: 12.0, freeze: false };
        let mut sample = obs(-1, -1, 0, 0.1, 0.5);
        sample.clock_frac = None;
        let p = ctrl.step(req, sample);
        assert!(p.write_weather.is_some());
        assert_eq!(p.write_time_offset, None);
        assert_eq!(ctrl.time_baseline, None);
        assert_eq!(p.time_ack.unwrap().3, SettingAckState::Received);

        sample.clock_frac = Some(0.5);
        sample.time_offset = f32::NAN;
        assert!(ctrl.step(req, sample).write_time_offset.is_none());
        assert_eq!(ctrl.time_baseline, None);
        sample.time_offset = 0.1;
        assert!(ctrl.step(req, sample).write_time_offset.is_some());
        sample.clock_frac = None;
        let reset = EnvRequest { weather: WeatherMode::Dynamic, time_mode: TimeMode::Auto, ..req };
        let p = ctrl.step(reset, sample);
        assert!(p.write_weather.is_some());
        assert_eq!(p.write_time_offset, Some(0.1));
    }

    #[test]
    fn same_setting_new_request_republishes_ack_without_rewriting() {
        let mut ctrl = EnvController::default();
        let plan = EnvPlan { weather_ack: Some((WeatherMode::Rain, SettingAckState::Written)),
            ..EnvPlan::default() };
        assert!(ctrl.remember_ack(1, &plan));
        assert!(!ctrl.remember_ack(1, &plan));
        assert!(ctrl.remember_ack(2, &plan));
        assert!(!ctrl.remember_ack(2, &plan));
    }

    #[test]
    fn custom_clock_precision_and_load_invalidation() {
        let mut ctrl = EnvController::default();
        ctrl.discovered.rain = Some(8);
        ctrl.table_scanned = true;
        ctrl.last_table_root = (1, 4);
        let req = EnvRequest { weather: WeatherMode::Dynamic, time_mode: TimeMode::Custom,
            custom_hour: 12.001, freeze: false };
        let p = ctrl.step(req, obs(-1, -1, 0, 0.0, 0.25));
        let req2 = EnvRequest { custom_hour: 12.002, ..req };
        assert_ne!(req.time_key(), req2.time_key());
        assert!(ctrl.step(req2, obs(-1, -1, 0, p.write_time_offset.unwrap(), 0.25)).write_time_offset.is_some());
        assert_eq!(hour_key(23.999), 23_999);
        assert_eq!(unpack_time(pack_time(TimeMode::Custom, 23.999)), (TimeMode::Custom, 23.999));
        assert_eq!(unpack_time(0x4140_0000), (TimeMode::Auto, 12.0));
        ctrl.on_load();
        assert!(!ctrl.table_scanned);
        assert_eq!(ctrl.last_table_root, (0, 0));
        assert_eq!(ctrl.discovered.rain, None);
        assert_eq!(ctrl.time_baseline, None);
    }

    #[test]
    fn controller_default_is_noop_and_restores_on_reset_mission_and_save() {
        let mut ctrl = EnvController::default();
        ctrl.discovered = DiscoveredWeather {
            clear: Some(2),
            rain: Some(8),
            storm: Some(10),
            ..DiscoveredWeather::default()
        };
        let default_req = EnvRequest {
            weather: WeatherMode::Dynamic,
            time_mode: TimeMode::Auto,
            custom_hour: 12.0,
            freeze: false,
        };
        let p0 = ctrl.step(default_req, obs(-1, -1, 0, 0.0, 0.5));
        assert_eq!(p0.write_weather, None);
        assert_eq!(p0.write_time_offset, None);
        assert!(!ctrl.owns_weather_lock());

        // Apply Rain + Sunset (unfrozen): records original baseline once.
        let rain_sunset = EnvRequest {
            weather: WeatherMode::Rain,
            time_mode: TimeMode::Sunset,
            custom_hour: 12.0,
            freeze: false,
        };
        let p1 = ctrl.step(rain_sunset, obs(-1, -1, 0, 0.1, 0.5));
        assert_eq!(
            p1.write_weather,
            Some(WeatherBaseline {
                force_type_idx: 8,
                override_type_idx: 8,
                freeze_weather: 1,
            })
        );
        assert_eq!(p1.weather_ack, Some((WeatherMode::Rain, SettingAckState::Written)));
        let want_off = wrap_unit(18.5 / 24.0 - 0.5);
        assert!((p1.write_time_offset.unwrap() - want_off).abs() < 1e-4);
        assert!(ctrl.owns_weather_lock());

        // Unfrozen Sunset advances naturally as clock_frac moves (does NOT rewrite offset).
        let p2 = ctrl.step(rain_sunset, obs(8, 8, 1, want_off, 0.55));
        assert_eq!(p2.write_weather, None);
        assert_eq!(p2.write_time_offset, None);

        // Switching Rain -> Clear preserves the original unlocked (-1, -1, 0) baseline.
        let clear_req = EnvRequest {
            weather: WeatherMode::Clear,
            ..rain_sunset
        };
        let p3 = ctrl.step(clear_req, obs(8, 8, 1, want_off, 0.56));
        assert_eq!(p3.write_weather.unwrap().force_type_idx, 2);

        // Before save: restores original unlocked weather + original time_offset (0.1).
        let psave = ctrl.before_save();
        assert_eq!(
            psave.write_weather,
            Some(WeatherBaseline {
                force_type_idx: -1,
                override_type_idx: -1,
                freeze_weather: 0,
            })
        );
        assert!(psave.clear_forced_call);
        assert_eq!(psave.write_time_offset, Some(0.1));
        assert!(!ctrl.owns_weather_lock());

        // While save is suspended, ticks do nothing.
        assert_eq!(ctrl.step(clear_req, obs(-1, -1, 0, 0.1, 0.57)), EnvPlan::default());

        // After save returns, next tick re-engages cleanly.
        ctrl.after_save();
        let p4 = ctrl.step(clear_req, obs(-1, -1, 0, 0.1, 0.57));
        assert_eq!(p4.write_weather.unwrap().force_type_idx, 2);

        // Mission entry restores original baseline and marks PendingReset.
        let mut mission_obs = obs(2, 2, 1, p4.write_time_offset.unwrap(), 0.58);
        mission_obs.mission_or_cutscene = true;
        let pm = ctrl.step(clear_req, mission_obs);
        assert_eq!(pm.write_weather.unwrap().force_type_idx, -1);
        assert_eq!(pm.write_time_offset, Some(0.1));
        assert_eq!(pm.weather_ack, Some((WeatherMode::Clear, SettingAckState::PendingReset)));
        assert_eq!(
            pm.time_ack,
            Some((TimeMode::Sunset, 12.0, false, SettingAckState::PendingReset))
        );
    }

    #[test]
    fn missing_fog_category_reports_unsupported_and_freeze_holds_target() {
        let mut ctrl = EnvController::default();
        let req = EnvRequest {
            weather: WeatherMode::Fog,
            time_mode: TimeMode::Auto,
            custom_hour: 12.0,
            freeze: true,
        };
        // Before the live table loads, report Received (not premature Unsupported).
        let p0 = ctrl.step(req, obs(-1, -1, 0, 0.2, 0.3));
        assert_eq!(p0.write_weather, None);
        assert_eq!(p0.weather_ack, Some((WeatherMode::Fog, SettingAckState::Received)));
        assert_eq!(p0.time_ack, Some((TimeMode::Auto, 12.0, true, SettingAckState::Written)));

        // Once the live table has been scanned and Fog is absent, report Unsupported.
        ctrl.table_scanned = true;
        let p1 = ctrl.step(req, obs(-1, -1, 0, 0.2, 0.3));
        assert_eq!(p1.write_weather, None);
        assert_eq!(p1.weather_ack, Some((WeatherMode::Fog, SettingAckState::Unsupported)));
        assert_eq!(p1.time_ack, Some((TimeMode::Auto, 12.0, true, SettingAckState::Written)));

        // Auto+freeze anchored at 0.3 + 0.2 = 0.5. When clock moves to 0.6, offset moves to 0.9.
        let p2 = ctrl.step(req, obs(-1, -1, 0, 0.2, 0.6));
        assert!((p2.write_time_offset.unwrap() - 0.9).abs() < 1e-4);

        // Reset restores original time_offset (0.2).
        let pr = ctrl.step(
            EnvRequest {
                weather: WeatherMode::Dynamic,
                time_mode: TimeMode::Auto,
                custom_hour: 12.0,
                freeze: false,
            },
            obs(-1, -1, 0, 0.9, 0.61),
        );
        assert_eq!(pr.write_time_offset, Some(0.2));

        // Loading a new save clears any stale snapshot.
        let _ = ctrl.step(req, obs(-1, -1, 0, 0.4, 0.1));
        ctrl.on_load();
        assert_eq!(ctrl.time_baseline, None);
        assert_eq!(ctrl.weather_baseline, None);
    }
}
