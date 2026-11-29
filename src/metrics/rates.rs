//! Turning running totals into rates: the change between two samples, divided by the time
//! between them.

use std::collections::HashMap;
use std::mem;
use std::time::{Duration, Instant};

use super::Throughput;

/// Samples closer together than this give no rate: the change is too small to mean anything.
const MIN_WINDOW: Duration = Duration::from_millis(100);

/// A system-wide total remembered from the previous sample.
pub(super) struct Baseline<T> {
    value: Option<T>,
    taken_at: Instant,
}

/// A total before and after, and the seconds between the two.
pub(super) struct Change<T> {
    pub before: T,
    pub after: T,
    pub seconds: f64,
}

impl<T: Copy> Baseline<T> {
    pub fn new(value: Option<T>) -> Self {
        Baseline {
            value,
            taken_at: Instant::now(),
        }
    }

    /// Reads the total again and returns how it changed; the new total becomes the baseline.
    /// Called again within [`MIN_WINDOW`], it reads nothing, keeps the baseline and returns
    /// `None`.
    pub fn advance(&mut self, read: impl FnOnce() -> Option<T>) -> Option<Change<T>> {
        let now = Instant::now();
        let window = now.duration_since(self.taken_at);
        if window < MIN_WINDOW {
            return None;
        }
        let after = read();
        let before = mem::replace(&mut self.value, after);
        self.taken_at = now;
        Some(Change {
            before: before?,
            after: after?,
            seconds: window.as_secs_f64(),
        })
    }
}

/// Two running totals for one process: bytes read and written, bytes received and sent, or GPU
/// nanoseconds (in `inbound` only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Totals {
    pub inbound: u64,
    pub outbound: u64,
}

/// Remembers every process's totals from the previous sample.
#[derive(Default)]
pub(super) struct ProcessRates {
    previous: HashMap<i32, Totals>,
    previous_at: Option<Instant>,
}

impl ProcessRates {
    /// Each process's change per second since the previous call: busiest first, at most
    /// `limit`, leaving out those below `minimum`. `None` on the first call, when there is
    /// nothing to compare with yet.
    pub fn advance(
        &mut self,
        totals: HashMap<i32, Totals>,
        minimum: f64,
        limit: usize,
    ) -> Option<Vec<(i32, Throughput)>> {
        let now = Instant::now();
        let earlier = mem::replace(&mut self.previous, totals);
        let seconds = now
            .duration_since(self.previous_at.replace(now)?)
            .as_secs_f64();
        (seconds > 0.0).then(|| busiest(&earlier, &self.previous, seconds, minimum, limit))
    }
}

fn busiest(
    earlier: &HashMap<i32, Totals>,
    latest: &HashMap<i32, Totals>,
    seconds: f64,
    minimum: f64,
    limit: usize,
) -> Vec<(i32, Throughput)> {
    let mut rates: Vec<(i32, Throughput)> = latest
        .iter()
        .filter_map(|(&pid, after)| {
            let before = earlier.get(&pid)?;
            // A total that went down means the process was replaced or its counters were
            // reset: count that as nothing.
            let rate = Throughput {
                inbound: after.inbound.saturating_sub(before.inbound) as f64 / seconds,
                outbound: after.outbound.saturating_sub(before.outbound) as f64 / seconds,
            };
            (rate.total() >= minimum).then_some((pid, rate))
        })
        .collect();
    rates.sort_by(|a, b| b.1.total().total_cmp(&a.1.total()));
    rates.truncate(limit);
    rates
}

#[cfg(test)]
mod tests {
    use super::*;

    fn totals(entries: &[(i32, u64, u64)]) -> HashMap<i32, Totals> {
        entries
            .iter()
            .map(|&(pid, inbound, outbound)| (pid, Totals { inbound, outbound }))
            .collect()
    }

    #[test]
    fn busiest_sorts_by_total_and_applies_minimum_and_limit() {
        let earlier = totals(&[(1, 0, 0), (2, 100, 100), (3, 0, 0), (4, 0, 0)]);
        let latest = totals(&[
            (1, 2_000, 0),
            (2, 100, 100),
            (3, 4_000, 6_000),
            (4, 1_000, 0),
        ]);

        let rates = busiest(&earlier, &latest, 2.0, 600.0, 2);

        assert_eq!(rates.len(), 2);
        assert_eq!(
            rates[0],
            (
                3,
                Throughput {
                    inbound: 2_000.0,
                    outbound: 3_000.0
                }
            )
        );
        assert_eq!(rates[1].0, 1);
    }

    #[test]
    fn busiest_skips_new_processes_and_counts_a_reset_as_nothing() {
        let earlier = totals(&[(1, 5_000, 5_000)]);
        let latest = totals(&[(1, 100, 9_000), (2, 9_000, 9_000)]);

        let rates = busiest(&earlier, &latest, 1.0, 0.0, 10);

        assert_eq!(
            rates,
            vec![(
                1,
                Throughput {
                    inbound: 0.0,
                    outbound: 4_000.0
                }
            )]
        );
    }

    #[test]
    fn process_rates_need_two_samples() {
        let mut rates = ProcessRates::default();
        assert!(rates.advance(totals(&[(1, 0, 0)]), 0.0, 10).is_none());
        std::thread::sleep(Duration::from_millis(5));
        assert!(rates.advance(totals(&[(1, 10, 0)]), 0.0, 10).is_some());
    }

    #[test]
    fn baseline_gives_no_change_within_the_minimum_window() {
        let mut baseline = Baseline::new(Some(1u32));
        assert!(baseline.advance(|| Some(2)).is_none());
    }
}
