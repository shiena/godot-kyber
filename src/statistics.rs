// SPDX-FileCopyrightText: 2026 KOGA Mitsuhiro
// SPDX-License-Identifier: MIT

//! Bounded timing samples. Only clock-compensated SDK timestamps cross machines.
use godot::prelude::*;
use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};

const SAMPLES: usize = 120;

// The SDK can deliver partial rows after its two-second collection window.
#[derive(Debug, serde::Deserialize)]
pub struct FrameTiming {
    pub display: u32,
    pub offset: Option<i64>,
    pts: u64,
    acquired: Option<i64>,
    encoding: Option<i64>,
    encoded: Option<i64>,
    sent: Option<i64>,
    received: Option<i64>,
    decoding: Option<i64>,
    decoded: Option<i64>,
}

#[derive(Default)]
pub struct Statistics {
    uploads: VecDeque<(u64, i64)>,
    acquisitions: VecDeque<(u64, i64)>,
    samples: BTreeMap<&'static str, VecDeque<f64>>,
}

impl Statistics {
    pub fn record(&mut self, name: &'static str, duration: Duration) {
        let values = self.samples.entry(name).or_default();
        if values.len() == SAMPLES {
            values.pop_front();
        }
        values.push_back(duration.as_secs_f64() * 1000.0);
    }

    fn span(&mut self, name: &'static str, start: Option<i64>, end: Option<i64>) {
        if let (Some(start), Some(end)) = (start, end)
            && let Some(delta) = end.checked_sub(start)
            && let Ok(us) = u64::try_from(delta)
        {
            self.record(name, Duration::from_micros(us));
        }
    }

    fn pair(&mut self, pts: u64, time: i64, upload: bool) {
        let (own, other) = if upload {
            (&mut self.uploads, &mut self.acquisitions)
        } else {
            (&mut self.acquisitions, &mut self.uploads)
        };
        if let Some(index) = other.iter().position(|entry| entry.0 == pts) {
            let (_, matching) = other.remove(index).unwrap();
            let (start, end) = if upload {
                (matching, time)
            } else {
                (time, matching)
            };
            self.span("end_to_end", Some(start), Some(end));
        } else {
            if own.len() == 512 {
                own.pop_front();
            }
            own.push_back((pts, time));
        }
    }

    pub fn uploaded(&mut self, pts: u64, time: i64) {
        self.pair(pts, time, true);
    }

    pub fn host(&mut self, row: FrameTiming) {
        self.span("decode_queue", row.received, row.decoding);
        self.span("decode", row.decoding, row.decoded);
        self.span("encode", row.encoding, row.encoded);
        if row.offset.is_some() {
            self.span("network", row.sent, row.received);
            self.span("source_to_receive", row.acquired, row.received);
            if let Some(acquired) = row.acquired {
                self.pair(row.pts, acquired, false);
            }
        }
    }

    pub fn dictionary(&self) -> VarDictionary {
        let mut result = VarDictionary::new();
        for name in [
            "av_sync",
            "capture",
            "encode",
            "network",
            "end_to_end",
            "decode",
            "decode_queue",
            "receive_to_ready",
            "source_to_receive",
            "source_to_ready",
            "receive_interval",
            "ready_interval",
            "display_interval",
            "queue",
            "texture_update",
        ] {
            let mut entry = VarDictionary::new();
            let values = self.samples.get(name);
            entry.set("available", values.is_some_and(|v| !v.is_empty()));
            entry.set("samples", values.map_or(0, |v| v.len()) as i64);
            if let Some(values) = values.filter(|v| !v.is_empty()) {
                let mut sorted: Vec<_> = values.iter().copied().collect();
                sorted.sort_by(f64::total_cmp);
                let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
                entry.set("last_ms", *values.back().unwrap());
                entry.set("mean_ms", mean);
                entry.set("max_ms", *sorted.last().unwrap());
                entry.set("p95_ms", sorted[(sorted.len() * 95).div_ceil(100) - 1]);
                if name.ends_with("_interval") {
                    entry.set("fps", if mean > 0.0 { 1000.0 / mean } else { 0.0 });
                }
            }
            result.set(name, &entry);
        }
        result.set(
            "end_to_end_latency_available",
            self.samples.contains_key("end_to_end"),
        );
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_only_uploaded_frames_with_compensated_capture_times() {
        let mut stats = Statistics::default();
        let row = |pts, offset| FrameTiming {
            display: 42,
            pts,
            offset,
            acquired: Some(1000),
            encoding: Some(1100),
            encoded: Some(1400),
            sent: Some(1500),
            received: Some(2500),
            decoding: Some(2600),
            decoded: Some(3000),
        };
        stats.uploaded(1, 5000);
        stats.host(row(1, None));
        stats.host(row(2, Some(12)));
        assert!(!stats.samples.contains_key("end_to_end"));
        stats.uploaded(2, 6000);
        stats.uploaded(3, 7000);
        stats.host(row(3, Some(12)));
        assert_eq!(stats.samples["end_to_end"], [5.0, 6.0]);
        assert_eq!(stats.samples["network"], [1.0, 1.0]);
        assert_eq!(stats.samples["decode"][0], 0.4);
        stats.span("network", Some(200), Some(100));
        assert_eq!(stats.samples["network"].len(), 2);
        for pts in 10..810 {
            stats.uploaded(pts, 9000);
        }
        assert_eq!(stats.uploads.len(), 512);
    }

    #[test]
    fn retains_only_the_latest_window() {
        let mut statistics = Statistics::default();
        for value in 0..200 {
            statistics.record("decode", Duration::from_millis(value));
        }
        let values = &statistics.samples["decode"];
        assert_eq!(values.len(), SAMPLES);
        assert_eq!(values.front(), Some(&80.0));
        assert_eq!(values.back(), Some(&199.0));
        assert!(!statistics.samples.contains_key("encode"));
    }
}
