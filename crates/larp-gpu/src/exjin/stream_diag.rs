//! EXJIN Stream Diagnostics — lock-free, release-safe observability for
//! storage latency, decompression latency, queue depth, starvation, pending
//! texture upgrades, and geometry residency (GPL-3.0-or-later).
//!
//! Designed to keep texture residency (`mips.rs` / `texheap.rs`) and geometry
//! residency (`pager.rs` / `pieces.rs`) strictly separate while correlating
//! shared DirectStorage pressure. Unavailable measurements are represented as
//! `None` (`unknown` in logs), never fabricated as `0`.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// Codec / stage tracked for decompression latency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecompressKind {
    Inflate = 0,
    BcPack = 1,
    Store = 2,
}

#[derive(Default)]
struct LatencyAgg {
    count: AtomicU64,
    sum_us: AtomicU64,
    max_us: AtomicU64,
}

impl LatencyAgg {
    const fn new() -> Self {
        Self {
            count: AtomicU64::new(0),
            sum_us: AtomicU64::new(0),
            max_us: AtomicU64::new(0),
        }
    }

    fn record(&self, us: u64) {
        self.count.fetch_add(1, Relaxed);
        self.sum_us.fetch_add(us, Relaxed);
        self.max_us.fetch_max(us, Relaxed);
    }

    fn snapshot(&self) -> (u64, Option<f64>, Option<f64>) {
        let count = self.count.load(Relaxed);
        if count == 0 {
            return (0, None, None);
        }
        let sum = self.sum_us.load(Relaxed);
        let max = self.max_us.load(Relaxed);
        (
            count,
            Some((sum as f64 / count as f64) / 1_000.0),
            Some(max as f64 / 1_000.0),
        )
    }

    #[cfg(test)]
    fn reset(&self) {
        self.count.store(0, Relaxed);
        self.sum_us.store(0, Relaxed);
        self.max_us.store(0, Relaxed);
    }
}

/// Process-wide lock-free streaming diagnostics counters.
pub struct StreamingDiagnostics {
    storage_read: LatencyAgg,
    decompress: [LatencyAgg; 3],
    gpu_residency: LatencyAgg,
    queue_seen: AtomicBool,
    queue_waiting: AtomicU64,
    queue_waiting_peak: AtomicU64,
    queue_running: AtomicU64,
    oldest_wait_ms: AtomicU64,
    oldest_wait_ms_peak: AtomicU64,
    staging_refusals: AtomicU64,
    head_bypasses: AtomicU64,
    max_head_bypasses: AtomicU64,
    late_seen: AtomicBool,
    late_resources: AtomicU64,
    missing_seen: AtomicBool,
    missing_resources: AtomicU64,
    churn_seen: AtomicBool,
    residency_churn: AtomicU64,
    tex_seen: AtomicBool,
    pending_tex_loaded: AtomicU64,
    pending_tex_loaded_peak: AtomicU64,
    geo_seen: AtomicBool,
    geo_last_batch_copies: AtomicU64,
    geo_last_batch_bytes: AtomicU64,
    geo_peak_batch_bytes: AtomicU64,
    geo_total_batches: AtomicU64,
    geo_total_bytes: AtomicU64,
}

impl StreamingDiagnostics {
    pub const fn new() -> Self {
        Self {
            storage_read: LatencyAgg::new(),
            decompress: [LatencyAgg::new(), LatencyAgg::new(), LatencyAgg::new()],
            gpu_residency: LatencyAgg::new(),
            queue_seen: AtomicBool::new(false),
            queue_waiting: AtomicU64::new(0),
            queue_waiting_peak: AtomicU64::new(0),
            queue_running: AtomicU64::new(0),
            oldest_wait_ms: AtomicU64::new(0),
            oldest_wait_ms_peak: AtomicU64::new(0),
            staging_refusals: AtomicU64::new(0),
            head_bypasses: AtomicU64::new(0),
            max_head_bypasses: AtomicU64::new(0),
            late_seen: AtomicBool::new(false),
            late_resources: AtomicU64::new(0),
            missing_seen: AtomicBool::new(false),
            missing_resources: AtomicU64::new(0),
            churn_seen: AtomicBool::new(false),
            residency_churn: AtomicU64::new(0),
            tex_seen: AtomicBool::new(false),
            pending_tex_loaded: AtomicU64::new(0),
            pending_tex_loaded_peak: AtomicU64::new(0),
            geo_seen: AtomicBool::new(false),
            geo_last_batch_copies: AtomicU64::new(0),
            geo_last_batch_bytes: AtomicU64::new(0),
            geo_peak_batch_bytes: AtomicU64::new(0),
            geo_total_batches: AtomicU64::new(0),
            geo_total_bytes: AtomicU64::new(0),
        }
    }

    pub fn note_storage_read_us(&self, us: u64) {
        self.storage_read.record(us);
    }

    pub fn note_decompress_us(&self, kind: DecompressKind, us: u64) {
        self.decompress[kind as usize].record(us);
    }

    pub fn note_gpu_residency_us(&self, us: u64) {
        self.gpu_residency.record(us);
    }

    pub fn note_late_resource(&self) {
        self.late_seen.store(true, Relaxed);
        self.late_resources.fetch_add(1, Relaxed);
    }

    pub fn note_missing_resource(&self) {
        self.missing_seen.store(true, Relaxed);
        self.missing_resources.fetch_add(1, Relaxed);
    }

    pub fn note_residency_churn(&self) {
        self.churn_seen.store(true, Relaxed);
        self.residency_churn.fetch_add(1, Relaxed);
    }

    pub fn note_storage_queue(&self, waiting: u64, running: u64, oldest_wait_ms: u64) {
        self.queue_seen.store(true, Relaxed);
        self.queue_waiting.store(waiting, Relaxed);
        self.queue_waiting_peak.fetch_max(waiting, Relaxed);
        self.queue_running.store(running, Relaxed);
        self.oldest_wait_ms.store(oldest_wait_ms, Relaxed);
        self.oldest_wait_ms_peak.fetch_max(oldest_wait_ms, Relaxed);
    }

    pub fn note_staging_refusal(&self) {
        self.staging_refusals.fetch_add(1, Relaxed);
    }

    pub fn note_head_bypass(&self, cumulative: u64) {
        self.head_bypasses.fetch_add(1, Relaxed);
        self.max_head_bypasses.fetch_max(cumulative, Relaxed);
    }

    pub fn note_pending_texture_loaded(&self, count: u64) {
        self.tex_seen.store(true, Relaxed);
        self.pending_tex_loaded.store(count, Relaxed);
        self.pending_tex_loaded_peak.fetch_max(count, Relaxed);
    }

    pub fn note_geometry_uploads(&self, copies: u64, bytes: u64) {
        if copies == 0 && bytes == 0 {
            return;
        }
        self.geo_seen.store(true, Relaxed);
        self.geo_last_batch_copies.store(copies, Relaxed);
        self.geo_last_batch_bytes.store(bytes, Relaxed);
        self.geo_peak_batch_bytes.fetch_max(bytes, Relaxed);
        self.geo_total_batches.fetch_add(1, Relaxed);
        self.geo_total_bytes.fetch_add(bytes, Relaxed);
    }

    pub fn snapshot(&self) -> StreamingSnapshot {
        let (read_count, read_avg_ms, read_max_ms) = self.storage_read.snapshot();
        let (inflate_count, inflate_avg_ms, inflate_max_ms) =
            self.decompress[DecompressKind::Inflate as usize].snapshot();
        let (bcpack_count, bcpack_avg_ms, bcpack_max_ms) =
            self.decompress[DecompressKind::BcPack as usize].snapshot();
        let (store_count, store_avg_ms, store_max_ms) =
            self.decompress[DecompressKind::Store as usize].snapshot();
        let (residency_count, residency_avg_ms, residency_max_ms) = self.gpu_residency.snapshot();

        let queue_seen = self.queue_seen.load(Relaxed);
        let tex_seen = self.tex_seen.load(Relaxed);
        let geo_seen = self.geo_seen.load(Relaxed);

        StreamingSnapshot {
            read_count,
            read_avg_ms,
            read_max_ms,
            inflate_count,
            inflate_avg_ms,
            inflate_max_ms,
            bcpack_count,
            bcpack_avg_ms,
            bcpack_max_ms,
            store_count,
            store_avg_ms,
            store_max_ms,
            residency_count,
            residency_avg_ms,
            residency_max_ms,
            queue_waiting: queue_seen.then(|| self.queue_waiting.load(Relaxed)),
            queue_waiting_peak: queue_seen.then(|| self.queue_waiting_peak.load(Relaxed)),
            queue_running: queue_seen.then(|| self.queue_running.load(Relaxed)),
            oldest_wait_ms: queue_seen.then(|| self.oldest_wait_ms.load(Relaxed)),
            oldest_wait_ms_peak: queue_seen.then(|| self.oldest_wait_ms_peak.load(Relaxed)),
            staging_refusals: self.staging_refusals.load(Relaxed),
            head_bypasses: self.head_bypasses.load(Relaxed),
            max_head_bypasses: self.max_head_bypasses.load(Relaxed),
            late_resources: self.late_seen.load(Relaxed).then(|| self.late_resources.load(Relaxed)),
            missing_resources: self.missing_seen.load(Relaxed).then(|| self.missing_resources.load(Relaxed)),
            residency_churn: self.churn_seen.load(Relaxed).then(|| self.residency_churn.load(Relaxed)),
            pending_tex_loaded: tex_seen.then(|| self.pending_tex_loaded.load(Relaxed)),
            pending_tex_loaded_peak: tex_seen.then(|| self.pending_tex_loaded_peak.load(Relaxed)),
            geo_last_batch_copies: geo_seen.then(|| self.geo_last_batch_copies.load(Relaxed)),
            geo_last_batch_mb: geo_seen
                .then(|| self.geo_last_batch_bytes.load(Relaxed) as f64 / (1024.0 * 1024.0)),
            geo_peak_batch_mb: geo_seen
                .then(|| self.geo_peak_batch_bytes.load(Relaxed) as f64 / (1024.0 * 1024.0)),
            geo_total_batches: geo_seen.then(|| self.geo_total_batches.load(Relaxed)),
            geo_total_mb: geo_seen
                .then(|| self.geo_total_bytes.load(Relaxed) as f64 / (1024.0 * 1024.0)),
        }
    }

    #[cfg(test)]
    pub fn reset(&self) {
        self.storage_read.reset();
        for d in &self.decompress {
            d.reset();
        }
        self.gpu_residency.reset();
        self.queue_seen.store(false, Relaxed);
        self.queue_waiting.store(0, Relaxed);
        self.queue_waiting_peak.store(0, Relaxed);
        self.queue_running.store(0, Relaxed);
        self.oldest_wait_ms.store(0, Relaxed);
        self.oldest_wait_ms_peak.store(0, Relaxed);
        self.staging_refusals.store(0, Relaxed);
        self.head_bypasses.store(0, Relaxed);
        self.max_head_bypasses.store(0, Relaxed);
        self.late_seen.store(false, Relaxed);
        self.late_resources.store(0, Relaxed);
        self.missing_seen.store(false, Relaxed);
        self.missing_resources.store(0, Relaxed);
        self.churn_seen.store(false, Relaxed);
        self.residency_churn.store(0, Relaxed);
        self.tex_seen.store(false, Relaxed);
        self.pending_tex_loaded.store(0, Relaxed);
        self.pending_tex_loaded_peak.store(0, Relaxed);
        self.geo_seen.store(false, Relaxed);
        self.geo_last_batch_copies.store(0, Relaxed);
        self.geo_last_batch_bytes.store(0, Relaxed);
        self.geo_peak_batch_bytes.store(0, Relaxed);
        self.geo_total_batches.store(0, Relaxed);
        self.geo_total_bytes.store(0, Relaxed);
    }
}

/// Immutable point-in-time snapshot of streaming, decompression, texture, and
/// geometry residency diagnostics.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreamingSnapshot {
    pub read_count: u64,
    pub read_avg_ms: Option<f64>,
    pub read_max_ms: Option<f64>,
    pub inflate_count: u64,
    pub inflate_avg_ms: Option<f64>,
    pub inflate_max_ms: Option<f64>,
    pub bcpack_count: u64,
    pub bcpack_avg_ms: Option<f64>,
    pub bcpack_max_ms: Option<f64>,
    pub store_count: u64,
    pub store_avg_ms: Option<f64>,
    pub store_max_ms: Option<f64>,
    pub residency_count: u64,
    pub residency_avg_ms: Option<f64>,
    pub residency_max_ms: Option<f64>,
    pub queue_waiting: Option<u64>,
    pub queue_waiting_peak: Option<u64>,
    pub queue_running: Option<u64>,
    pub oldest_wait_ms: Option<u64>,
    pub oldest_wait_ms_peak: Option<u64>,
    pub staging_refusals: u64,
    pub head_bypasses: u64,
    pub max_head_bypasses: u64,
    pub late_resources: Option<u64>,
    pub missing_resources: Option<u64>,
    pub residency_churn: Option<u64>,
    pub pending_tex_loaded: Option<u64>,
    pub pending_tex_loaded_peak: Option<u64>,
    pub geo_last_batch_copies: Option<u64>,
    pub geo_last_batch_mb: Option<f64>,
    pub geo_peak_batch_mb: Option<f64>,
    pub geo_total_batches: Option<u64>,
    pub geo_total_mb: Option<f64>,
}

fn fmt_opt_u64(v: Option<u64>) -> String {
    v.map_or_else(|| "unknown".to_owned(), |n| n.to_string())
}

fn fmt_opt_f64(v: Option<f64>) -> String {
    v.map_or_else(|| "unknown".to_owned(), |n| format!("{n:.2}"))
}

impl StreamingSnapshot {
    pub fn to_log_line(&self) -> String {
        format!(
            "read_n={} read_avg_ms={} read_max_ms={} \
             inflate_n={} inflate_avg_ms={} inflate_max_ms={} \
             bcpack_n={} bcpack_avg_ms={} bcpack_max_ms={} \
             store_n={} store_avg_ms={} store_max_ms={} \
             residency_n={} residency_avg_ms={} residency_max_ms={} \
             q_wait={} q_wait_peak={} q_run={} q_oldest_ms={} q_oldest_peak_ms={} \
             staging_refusals={} head_bypasses={} max_head_bypasses={} \
             late_resources={} missing_resources={} residency_churn={} \
             tex_pending={} tex_pending_peak={} \
             geo_last_copies={} geo_last_mb={} geo_peak_mb={} geo_batches={} geo_total_mb={}",
            self.read_count,
            fmt_opt_f64(self.read_avg_ms),
            fmt_opt_f64(self.read_max_ms),
            self.inflate_count,
            fmt_opt_f64(self.inflate_avg_ms),
            fmt_opt_f64(self.inflate_max_ms),
            self.bcpack_count,
            fmt_opt_f64(self.bcpack_avg_ms),
            fmt_opt_f64(self.bcpack_max_ms),
            self.store_count,
            fmt_opt_f64(self.store_avg_ms),
            fmt_opt_f64(self.store_max_ms),
            self.residency_count,
            fmt_opt_f64(self.residency_avg_ms),
            fmt_opt_f64(self.residency_max_ms),
            fmt_opt_u64(self.queue_waiting),
            fmt_opt_u64(self.queue_waiting_peak),
            fmt_opt_u64(self.queue_running),
            fmt_opt_u64(self.oldest_wait_ms),
            fmt_opt_u64(self.oldest_wait_ms_peak),
            self.staging_refusals,
            self.head_bypasses,
            self.max_head_bypasses,
            fmt_opt_u64(self.late_resources),
            fmt_opt_u64(self.missing_resources),
            fmt_opt_u64(self.residency_churn),
            fmt_opt_u64(self.pending_tex_loaded),
            fmt_opt_u64(self.pending_tex_loaded_peak),
            fmt_opt_u64(self.geo_last_batch_copies),
            fmt_opt_f64(self.geo_last_batch_mb),
            fmt_opt_f64(self.geo_peak_batch_mb),
            fmt_opt_u64(self.geo_total_batches),
            fmt_opt_f64(self.geo_total_mb),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unmeasured_subsystems_report_unknown_never_fabricated_zero() {
        let diag = StreamingDiagnostics::new();
        let snap = diag.snapshot();
        assert_eq!(snap.read_avg_ms, None);
        assert_eq!(snap.inflate_max_ms, None);
        assert_eq!(snap.bcpack_avg_ms, None);
        assert_eq!(snap.residency_avg_ms, None);
        assert_eq!(snap.queue_waiting, None);
        assert_eq!(snap.late_resources, None);
        assert_eq!(snap.missing_resources, None);
        assert_eq!(snap.residency_churn, None);
        assert_eq!(snap.pending_tex_loaded, None);
        assert_eq!(snap.geo_last_batch_copies, None);
        let line = snap.to_log_line();
        assert!(line.contains("read_avg_ms=unknown"));
        assert!(line.contains("residency_avg_ms=unknown"));
        assert!(line.contains("q_wait=unknown"));
        assert!(line.contains("late_resources=unknown"));
        assert!(line.contains("missing_resources=unknown"));
        assert!(line.contains("residency_churn=unknown"));
        assert!(line.contains("tex_pending=unknown"));
        assert!(line.contains("geo_last_copies=unknown"));
    }

    #[test]
    fn tracks_storage_decompress_queue_texture_and_geometry_separately() {
        let diag = StreamingDiagnostics::new();
        diag.note_storage_read_us(2_000);
        diag.note_storage_read_us(6_000);
        diag.note_decompress_us(DecompressKind::Inflate, 1_500);
        diag.note_decompress_us(DecompressKind::BcPack, 4_000);
        diag.note_decompress_us(DecompressKind::Store, 500);
        diag.note_gpu_residency_us(3_000);
        diag.note_gpu_residency_us(7_000);
        diag.note_storage_queue(12, 4, 85);
        diag.note_storage_queue(2, 1, 10);
        diag.note_staging_refusal();
        diag.note_head_bypass(3);
        diag.note_late_resource();
        diag.note_missing_resource();
        diag.note_residency_churn();
        diag.note_pending_texture_loaded(7);
        diag.note_pending_texture_loaded(2);
        diag.note_geometry_uploads(4, 8 << 20);
        diag.note_geometry_uploads(2, 4 << 20);

        let s = diag.snapshot();
        assert_eq!(s.read_count, 2);
        assert_eq!(s.read_avg_ms, Some(4.0));
        assert_eq!(s.read_max_ms, Some(6.0));
        assert_eq!(s.inflate_avg_ms, Some(1.5));
        assert_eq!(s.bcpack_avg_ms, Some(4.0));
        assert_eq!(s.store_avg_ms, Some(0.5));
        assert_eq!(s.residency_count, 2);
        assert_eq!(s.residency_avg_ms, Some(5.0));
        assert_eq!(s.residency_max_ms, Some(7.0));
        assert_eq!(s.queue_waiting, Some(2));
        assert_eq!(s.queue_waiting_peak, Some(12));
        assert_eq!(s.queue_running, Some(1));
        assert_eq!(s.oldest_wait_ms, Some(10));
        assert_eq!(s.oldest_wait_ms_peak, Some(85));
        assert_eq!(s.staging_refusals, 1);
        assert_eq!(s.head_bypasses, 1);
        assert_eq!(s.max_head_bypasses, 3);
        assert_eq!(s.late_resources, Some(1));
        assert_eq!(s.missing_resources, Some(1));
        assert_eq!(s.residency_churn, Some(1));
        assert_eq!(s.pending_tex_loaded, Some(2));
        assert_eq!(s.pending_tex_loaded_peak, Some(7));
        assert_eq!(s.geo_last_batch_copies, Some(2));
        assert_eq!(s.geo_peak_batch_mb, Some(8.0));
        assert_eq!(s.geo_total_batches, Some(2));
        assert_eq!(s.geo_total_mb, Some(12.0));
    }
}
