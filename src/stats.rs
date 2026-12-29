use serde::Serialize;
use std::collections::HashSet;

/// Numerically stable online accumulator using Chan's parallel Welford algorithm.
/// Supports associative merging across Rayon worker chunks.
#[derive(Debug, Clone)]
pub struct NumericAccumulator {
    pub count: u64,
    pub mean: f64,
    pub m2: f64,
    pub sum: f64,
    pub min: f64,
    pub max: f64,
}

impl Default for NumericAccumulator {
    fn default() -> Self {
        Self {
            count: 0,
            mean: 0.0,
            m2: 0.0,
            sum: 0.0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
        }
    }
}

impl NumericAccumulator {
    pub fn push(&mut self, x: f64) {
        if !x.is_finite() {
            return;
        }
        self.count += 1;
        self.sum += x;
        if x < self.min {
            self.min = x;
        }
        if x > self.max {
            self.max = x;
        }
        let delta = x - self.mean;
        self.mean += delta / self.count as f64;
        let delta2 = x - self.mean;
        self.m2 += delta * delta2;
    }

    /// Merge another partial accumulator using Chan's parallel variance formula.
    pub fn merge(&mut self, other: &Self) {
        if other.count == 0 {
            return;
        }
        if self.count == 0 {
            *self = other.clone();
            return;
        }
        let n_a = self.count as f64;
        let n_b = other.count as f64;
        let n = n_a + n_b;
        let delta = other.mean - self.mean;

        self.mean = (self.mean * n_a + other.mean * n_b) / n;
        self.m2 = self.m2 + other.m2 + delta * delta * (n_a * n_b / n);
        self.count += other.count;
        self.sum += other.sum;
        self.min = self.min.min(other.min);
        self.max = self.max.max(other.max);
    }

    pub fn variance(&self) -> Option<f64> {
        if self.count < 2 {
            None
        } else {
            Some(self.m2 / (self.count - 1) as f64)
        }
    }

    pub fn stddev(&self) -> Option<f64> {
        self.variance().map(f64::sqrt)
    }
}

/// Per-column accumulator merged across parallel chunks.
#[derive(Debug, Default, Clone)]
pub struct ColumnAccumulator {
    pub total_rows: u64,
    pub null_count: u64,
    pub numeric: NumericAccumulator,
    pub distinct_sample: HashSet<String>,
    pub distinct_capped: bool,
}

const MAX_DISTINCT_TRACK: usize = 50_000;

impl ColumnAccumulator {
    pub fn push(&mut self, raw: &str) {
        self.total_rows += 1;
        let s = raw.trim();
        if s.is_empty() || s.eq_ignore_ascii_case("null") {
            self.null_count += 1;
            return;
        }
        if let Ok(v) = s.parse::<f64>() {
            self.numeric.push(v);
        }
        if !self.distinct_capped {
            if self.distinct_sample.len() < MAX_DISTINCT_TRACK {
                self.distinct_sample.insert(s.to_string());
            } else {
                self.distinct_capped = true;
            }
        }
    }

    pub fn merge(&mut self, other: Self) {
        self.total_rows += other.total_rows;
        self.null_count += other.null_count;
        self.numeric.merge(&other.numeric);
        if other.distinct_capped {
            self.distinct_capped = true;
        }
        if !self.distinct_capped {
            for item in other.distinct_sample {
                if self.distinct_sample.len() < MAX_DISTINCT_TRACK {
                    self.distinct_sample.insert(item);
                } else {
                    self.distinct_capped = true;
                    break;
                }
            }
        }
    }
}

/// Final summary statistics for a column.
#[derive(Debug, Clone, Serialize)]
pub struct ColumnStats {
    pub column: String,
    pub count: u64,
    pub nulls: u64,
    pub distinct: usize,
    pub distinct_capped: bool,
    pub numeric_count: u64,
    pub sum: Option<f64>,
    pub mean: Option<f64>,
    pub stddev: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl ColumnStats {
    pub fn from_accumulator(name: String, acc: ColumnAccumulator) -> Self {
        let has_num = acc.numeric.count > 0;
        Self {
            column: name,
            count: acc.total_rows,
            nulls: acc.null_count,
            distinct: acc.distinct_sample.len(),
            distinct_capped: acc.distinct_capped,
            numeric_count: acc.numeric.count,
            sum: has_num.then_some(acc.numeric.sum),
            mean: has_num.then_some(acc.numeric.mean),
            stddev: acc.numeric.stddev(),
            min: has_num.then_some(acc.numeric.min),
            max: has_num.then_some(acc.numeric.max),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_welford_merge_matches_sequential() {
        let data = [10.0, 20.0, 30.0, 42.5, 100.0, 5.5, 88.0, 12.0];
        let mut seq = NumericAccumulator::default();
        for &x in &data {
            seq.push(x);
        }

        let mut left = NumericAccumulator::default();
        for &x in &data[..4] {
            left.push(x);
        }
        let mut right = NumericAccumulator::default();
        for &x in &data[4..] {
            right.push(x);
        }
        left.merge(&right);

        assert_eq!(seq.count, left.count);
        assert!((seq.mean - left.mean).abs() < 1e-10);
        assert!((seq.stddev().unwrap() - left.stddev().unwrap()).abs() < 1e-10);
        assert!((seq.sum - left.sum).abs() < 1e-10);
    }
}
