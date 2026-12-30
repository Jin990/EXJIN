//! EXJIN Stream — original generic resource-streaming controller
//! (GPL-3.0-or-later).
//!
//! Orders pending streaming requests by visual priority (`UrgentVisible >
//! Nearby > Midground > Distant > Prefetch`), adapts per-frame upload work to
//! observed frame times, refuses to promote incomplete uploads over valid
//! resident resources, and applies per-resource eviction cooldowns to avoid
//! repeated texture eviction/reloading during rapid movement.
//!
//! Does not override user-selected graphics settings or quality tiers.

use std::collections::{HashMap, VecDeque};

/// Opt-in runtime queue scheduling policy (`EXJIN_STREAM_POLICY`, default `baseline`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StreamPolicyMode {
    /// Preserve exact upstream DirectStorage weighted round-robin scheduling.
    #[default]
    Baseline,
    /// Enable bounded age-deadline escalation for non-realtime queues (`class < 3`)
    /// while strictly preserving class-3 FIFO realtime ring ordering and staging caps.
    Deadline,
}

impl StreamPolicyMode {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("deadline" | "exjin" | "1") => Self::Deadline,
            _ => Self::Baseline,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Deadline => "deadline",
        }
    }
}

/// Maximum consecutive class-3 realtime starts before one waiting aged non-realtime
/// request (`class < 3`) receives a guaranteed fairness turn under `Deadline` mode.
pub const MAX_RT_BEFORE_AGED: u8 = 4;

/// Returns true when a **non-realtime** DirectStorage request (`class < 3`) has
/// waited long enough to earn bounded deadline escalation ahead of fresh
/// non-realtime work. Class 3 (realtime FIFO ring) is never reordered here.
pub fn deadline_age_escalated(class: usize, age_ms: u64) -> bool {
    match class {
        0 => age_ms >= 90,
        1 => age_ms >= 45,
        2 => age_ms >= 20,
        _ => false,
    }
}

/// Computes the scheduling priority tier (`0` = highest) for a DirectStorage lane front.
///
/// Guarantees **both** invariants under `Deadline` mode:
/// 1. Aged `class < 3` requests can **never** starve `class == 3` realtime reads
///    (realtime holds tier `0` for up to `MAX_RT_BEFORE_AGED` consecutive starts).
/// 2. Continuous `class == 3` bursts cannot starve aged `class < 3` roads/buildings
///    indefinitely (once `rt_streak >= MAX_RT_BEFORE_AGED`, one aged non-realtime
///    front earns tier `0`, then `rt_streak` resets to `0`).
///
/// Always returns `0` when `!deadline_policy` so `Baseline` WRR stays verbatim.
pub fn select_lane_tier(
    class: usize,
    age_ms: u64,
    deadline_policy: bool,
    rt_streak: u8,
    non_rt_aged_pending: bool,
) -> u8 {
    if !deadline_policy {
        return 0;
    }
    let grant_aged_turn = non_rt_aged_pending && rt_streak >= MAX_RT_BEFORE_AGED;
    if class == 3 {
        if grant_aged_turn { 1 } else { 0 }
    } else if deadline_age_escalated(class, age_ms) {
        if grant_aged_turn { 0 } else { 1 }
    } else {
        2
    }
}

/// Resource visual priority tier (lower variant = higher priority).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StreamPriority {
    UrgentVisible = 0,
    Nearby = 1,
    Midground = 2,
    Distant = 3,
    Prefetch = 4,
}

/// One pending upload/streaming request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamRequest {
    pub id: u64,
    pub priority: StreamPriority,
    pub size_bytes: u64,
    /// Monotonic frame number when the request was enqueued.
    pub queued_frame: u64,
    /// Whether every required slice/mip piece has landed cleanly.
    pub complete: bool,
    /// Whether a valid coarser/previous resident version already exists.
    pub has_resident_fallback: bool,
}

/// Result of attempting to promote a completed upload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromoteDecision {
    Promote,
    KeepResidentFallback { reason: &'static str },
    DeferIncomplete,
}

/// Per-frame streaming budget computed from observed frame timing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameBudget {
    pub max_uploads: usize,
    pub max_bytes: u64,
}

/// Configuration for [`StreamController`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamConfig {
    /// Target native frame interval (microseconds), e.g. `33_333` for 30 FPS.
    pub target_frame_us: u32,
    /// Minimum/maximum upload count per frame.
    pub min_uploads_per_frame: usize,
    pub max_uploads_per_frame: usize,
    /// Minimum/maximum upload bytes per frame.
    pub min_bytes_per_frame: u64,
    pub max_bytes_per_frame: u64,
    /// Minimum frames before an evicted resource may be re-requested.
    pub eviction_cooldown_frames: u64,
    /// Hard queue bound to prevent unbounded memory growth during fast movement.
    pub max_queue_len: usize,
    /// Frames after which lower-priority requests promote one tier to prevent starvation.
    pub aging_frames: u64,
    /// Optional per-frame residency/streaming processing time slice (microseconds).
    pub max_frame_work_us: u64,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            target_frame_us: 33_333,
            min_uploads_per_frame: 1,
            max_uploads_per_frame: 12,
            min_bytes_per_frame: 2 << 20,
            max_bytes_per_frame: 32 << 20,
            eviction_cooldown_frames: 90,
            max_queue_len: 512,
            aging_frames: 120,
            max_frame_work_us: 3_000,
        }
    }
}

/// Generic resource-streaming scheduler.
pub struct StreamController {
    cfg: StreamConfig,
    queue: VecDeque<StreamRequest>,
    evicted_at: HashMap<u64, u64>,
    dropped_overflow: u64,
    suppressed_cooldown: u64,
    blocked_incomplete: u64,
    churn_events: u64,
}

impl StreamController {
    pub fn new(cfg: StreamConfig) -> Self {
        Self {
            cfg,
            queue: VecDeque::new(),
            evicted_at: HashMap::new(),
            dropped_overflow: 0,
            suppressed_cooldown: 0,
            blocked_incomplete: 0,
            churn_events: 0,
        }
    }

    pub fn queued_len(&self) -> usize {
        self.queue.len()
    }

    pub fn dropped_overflow(&self) -> u64 {
        self.dropped_overflow
    }

    pub fn suppressed_cooldown(&self) -> u64 {
        self.suppressed_cooldown
    }

    pub fn blocked_incomplete(&self) -> u64 {
        self.blocked_incomplete
    }

    pub fn churn_events(&self) -> u64 {
        self.churn_events
    }

    /// Marks `id` as evicted at `frame` so rapid thrashing is damped.
    pub fn note_evicted(&mut self, id: u64, frame: u64) {
        self.evicted_at.insert(id, frame);
    }

    /// Removes stale cooldown entries older than `2 * cooldown` frames so
    /// post-cooldown churn remains measurable.
    pub fn prune_cooldowns(&mut self, now_frame: u64) {
        let keep = self.cfg.eviction_cooldown_frames.saturating_mul(2);
        self.evicted_at.retain(|_, &mut at| now_frame.saturating_sub(at) < keep);
    }

    /// Enqueues a request unless suppressed by eviction cooldown or queue limit.
    /// Urgent visible requests bypass cooldown and can displace a prefetch item.
    pub fn enqueue(&mut self, req: StreamRequest, now_frame: u64) -> bool {
        if let Some(&at) = self.evicted_at.get(&req.id) {
            let age = now_frame.saturating_sub(at);
            if age < self.cfg.eviction_cooldown_frames {
                self.churn_events = self.churn_events.saturating_add(1);
                if req.priority != StreamPriority::UrgentVisible {
                    self.suppressed_cooldown = self.suppressed_cooldown.saturating_add(1);
                    return false;
                }
            } else if age < self.cfg.eviction_cooldown_frames.saturating_mul(2) {
                self.churn_events = self.churn_events.saturating_add(1);
            }
        }

        // Deduplicate: upgrade priority if already queued.
        if let Some(existing) = self.queue.iter_mut().find(|r| r.id == req.id) {
            if req.priority < existing.priority {
                existing.priority = req.priority;
            }
            existing.complete |= req.complete;
            existing.has_resident_fallback |= req.has_resident_fallback;
            return true;
        }

        if self.queue.len() >= self.cfg.max_queue_len {
            if req.priority <= StreamPriority::Nearby {
                // Evict lowest-priority entry (prefetch / distant) to make room.
                if let Some((idx, _)) = self
                    .queue
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, r)| (r.priority, r.queued_frame))
                    && self.queue[idx].priority > req.priority
                {
                    self.queue.remove(idx);
                    self.dropped_overflow = self.dropped_overflow.saturating_add(1);
                } else {
                    self.dropped_overflow = self.dropped_overflow.saturating_add(1);
                    return false;
                }
            } else {
                self.dropped_overflow = self.dropped_overflow.saturating_add(1);
                return false;
            }
        }
        self.queue.push_back(req);
        true
    }

    /// Computes a frame-time-adaptive streaming budget.
    ///
    /// Slow frames throttle total speculative burst while preserving the
    /// minimum upload floor. High-speed driving (`moving_fast`) no longer
    /// shrinks urgent/nearby road, terrain, and building budgets — callers
    /// should use [`Self::prefetch_uploads_for`] to trim speculative prefetch
    /// separately so foreground world streaming keeps up.
    pub fn adapt_budget(&self, last_frame_us: u32, _moving_fast: bool) -> FrameBudget {
        let target = self.cfg.target_frame_us.max(1);
        let ratio = f64::from(last_frame_us) / f64::from(target);
        let scale = if ratio >= 2.0 {
            0.25
        } else if ratio >= 1.4 {
            0.5
        } else if ratio >= 1.05 {
            0.75
        } else {
            1.0
        };

        let span_u = self.cfg.max_uploads_per_frame.saturating_sub(self.cfg.min_uploads_per_frame) as f64;
        let max_uploads = self.cfg.min_uploads_per_frame + (span_u * scale).round() as usize;
        let span_b = self.cfg.max_bytes_per_frame.saturating_sub(self.cfg.min_bytes_per_frame) as f64;
        let max_bytes = self.cfg.min_bytes_per_frame + (span_b * scale).round() as u64;
        FrameBudget { max_uploads, max_bytes }
    }

    /// Separate cap for speculative `Prefetch` work so fast driving and slow
    /// frames shed look-ahead prefetch before starving visible world geometry.
    pub fn prefetch_uploads_for(&self, budget: FrameBudget, last_frame_us: u32, moving_fast: bool) -> usize {
        let target = self.cfg.target_frame_us.max(1);
        let ratio = f64::from(last_frame_us) / f64::from(target);
        if ratio >= 1.4 {
            0
        } else if moving_fast {
            budget.max_uploads / 2
        } else {
            budget.max_uploads
        }
    }

    /// Age in frames of the oldest queued request, if any.
    pub fn oldest_age_frames(&self, now_frame: u64) -> Option<u64> {
        self.queue.iter().map(|r| now_frame.saturating_sub(r.queued_frame)).max()
    }

    /// Number of queued requests waiting at least `threshold_frames`.
    pub fn starvation_count(&self, now_frame: u64, threshold_frames: u64) -> usize {
        self.queue
            .iter()
            .filter(|r| now_frame.saturating_sub(r.queued_frame) >= threshold_frames)
            .count()
    }

    /// Checks whether a request may legally replace a resident resource.
    pub fn can_promote(&mut self, req: &StreamRequest) -> PromoteDecision {
        if req.complete {
            return PromoteDecision::Promote;
        }
        self.blocked_incomplete = self.blocked_incomplete.saturating_add(1);
        if req.has_resident_fallback {
            PromoteDecision::KeepResidentFallback {
                reason: "incomplete upload refused; valid resident fallback preserved",
            }
        } else {
            PromoteDecision::DeferIncomplete
        }
    }

    fn effective_priority(&self, req: &StreamRequest, now_frame: u64) -> StreamPriority {
        let age = now_frame.saturating_sub(req.queued_frame);
        if self.cfg.aging_frames == 0 || age < self.cfg.aging_frames {
            return req.priority;
        }
        let steps = (age / self.cfg.aging_frames).min(4) as u8;
        match (req.priority as u8).saturating_sub(steps) {
            0 => StreamPriority::UrgentVisible,
            1 => StreamPriority::Nearby,
            2 => StreamPriority::Midground,
            3 => StreamPriority::Distant,
            _ => StreamPriority::Prefetch,
        }
    }

    /// Selects the highest-priority requests fitting within `budget`.
    pub fn drain_next_batch(&mut self, budget: FrameBudget) -> Vec<StreamRequest> {
        self.drain_within_budget_us(budget, 0, || 0)
    }

    /// Bounded residency/streaming drain honoring upload count, byte budget,
    /// starvation aging at `now_frame`, and a per-frame processing time slice
    /// (`max_frame_work_us`, LMB-inspired bounded processing).
    pub fn drain_within_budget_us(
        &mut self,
        budget: FrameBudget,
        now_frame: u64,
        mut elapsed_us: impl FnMut() -> u64,
    ) -> Vec<StreamRequest> {
        if self.queue.is_empty() || budget.max_uploads == 0 {
            return Vec::new();
        }
        let mut items: Vec<StreamRequest> = self.queue.drain(..).collect();
        items.sort_by_key(|r| (self.effective_priority(r, now_frame), r.queued_frame));

        let mut selected = Vec::new();
        let mut bytes_used = 0u64;
        let mut remaining = VecDeque::new();
        let limit_us = self.cfg.max_frame_work_us;

        for item in items {
            let over_time = !selected.is_empty() && limit_us > 0 && elapsed_us() >= limit_us;
            let fits_count = selected.len() < budget.max_uploads;
            let fits_bytes = selected.is_empty() || bytes_used.saturating_add(item.size_bytes) <= budget.max_bytes;
            if !over_time && fits_count && fits_bytes {
                bytes_used = bytes_used.saturating_add(item.size_bytes);
                selected.push(item);
            } else {
                remaining.push_back(item);
            }
        }
        self.queue = remaining;
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(id: u64, priority: StreamPriority, mb: u64, complete: bool, has_fallback: bool) -> StreamRequest {
        StreamRequest {
            id,
            priority,
            size_bytes: mb << 20,
            queued_frame: id,
            complete,
            has_resident_fallback: has_fallback,
        }
    }

    #[test]
    fn prioritizes_urgent_and_nearby_ahead_of_distant_and_prefetch() {
        let mut sc = StreamController::new(StreamConfig::default());
        assert!(sc.enqueue(req(1, StreamPriority::Prefetch, 4, true, true), 10));
        assert!(sc.enqueue(req(2, StreamPriority::Distant, 4, true, true), 10));
        assert!(sc.enqueue(req(3, StreamPriority::UrgentVisible, 4, true, true), 10));
        assert!(sc.enqueue(req(4, StreamPriority::Nearby, 4, true, true), 10));

        let batch = sc.drain_next_batch(FrameBudget { max_uploads: 2, max_bytes: 16 << 20 });
        assert_eq!(batch.iter().map(|r| r.id).collect::<Vec<_>>(), vec![3, 4]);
        assert_eq!(sc.queued_len(), 2);
    }

    #[test]
    fn refuses_incomplete_upload_over_valid_resident_fallback() {
        let mut sc = StreamController::new(StreamConfig::default());
        assert!(matches!(
            sc.can_promote(&req(7, StreamPriority::Nearby, 4, false, true)),
            PromoteDecision::KeepResidentFallback { .. }
        ));
        assert_eq!(sc.can_promote(&req(8, StreamPriority::Nearby, 4, false, false)), PromoteDecision::DeferIncomplete);
        assert_eq!(sc.can_promote(&req(9, StreamPriority::Nearby, 4, true, true)), PromoteDecision::Promote);
        assert_eq!(sc.blocked_incomplete(), 2);
    }

    #[test]
    fn cooldown_stops_thrashing_except_for_urgent_visible() {
        let mut sc = StreamController::new(StreamConfig { eviction_cooldown_frames: 60, ..Default::default() });
        sc.note_evicted(42, 100);
        assert!(!sc.enqueue(req(42, StreamPriority::Distant, 4, true, true), 120));
        assert_eq!(sc.suppressed_cooldown(), 1);
        assert!(sc.enqueue(req(42, StreamPriority::UrgentVisible, 4, true, true), 120));
        assert_eq!(sc.churn_events(), 2);
        sc.prune_cooldowns(200);
        assert!(sc.enqueue(req(42, StreamPriority::Distant, 4, true, true), 200));
        assert_eq!(sc.churn_events(), 3);
    }

    #[test]
    fn adapts_budget_to_frame_times_and_fast_movement() {
        let sc = StreamController::new(StreamConfig::default());
        let fast = sc.adapt_budget(16_000, false);
        let slow = sc.adapt_budget(90_000, true);
        assert!(slow.max_uploads < fast.max_uploads);
        assert!(slow.max_bytes < fast.max_bytes);
        assert!(slow.max_uploads >= 1);
    }

    #[test]
    fn bounded_queue_allows_urgent_to_displace_prefetch() {
        let mut sc = StreamController::new(StreamConfig { max_queue_len: 2, ..Default::default() });
        assert!(sc.enqueue(req(1, StreamPriority::Prefetch, 2, true, false), 1));
        assert!(sc.enqueue(req(2, StreamPriority::Distant, 2, true, false), 1));
        assert!(!sc.enqueue(req(3, StreamPriority::Prefetch, 2, true, false), 1));
        assert!(sc.enqueue(req(4, StreamPriority::UrgentVisible, 2, true, false), 1));
        let ids: Vec<u64> = sc.drain_next_batch(FrameBudget { max_uploads: 5, max_bytes: 64 << 20 }).into_iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![4, 2]);
        assert_eq!(sc.dropped_overflow(), 2);
    }

    #[test]
    fn aging_prevents_starvation_and_time_slice_stops_drain() {
        let mut sc = StreamController::new(StreamConfig { aging_frames: 100, max_frame_work_us: 3_000, ..Default::default() });
        let mut old_distant = req(1, StreamPriority::Distant, 2, true, true);
        old_distant.queued_frame = 0; // age 400 -> promoted to UrgentVisible
        let mut fresh_urgent = req(2, StreamPriority::UrgentVisible, 2, true, true);
        fresh_urgent.queued_frame = 395;
        assert!(sc.enqueue(fresh_urgent, 400));
        assert!(sc.enqueue(old_distant, 400));

        // Time slice cuts off after first item when elapsed hits 3_500 us.
        let mut clock = 0u64;
        let batch = sc.drain_within_budget_us(FrameBudget { max_uploads: 4, max_bytes: 64 << 20 }, 400, || {
            clock += 3_500;
            clock
        });
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].id, 1);
        assert_eq!(sc.queued_len(), 1);
    }

    #[test]
    fn high_speed_traversal_protects_urgent_and_reports_starvation() {
        let profiles = [
            ("6gb_hybrid_slow_frame", 64_000u32, 0usize),
            ("8gb_6c12t_30fps", 33_000u32, 6usize),
            ("16gb_desktop_60fps", 16_000u32, 6usize),
        ];
        for (name, frame_us, expect_prefetch_cap) in profiles {
            let mut sc = StreamController::new(StreamConfig {
                aging_frames: 60,
                max_frame_work_us: 0,
                ..Default::default()
            });
            let budget = sc.adapt_budget(frame_us, true);
            let same_urgent = sc.adapt_budget(frame_us, false);
            assert_eq!(
                budget.max_uploads, same_urgent.max_uploads,
                "{name}: moving_fast must not shrink urgent upload budget"
            );
            assert_eq!(
                sc.prefetch_uploads_for(budget, frame_us, true),
                expect_prefetch_cap,
                "{name}: prefetch cap mismatch"
            );

            // Flood queue with speculative prefetch + urgent road/building requests.
            for id in 1..=20 {
                let mut r = req(id, StreamPriority::Prefetch, 2, true, true);
                r.queued_frame = 0;
                assert!(sc.enqueue(r, 10));
            }
            for id in 100..=103 {
                let mut r = req(id, StreamPriority::UrgentVisible, 2, true, true);
                r.queued_frame = 10;
                assert!(sc.enqueue(r, 10));
            }
            let batch = sc.drain_within_budget_us(budget, 10, || 0);
            assert!(
                batch.iter().take(budget.max_uploads.min(4)).all(|r| r.priority == StreamPriority::UrgentVisible),
                "{name}: urgent visible requests must run ahead of prefetch"
            );
            assert_eq!(sc.oldest_age_frames(130), Some(130));
            assert!(sc.starvation_count(130, 60) > 0);
        }
    }
}

/// Separates texture and geometry streaming requests so heavy geometry bursts
/// cannot starve visible foliage/texture uploads (and vice versa).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeadlineClass {
    Texture,
    Geometry,
}

/// One resource upload request paired with its deadline frame and class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeadlineRequest {
    pub req: StreamRequest,
    pub class: DeadlineClass,
    /// Target frame by which the resource should be resident (`0` = no hard deadline).
    pub deadline_frame: u64,
}

/// Balanced per-frame upload batch separated by class.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeadlineBatch {
    pub textures: Vec<StreamRequest>,
    pub geometry: Vec<StreamRequest>,
    pub deferred_incomplete: usize,
    pub deferred_budget: usize,
    pub oversized_admitted: usize,
    pub late_count: usize,
}

/// Plans a deadline-aware bounded upload batch separating textures and geometry.
///
/// Experimental / inactive planner (does not reorder `dstorage.rs`'s 16-slot FIFO
/// realtime streaming ring).
///
/// - Refuses incomplete uploads whenever a valid resident fallback exists.
/// - Serves `UrgentVisible` and overdue requests ahead of distant/prefetch work.
/// - Strictly enforces per-class slot caps during pass 1 whenever both classes
///   have eligible candidates (even under `UrgentVisible` contention), then
///   backfills remaining budget/slots in pass 2 if one class ran out.
/// - Enforces both upload count and byte budgets from [`FrameBudget`], including
///   on the first request. Only a single complete `UrgentVisible` request may
///   bypass `max_bytes` when `used_uploads == 0 && max_bytes > 0`, counted in
///   `oversized_admitted`.
pub fn plan_deadline_batch(
    pending: &[DeadlineRequest],
    budget: FrameBudget,
    current_frame: u64,
    aging_frames: u64,
) -> DeadlineBatch {
    let mut eligible: Vec<(u8, u64, usize, DeadlineRequest)> = Vec::new();
    let mut deferred_incomplete = 0usize;
    let mut late_count = 0usize;

    for (idx, item) in pending.iter().copied().enumerate() {
        if !item.req.complete {
            deferred_incomplete += 1;
            continue;
        }
        let overdue = item.deadline_frame != 0 && current_frame > item.deadline_frame;
        if overdue {
            late_count += 1;
        }
        let age = current_frame.saturating_sub(item.req.queued_frame);
        let boost = if aging_frames > 0 { age / aging_frames } else { 0 };
        let base_tier = item.req.priority as u64;
        let eff_tier = if overdue || item.req.priority == StreamPriority::UrgentVisible {
            0u8
        } else {
            base_tier.saturating_sub(boost) as u8
        };
        let deadline_sort = if item.deadline_frame == 0 { u64::MAX } else { item.deadline_frame };
        eligible.push((eff_tier, deadline_sort, idx, item));
    }

    let eligible_total = eligible.len();
    let max_uploads = budget.max_uploads;
    let max_bytes = budget.max_bytes;
    if max_uploads == 0 || max_bytes == 0 || eligible_total == 0 {
        return DeadlineBatch {
            deferred_incomplete,
            deferred_budget: eligible_total,
            late_count,
            ..DeadlineBatch::default()
        };
    }

    // Order by effective priority tier, earliest deadline, then FIFO arrival index.
    eligible.sort_unstable_by_key(|&(tier, dl, idx, _)| (tier, dl, idx));

    let has_tex = eligible.iter().any(|(_, _, _, r)| r.class == DeadlineClass::Texture);
    let has_geo = eligible.iter().any(|(_, _, _, r)| r.class == DeadlineClass::Geometry);
    // Reserve at least 1 slot for each contending class when budget >= 2.
    let class_cap = if has_tex && has_geo && max_uploads >= 2 {
        max_uploads - 1
    } else {
        max_uploads
    };

    let mut out = DeadlineBatch {
        deferred_incomplete,
        late_count,
        ..DeadlineBatch::default()
    };
    let mut used_bytes = 0u64;
    let mut used_uploads = 0usize;
    let mut leftover: Vec<DeadlineRequest> = Vec::new();

    // Pass 1: strictly honor per-class slot caps even for UrgentVisible requests.
    for (_, _, _, item) in eligible {
        if used_uploads >= max_uploads {
            break;
        }
        let class_len = match item.class {
            DeadlineClass::Texture => out.textures.len(),
            DeadlineClass::Geometry => out.geometry.len(),
        };
        if class_len >= class_cap {
            leftover.push(item);
            continue;
        }
        let next_bytes = used_bytes.saturating_add(item.req.size_bytes);
        let oversized_ok = used_uploads == 0
            && item.req.priority == StreamPriority::UrgentVisible;
        if next_bytes > max_bytes && !oversized_ok {
            continue;
        }
        if next_bytes > max_bytes {
            out.oversized_admitted += 1;
        }
        used_bytes = next_bytes;
        used_uploads += 1;
        match item.class {
            DeadlineClass::Texture => out.textures.push(item.req),
            DeadlineClass::Geometry => out.geometry.push(item.req),
        }
    }

    // Pass 2: backfill any unused budget/slots from class-capped leftovers.
    for item in leftover {
        if used_uploads >= max_uploads {
            break;
        }
        let next_bytes = used_bytes.saturating_add(item.req.size_bytes);
        let oversized_ok = used_uploads == 0
            && item.req.priority == StreamPriority::UrgentVisible;
        if next_bytes > max_bytes && !oversized_ok {
            continue;
        }
        if next_bytes > max_bytes {
            out.oversized_admitted += 1;
        }
        used_bytes = next_bytes;
        used_uploads += 1;
        match item.class {
            DeadlineClass::Texture => out.textures.push(item.req),
            DeadlineClass::Geometry => out.geometry.push(item.req),
        }
    }

    out.deferred_budget = eligible_total.saturating_sub(used_uploads);
    out
}

#[cfg(test)]
mod deadline_tests {
    use super::*;

    fn dreq(
        id: u64,
        priority: StreamPriority,
        class: DeadlineClass,
        size_bytes: u64,
        queued_frame: u64,
        deadline_frame: u64,
        complete: bool,
    ) -> DeadlineRequest {
        DeadlineRequest {
            req: StreamRequest {
                id,
                priority,
                size_bytes,
                queued_frame,
                complete,
                has_resident_fallback: true,
            },
            class,
            deadline_frame,
        }
    }

    #[test]
    fn deadline_batch_separates_texture_geometry_blocks_incomplete_and_ages_distant() {
        let pending = vec![
            // Incomplete urgent texture must NOT overwrite valid resident fallback.
            dreq(1, StreamPriority::UrgentVisible, DeadlineClass::Texture, 1 << 20, 1, 10, false),
            // Three nearby textures contending with one distant aged tree geometry.
            dreq(2, StreamPriority::Nearby, DeadlineClass::Texture, 2 << 20, 95, 120, true),
            dreq(3, StreamPriority::Nearby, DeadlineClass::Texture, 2 << 20, 96, 120, true),
            dreq(4, StreamPriority::Nearby, DeadlineClass::Texture, 2 << 20, 97, 120, true),
            // Overdue distant tree geometry -> promoted to tier 0 and guaranteed a slot.
            dreq(5, StreamPriority::Distant, DeadlineClass::Geometry, 2 << 20, 10, 90, true),
        ];
        let batch = plan_deadline_batch(
            &pending,
            FrameBudget { max_uploads: 3, max_bytes: 16 << 20 },
            100,
            60,
        );
        assert_eq!(batch.deferred_incomplete, 1);
        assert_eq!(batch.deferred_budget, 1);
        assert_eq!(batch.oversized_admitted, 0);
        assert_eq!(batch.late_count, 1);
        assert_eq!(batch.geometry.len(), 1);
        assert_eq!(batch.geometry[0].id, 5);
        assert_eq!(batch.textures.len(), 2);
        assert!(batch.textures.iter().all(|r| r.id != 1));
    }

    #[test]
    fn deadline_batch_enforces_zero_budget_and_oversized_exception() {
        let pending = vec![
            dreq(1, StreamPriority::Nearby, DeadlineClass::Texture, 10 << 20, 1, 50, true),
            dreq(2, StreamPriority::UrgentVisible, DeadlineClass::Geometry, 10 << 20, 1, 50, true),
        ];
        // Zero upload or byte budget defers everything cleanly (no oversized bypass).
        let zero_bytes = plan_deadline_batch(&pending, FrameBudget { max_uploads: 2, max_bytes: 0 }, 10, 60);
        assert_eq!(zero_bytes.textures.len(), 0);
        assert_eq!(zero_bytes.geometry.len(), 0);
        assert_eq!(zero_bytes.deferred_budget, 2);
        assert_eq!(zero_bytes.oversized_admitted, 0);

        let zero_slots = plan_deadline_batch(&pending, FrameBudget { max_uploads: 0, max_bytes: 64 << 20 }, 10, 60);
        assert_eq!(zero_slots.deferred_budget, 2);
        assert_eq!(zero_slots.oversized_admitted, 0);

        // Non-urgent oversized request is rejected even as the first request.
        let non_urgent = vec![dreq(1, StreamPriority::Nearby, DeadlineClass::Texture, 10 << 20, 1, 50, true)];
        let rej = plan_deadline_batch(&non_urgent, FrameBudget { max_uploads: 2, max_bytes: 4 << 20 }, 10, 60);
        assert_eq!(rej.textures.len(), 0);
        assert_eq!(rej.deferred_budget, 1);
        assert_eq!(rej.oversized_admitted, 0);

        // Single complete UrgentVisible oversized request admitted once when used_uploads == 0.
        let urgent_pair = vec![
            dreq(1, StreamPriority::UrgentVisible, DeadlineClass::Texture, 10 << 20, 1, 50, true),
            dreq(2, StreamPriority::UrgentVisible, DeadlineClass::Geometry, 10 << 20, 2, 50, true),
        ];
        let adm = plan_deadline_batch(&urgent_pair, FrameBudget { max_uploads: 2, max_bytes: 4 << 20 }, 10, 60);
        assert_eq!(adm.textures.len(), 1);
        assert_eq!(adm.geometry.len(), 0);
        assert_eq!(adm.oversized_admitted, 1);
        assert_eq!(adm.deferred_budget, 1);
    }

    #[test]
    fn deadline_batch_urgent_texture_flood_does_not_starve_geometry() {
        let pending = vec![
            dreq(1, StreamPriority::UrgentVisible, DeadlineClass::Texture, 1 << 20, 1, 20, true),
            dreq(2, StreamPriority::UrgentVisible, DeadlineClass::Texture, 1 << 20, 2, 20, true),
            dreq(3, StreamPriority::UrgentVisible, DeadlineClass::Texture, 1 << 20, 3, 20, true),
            dreq(4, StreamPriority::Distant, DeadlineClass::Geometry, 1 << 20, 10, 200, true),
        ];
        let batch = plan_deadline_batch(&pending, FrameBudget { max_uploads: 3, max_bytes: 16 << 20 }, 15, 60);
        assert_eq!(batch.textures.len(), 2);
        assert_eq!(batch.geometry.len(), 1);
        assert_eq!(batch.geometry[0].id, 4);
        assert_eq!(batch.deferred_budget, 1);

        // Pass 2 backfill: when geometry exceeds byte budget, urgent texture fills the remaining slot.
        let geo_too_big = vec![
            dreq(1, StreamPriority::UrgentVisible, DeadlineClass::Texture, 1 << 20, 1, 20, true),
            dreq(2, StreamPriority::UrgentVisible, DeadlineClass::Texture, 1 << 20, 2, 20, true),
            dreq(3, StreamPriority::UrgentVisible, DeadlineClass::Texture, 1 << 20, 3, 20, true),
            dreq(4, StreamPriority::Distant, DeadlineClass::Geometry, 10 << 20, 10, 200, true),
        ];
        let backfill = plan_deadline_batch(&geo_too_big, FrameBudget { max_uploads: 3, max_bytes: 4 << 20 }, 15, 60);
        assert_eq!(backfill.textures.len(), 3);
        assert_eq!(backfill.geometry.len(), 0);
        assert_eq!(backfill.deferred_budget, 1);
    }

    #[test]
    fn stream_policy_mode_defaults_baseline_and_protects_realtime_class() {
        for base in [None, Some(""), Some("0"), Some("baseline"), Some("unknown")] {
            assert_eq!(StreamPolicyMode::parse(base), StreamPolicyMode::Baseline);
        }
        assert_eq!(StreamPolicyMode::parse(Some("deadline")), StreamPolicyMode::Deadline);
        assert_eq!(StreamPolicyMode::parse(Some("EXJIN")), StreamPolicyMode::Deadline);

        assert!(!deadline_age_escalated(0, 89));
        assert!(deadline_age_escalated(0, 90));
        assert!(!deadline_age_escalated(1, 44));
        assert!(deadline_age_escalated(1, 45));
        assert!(!deadline_age_escalated(2, 19));
        assert!(deadline_age_escalated(2, 20));
        // Class 3 realtime FIFO ring must never be escalated/reordered by this policy.
        assert!(!deadline_age_escalated(3, u64::MAX));
    }

    #[test]
    fn sustained_load_bounded_fairness_prevents_rt_and_aged_starvation() {
        // Baseline never distinguishes tiers regardless of age or streak.
        assert_eq!(select_lane_tier(0, 500, false, 10, true), 0);
        assert_eq!(select_lane_tier(3, 0, false, 10, true), 0);

        // 240-tick sustained contention: continuous class-3 RT stream + continuous
        // aged class-1 (road/building) stream under Deadline policy.
        let mut rt_streak = 0u8;
        let mut rt_served = 0u32;
        let mut aged_served = 0u32;
        let mut max_consecutive_rt = 0u32;
        let mut cur_rt_run = 0u32;
        let mut cur_aged_run = 0u32;
        let mut max_consecutive_aged = 0u32;

        for _ in 0..240 {
            let rt_tier = select_lane_tier(3, 0, true, rt_streak, true);
            let aged_tier = select_lane_tier(1, 80, true, rt_streak, true);
            let fresh_tier = select_lane_tier(1, 5, true, rt_streak, true);
            assert!(fresh_tier > rt_tier && fresh_tier > aged_tier);
            if rt_tier <= aged_tier {
                rt_served += 1;
                rt_streak = rt_streak.saturating_add(1);
                cur_rt_run += 1;
                cur_aged_run = 0;
                max_consecutive_rt = max_consecutive_rt.max(cur_rt_run);
            } else {
                aged_served += 1;
                rt_streak = 0;
                cur_aged_run += 1;
                cur_rt_run = 0;
                max_consecutive_aged = max_consecutive_aged.max(cur_aged_run);
            }
        }
        // Strictly bounded 4:1 ratio: RT served 192 times, aged served 48 times.
        assert_eq!(rt_served, 192);
        assert_eq!(aged_served, 48);
        assert_eq!(max_consecutive_rt, u32::from(MAX_RT_BEFORE_AGED));
        assert_eq!(max_consecutive_aged, 1);
    }
}
