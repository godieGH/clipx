use std::time::{Duration, Instant};

#[allow(unused)]
#[derive(Debug, Default, Clone, Copy)]
pub struct OpStat {
    count: u64,
    total: Duration,
    max: Duration,
}

impl OpStat {
    pub fn record(&mut self, d: Duration) {
        self.count += 1;
        self.total += d;
        self.max = self.max.max(d);
    }

    pub fn count(&self) -> u64 {
        self.count
    }
    pub fn avg_us(&self) -> u64 {
        if self.count == 0 {
            0
        } else {
            (self.total.as_micros() / self.count as u128) as u64
        }
    }

    pub fn max_us(&self) -> u64 {
        self.max.as_micros() as u64
    }
}

pub struct SenderProfile {
    started_at: Instant,
    pub bytes: u64,
    pub read: OpStat,
    pub hash: OpStat,
    pub queue: OpStat,
    /// Time the sender was blocked because the window was full (or draining
    /// after EOF). Near zero means the receiver and wire keep up.
    pub ack_wait: OpStat,
    /// Per chunk: queued on the connection -> its acknowledgement arrived.
    /// Includes outbound queue, wire, receiver handler and the ack's return.
    pub ack_rtt: OpStat,
    /// Sender-side work to put one chunk on the wire (read + hash + queue).
    pub cycle: OpStat,
    pub notify: OpStat,
    /// Sum and count of the in-flight chunk count sampled at each send.
    pub window_sum: u64,
    pub window_samples: u64,
}

impl SenderProfile {
    pub fn new() -> Self {
        Self {
            started_at: Instant::now(),
            bytes: 0,
            read: Default::default(),
            hash: Default::default(),
            queue: Default::default(),
            ack_wait: Default::default(),
            ack_rtt: Default::default(),
            cycle: Default::default(),
            notify: Default::default(),
            window_sum: 0,
            window_samples: 0,
        }
    }
    pub fn log_summary(&self, file_id: &str, outcome: &str) {
        let secs = self.started_at.elapsed().as_secs_f64().max(0.001);
        let mb_per_s = self.bytes as f64 / 1_000_000.0 / secs;
        let window_avg = self.window_sum as f64 / self.window_samples.max(1) as f64;
        tracing::debug!(
            %file_id, outcome, chunks = self.cycle.count(), bytes = self.bytes,
            elapsed_ms = self.started_at.elapsed().as_millis() as u64,
            mb_per_s, window_avg,
            read_avg_us = self.read.avg_us(), read_max_us = self.read.max_us(),
            hash_avg_us = self.hash.avg_us(), hash_max_us = self.hash.max_us(),
            queue_avg_us = self.queue.avg_us(), queue_max_us = self.queue.max_us(),
            ack_wait_avg_us = self.ack_wait.avg_us(), ack_wait_max_us = self.ack_wait.max_us(),
            ack_wait_count = self.ack_wait.count(),
            ack_rtt_avg_us = self.ack_rtt.avg_us(), ack_rtt_max_us = self.ack_rtt.max_us(),
            cycle_avg_us = self.cycle.avg_us(), cycle_max_us = self.cycle.max_us(),
            notify_avg_us = self.notify.avg_us(), notify_max_us = self.notify.max_us(),
            "sender transfer profile"
        );
    }
}

pub struct ReceiverProfile {
    started_at: Instant,
    pub bytes: u64,
    pub hash: OpStat,
    pub seek: OpStat,
    pub write: OpStat,
    pub sync: OpStat,
    pub resume_state: OpStat,
    pub ack_queue: OpStat,
    pub handler: OpStat,
}

impl ReceiverProfile {
    pub fn new() -> Self {
        Self {
            started_at: Instant::now(),
            bytes: 0,
            hash: Default::default(),
            seek: Default::default(),
            write: Default::default(),
            sync: Default::default(),
            resume_state: Default::default(),
            ack_queue: Default::default(),
            handler: Default::default(),
        }
    }
    pub fn log_summary(&self, file_id: &str, outcome: &str) {
        tracing::debug!(
            %file_id, outcome, chunks = self.handler.count(), bytes = self.bytes,
            elapsed_ms = self.started_at.elapsed().as_millis() as u64,
            hash_avg_us = self.hash.avg_us(), hash_max_us = self.hash.max_us(),
            seek_avg_us = self.seek.avg_us(), write_avg_us = self.write.avg_us(),
            write_max_us = self.write.max_us(),
            sync_avg_us = self.sync.avg_us(), sync_max_us = self.sync.max_us(),
            resume_avg_us = self.resume_state.avg_us(), resume_max_us = self.resume_state.max_us(),
            ack_queue_avg_us = self.ack_queue.avg_us(),
            handler_avg_us = self.handler.avg_us(), handler_max_us = self.handler.max_us(),
            "receiver transfer profile"
        );
    }
}
