use crate::model::SessionRef;
use std::collections::{HashMap, VecDeque};
#[derive(Debug, Clone)]
pub struct Sample {
    pub timestamp: f64,
    pub down: Option<f64>,
    pub up: Option<f64>,
}
#[derive(Default)]
struct Stream {
    baseline: Option<(f64, u64, u64)>,
    last_time: Option<f64>,
    last_counters: Option<(u64, u64)>,
    samples: VecDeque<Sample>,
}
#[derive(Default)]
pub struct Telemetry {
    streams: HashMap<SessionRef, Stream>,
}
impl Stream {
    fn push(&mut self, s: Sample) {
        let now = s.timestamp;
        self.samples.push_back(s);
        while self.samples.len() > 120
            || self
                .samples
                .front()
                .is_some_and(|s| now - s.timestamp > 60.0)
        {
            self.samples.pop_front();
        }
    }
    fn gap(&mut self, t: f64) {
        self.baseline = None;
        self.last_counters = None;
        self.last_time = Some(t);
        self.push(Sample {
            timestamp: t,
            down: None,
            up: None,
        });
    }
}
impl Telemetry {
    pub fn sample(&mut self, s: SessionRef, t: f64, counters: Option<(u64, u64)>) {
        if !t.is_finite() {
            return;
        }
        let stream = self.streams.entry(s).or_default();
        if stream.last_time.is_some_and(|last| t <= last) {
            return;
        }
        if stream.last_time.is_some_and(|last| t - last > 2.5) {
            stream.baseline = None;
            stream.last_counters = None;
        }
        stream.last_time = Some(t);
        let Some((rx, tx)) = counters else {
            stream.gap(t);
            return;
        };
        let reset = stream.last_counters.is_some_and(|(r, x)| rx < r || tx < x);
        stream.last_counters = Some((rx, tx));
        if reset {
            stream.gap(t);
            stream.baseline = Some((t, rx, tx));
            stream.last_counters = Some((rx, tx));
            return;
        }
        let Some((prev, a, b)) = stream.baseline else {
            stream.baseline = Some((t, rx, tx));
            stream.push(Sample {
                timestamp: t,
                down: None,
                up: None,
            });
            return;
        };
        if rx < a || tx < b {
            stream.gap(t);
            stream.baseline = Some((t, rx, tx));
            return;
        }
        let dt = t - prev;
        if dt < 0.45 {
            return;
        }
        stream.baseline = Some((t, rx, tx));
        stream.push(Sample {
            timestamp: t,
            down: Some((rx - a) as f64 / dt),
            up: Some((tx - b) as f64 / dt),
        });
    }
    pub fn samples(&self, s: &SessionRef) -> VecDeque<Sample> {
        self.streams
            .get(s)
            .map(|s| s.samples.clone())
            .unwrap_or_default()
    }
    pub fn reconnect(&mut self, s: &SessionRef, t: f64) {
        if t.is_finite() {
            self.streams.entry(s.clone()).or_default().gap(t);
        }
    }
    pub fn on_wake(&mut self, t: f64) {
        if t.is_finite() {
            for stream in self.streams.values_mut() {
                stream.gap(t);
            }
        }
    }
    pub fn remove(&mut self, s: &SessionRef) {
        self.streams.remove(s);
    }
}
