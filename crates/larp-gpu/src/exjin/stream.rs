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

    /// Marks `id` as evicted at `frame` so rapid thrashing is damped.
    pub fn note_evicted(&mut self, id: u64, frame: u64) {
        self.evicted_at.insert(id, frame);
    }

    /// Removes stale cooldown entries older than `cooldown` frames.
    pub fn prune_cooldowns(&mut self, now_frame: u64) {
        let cd = self.cfg.eviction_cooldown_frames;
        self.evicted_at.retain(|_, &mut at| now_frame.saturating_sub(at) < cd);
    }

    /// Enqueues a request unless suppressed by eviction cooldown or queue limit.
    /// Urgent visible requests bypass cooldown and can displace a prefetch item.
    pub fn enqueue(&mut self, req: StreamRequest, now_frame: u64) -> bool {
        if req.priority != StreamPriority::UrgentVisible
            && let Some(&at) = self.evicted_at.get(&req.id)
            && now_frame.saturating_sub(at) < self.cfg.eviction_cooldown_frames
        {
            self.suppressed_cooldown = self.suppressed_cooldown.saturating_add(1);
            return false;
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

    /// Computes a frame-time-adaptive streaming budget (slow frames throttle
    /// speculative burst without starving urgent visible work).
    pub fn adapt_budget(&self, last_frame_us: u32, moving_fast: bool) -> FrameBudget {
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
        let speed_scale = if moving_fast { 0.85 } else { 1.0 };
        let f = scale * speed_scale;

        let span_u = self.cfg.max_uploads_per_frame.saturating_sub(self.cfg.min_uploads_per_frame) as f64;
        let max_uploads = self.cfg.min_uploads_per_frame + (span_u * f).round() as usize;
        let span_b = self.cfg.max_bytes_per_frame.saturating_sub(self.cfg.min_bytes_per_frame) as f64;
        let max_bytes = self.cfg.min_bytes_per_frame + (span_b * f).round() as u64;
        FrameBudget { max_uploads, max_bytes }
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

    /// Selects the highest-priority requests fitting within `budget`.
    pub fn drain_next_batch(&mut self, budget: FrameBudget) -> Vec<StreamRequest> {
        if self.queue.is_empty() || budget.max_uploads == 0 {
            return Vec::new();
        }
        let mut items: Vec<StreamRequest> = self.queue.drain(..).collect();
        items.sort_by_key(|r| (r.priority, r.queued_frame));

        let mut selected = Vec::new();
        let mut bytes_used = 0u64;
        let mut remaining = VecDeque::new();

        for item in items {
            let fits_count = selected.len() < budget.max_uploads;
            let fits_bytes = selected.is_empty() || bytes_used.saturating_add(item.size_bytes) <= budget.max_bytes;
            if fits_count && fits_bytes {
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
        sc.prune_cooldowns(200);
        assert!(sc.enqueue(req(42, StreamPriority::Distant, 4, true, true), 200));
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
}
