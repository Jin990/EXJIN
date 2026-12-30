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
