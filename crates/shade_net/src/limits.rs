use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Bucket {
    rate: f64,
    burst: f64,
    tokens: f64,
    last: Instant,
}

impl Bucket {
    pub fn new(rate: f64, burst: f64) -> Self {
        let burst = burst.max(rate).max(1.0);
        Self { rate: rate.max(1.0), burst, tokens: burst, last: Instant::now() }
    }

    fn refill(&mut self, now: Instant) {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + elapsed * self.rate).min(self.burst);
    }

    pub fn take(&mut self, amount: f64) -> Duration {
        self.refill(Instant::now());
        self.tokens -= amount;
        if self.tokens >= 0.0 {
            Duration::ZERO
        } else {
            Duration::from_secs_f64(-self.tokens / self.rate)
        }
    }
}

#[derive(Debug, Clone)]
pub struct RateLimit {
    bytes: Bucket,
    messages: Bucket,
}

impl RateLimit {
    pub fn new(bytes_per_second: u64, messages_per_second: u32) -> Self {
        Self {
            bytes: Bucket::new(bytes_per_second as f64, bytes_per_second as f64 * 2.0),
            messages: Bucket::new(messages_per_second as f64, messages_per_second as f64 * 2.0),
        }
    }

    pub fn charge(&mut self, bytes: usize) -> Duration {
        let bytes = self.bytes.take(bytes as f64);
        let messages = self.messages.take(1.0);
        bytes.max(messages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_allow_bursts_then_ask_to_wait() {
        let mut limit = RateLimit::new(1000, 10);
        let waited: Vec<Duration> = (0..25).map(|_| limit.charge(10)).collect();
        assert!(waited[..20].iter().all(|wait| wait.is_zero()));
        assert!(waited[24] > Duration::from_millis(300));
        let mut bytes = RateLimit::new(100, 1000);
        assert!(bytes.charge(150).is_zero());
        assert!(bytes.charge(100) >= Duration::from_millis(400));
    }
}
