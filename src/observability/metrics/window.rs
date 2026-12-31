//! Duration summaries with fixed storage, independent of the scrape schedule.
use metrics::HistogramFn;
use std::sync::Mutex;
use std::time::Instant;

const PERIOD: u64 = 20;
const WINDOWS: usize = 3;
const STEPS: usize = 32;
const BINS: usize = 32 * STEPS + 2;
pub(super) const QUANTILES: [f64; 7] = [0., 0.5, 0.9, 0.95, 0.99, 0.999, 1.];

// The exponent selects a power of two in microseconds. The highest
// five fraction bits select one of 32 equal subdivisions of that range.
fn bin(seconds: f64) -> usize {
    let us = seconds * 1e6;
    if us < 1. {
        0
    } else if us >= (1u64 << 32) as f64 {
        BINS - 1
    } else {
        1 + ((us.to_bits() - 1f64.to_bits()) >> 47) as usize
    }
}

fn estimate(i: usize, min: f64, max: f64) -> f64 {
    match i {
        0 => 0.5e-6,
        i if i == BINS - 1 => max,
        i => f64::from_bits(1f64.to_bits() + ((i as u64 - 1) << 47) + (1 << 46)) / 1e6,
    }
    .clamp(min, max)
}

struct Segment {
    epoch: u64,
    bins: [u64; BINS],
    min: f64,
    max: f64,
}

impl Segment {
    fn empty(epoch: u64) -> Self {
        Self {
            epoch,
            bins: [0; BINS],
            min: f64::INFINITY,
            max: 0.,
        }
    }
}

struct State {
    segments: [Segment; WINDOWS],
    count: u64,
    sum: f64,
}

pub(super) struct Summary {
    origin: Instant,
    state: Mutex<State>,
}

impl Summary {
    pub(super) fn new() -> Self {
        Self {
            origin: Instant::now(),
            state: Mutex::new(State {
                segments: std::array::from_fn(|_| Segment::empty(0)),
                count: 0,
                sum: 0.,
            }),
        }
    }

    fn epoch(&self) -> u64 {
        self.origin.elapsed().as_secs() / PERIOD
    }

    fn update(state: &mut State, epoch: u64, value: f64) {
        let slot = &mut state.segments[epoch as usize % WINDOWS];
        if slot.epoch != epoch {
            *slot = Segment::empty(epoch);
        }
        slot.bins[bin(value)] += 1;
        slot.min = slot.min.min(value);
        slot.max = slot.max.max(value);
        state.count += 1;
        state.sum += value;
    }

    pub(super) fn snapshot(&self) -> Snapshot {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Snapshot::read(&state, self.epoch())
    }
}

impl HistogramFn for Summary {
    fn record(&self, value: f64) {
        if value.is_finite() && value >= 0. {
            // Read time under the lock so a delayed writer cannot rotate backwards.
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            Self::update(&mut state, self.epoch(), value);
        }
    }
}

pub(super) struct Snapshot {
    pub(super) count: u64,
    pub(super) sum: f64,
    bins: [u64; BINS],
    min: f64,
    max: f64,
}

impl Snapshot {
    fn read(state: &State, epoch: u64) -> Self {
        let mut snap = Self {
            count: state.count,
            sum: state.sum,
            min: f64::INFINITY,
            max: 0.,
            bins: [0; BINS],
        };
        for segment in &state.segments {
            if epoch.saturating_sub(segment.epoch) < WINDOWS as u64 && segment.min.is_finite() {
                snap.min = snap.min.min(segment.min);
                snap.max = snap.max.max(segment.max);
                for (dst, src) in snap.bins.iter_mut().zip(&segment.bins) {
                    *dst += src;
                }
            }
        }
        snap
    }

    pub(super) fn values(&self) -> [f64; 7] {
        let n = self.bins.iter().sum::<u64>();
        if n == 0 {
            return [0.; 7];
        }
        let mut i = 0;
        let mut seen = self.bins[0];
        QUANTILES.map(|q| {
            if q == 0. {
                return self.min;
            }
            if q == 1. {
                return self.max;
            }
            let rank = (n as f64 * q).ceil() as u64;
            while seen < rank && i < BINS - 1 {
                i += 1;
                seen += self.bins[i];
            }
            estimate(i, self.min, self.max)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{mem::size_of, sync::Arc, thread};

    #[test]
    fn quantiles_track_exact_ranks_without_retaining_samples() {
        let series = Summary::new();
        assert!(size_of::<Summary>() < 25 * 1024);
        let mut exact = Vec::new();
        for i in 1..=10000 {
            let seconds = 10f64.powf(-6. + 9. * i as f64 / 10000.);
            series.record(seconds);
            exact.push(seconds);
        }
        let q = series.snapshot().values();
        for (i, rank) in QUANTILES.iter().enumerate() {
            let v = exact[((rank * exact.len() as f64).ceil() as usize).saturating_sub(1)];
            assert!((q[i] - v).abs() <= v * 0.05, "{} vs {}", q[i], v);
        }
        assert_eq!(q[0], exact[0]);
        assert_eq!(q[6], *exact.last().unwrap());
    }

    #[test]
    fn rotation_and_idle_expire_only_the_window() {
        let s = Summary::new();
        let state = &mut *s.state.lock().unwrap();
        for i in 0..3 {
            Summary::update(state, i, 1. + i as f64);
        }
        assert_eq!(Snapshot::read(state, 2).values()[0], 1.);
        assert_eq!(Snapshot::read(state, 3).values()[0], 2.);
        Summary::update(state, 3, 4.);
        assert_eq!(Snapshot::read(state, 3).values()[0], 2.);
        let empty = Snapshot::read(state, 99);
        assert_eq!(empty.values(), [0.; 7]);
        assert_eq!((empty.count, empty.sum), (4, 10.));
        Summary::update(state, 99, 7.);
        let after = Snapshot::read(state, 99);
        assert_eq!(after.values(), [7.; 7]);
        assert_eq!((after.count, after.sum), (5, 17.));
    }

    #[test]
    fn zero_extremes_and_invalid_samples() {
        let s = Summary::new();
        for v in [f64::NAN, f64::INFINITY, -1., 0., 0.0000002, 1e-6, 4295.] {
            s.record(v);
        }
        let snap = s.snapshot();
        assert_eq!(snap.count, 4);
        assert!(snap.values().windows(2).all(|p| p[0] <= p[1]));
        assert_eq!(snap.values()[6], 4295.);
        assert_eq!(bin(1e-6), 1);
        assert_eq!(bin(4295.), BINS - 1);
    }

    #[test]
    fn a_million_concurrent_observations_use_only_the_preallocated_bins() {
        let s = Arc::new(Summary::new());
        let workers: Vec<_> = (0..8)
            .map(|_| {
                let s = s.clone();
                thread::spawn(move || {
                    for _ in 0..125000 {
                        s.record(0.125);
                    }
                })
            })
            .collect();
        for w in workers {
            let snap = s.snapshot();
            assert_eq!(snap.sum, snap.count as f64 * 0.125);
            w.join().unwrap();
        }
        let snap = s.snapshot();
        assert_eq!(snap.count, 1_000_000);
        assert_eq!(snap.sum, 125000.);
        assert_eq!(snap.values(), [0.125; 7]);
    }
}

#[cfg(test)]
#[test]
fn concurrent_writers_and_window_rollovers_preserve_totals() {
    use std::{sync::Arc, thread};
    let series = Arc::new(Summary::new());
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let s = series.clone();
            thread::spawn(move || {
                for _ in 0..10000 {
                    let mut state = s.state.lock().unwrap();
                    let epoch = state.count / 1000;
                    Summary::update(&mut state, epoch, 0.5);
                    if state.count % 1000 == 0 {
                        let snap = Snapshot::read(&state, epoch);
                        assert_eq!(snap.bins.iter().sum::<u64>(), snap.count.min(3000));
                        assert_eq!(snap.sum, snap.count as f64 / 2.);
                    }
                }
            })
        })
        .collect();
    for w in workers {
        w.join().unwrap();
    }
    let state = series.state.lock().unwrap();
    assert_eq!((state.count, state.sum), (40000, 20000.));
}
