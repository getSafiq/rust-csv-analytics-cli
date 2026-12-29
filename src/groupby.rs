use crate::error::{AnalyticsError, Result};
use crate::stats::NumericAccumulator;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AggFunc {
    Count,
    Sum,
    Avg,
    Min,
    Max,
    StdDev,
}

#[derive(Debug, Clone)]
pub struct AggSpec {
    pub func: AggFunc,
    pub col_idx: Option<usize>,
    pub label: String,
}

impl AggSpec {
    /// Parse specifications like "count", "sum:revenue", "avg:latency_ms".
    pub fn parse(raw: &str, headers: &[String]) -> Result<Self> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("count") {
            return Ok(Self {
                func: AggFunc::Count,
                col_idx: None,
                label: "count".to_string(),
            });
        }
        let (func_str, col_name) = trimmed
            .split_once(':')
            .ok_or_else(|| AnalyticsError::InvalidAggregation(trimmed.to_string()))?;
        let func = match func_str.to_ascii_lowercase().as_str() {
            "count" => AggFunc::Count,
            "sum" => AggFunc::Sum,
            "avg" | "mean" => AggFunc::Avg,
            "min" => AggFunc::Min,
            "max" => AggFunc::Max,
            "stddev" | "std" => AggFunc::StdDev,
            _ => return Err(AnalyticsError::InvalidAggregation(trimmed.to_string())),
        };
        let col_idx = headers
            .iter()
            .position(|h| h == col_name)
            .ok_or_else(|| AnalyticsError::UnknownColumn(col_name.to_string()))?;
        Ok(Self {
            func,
            col_idx: Some(col_idx),
            label: format!("{}_{}", func_str.to_ascii_lowercase(), col_name),
        })
    }
}

#[derive(Debug, Clone)]
pub struct GroupAccumulator {
    pub row_count: u64,
    pub aggs: Vec<NumericAccumulator>,
}

impl GroupAccumulator {
    pub fn new(num_aggs: usize) -> Self {
        Self {
            row_count: 0,
            aggs: vec![NumericAccumulator::default(); num_aggs],
        }
    }

    pub fn update(&mut self, row: &[String], specs: &[AggSpec]) {
        self.row_count += 1;
        for (i, spec) in specs.iter().enumerate() {
            if let Some(col_idx) = spec.col_idx {
                if let Some(cell) = row.get(col_idx) {
                    if let Ok(v) = cell.trim().parse::<f64>() {
                        self.aggs[i].push(v);
                    }
                }
            }
        }
    }

    pub fn merge(&mut self, other: Self) {
        self.row_count += other.row_count;
        for (a, b) in self.aggs.iter_mut().zip(&other.aggs) {
            a.merge(b);
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct GroupByResult {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub fn finalize_groups(
    groups: HashMap<Vec<String>, GroupAccumulator>,
    group_col_names: &[String],
    specs: &[AggSpec],
    sort_by: Option<&str>,
    desc: bool,
    limit: Option<usize>,
) -> Result<GroupByResult> {
    let mut headers = group_col_names.to_vec();
    for spec in specs {
        headers.push(spec.label.clone());
    }

    let mut materialized: Vec<(Vec<String>, Vec<f64>)> = groups
        .into_iter()
        .map(|(mut key, acc)| {
            let mut numeric_vals = Vec::with_capacity(specs.len());
            for (i, spec) in specs.iter().enumerate() {
                let val = match spec.func {
                    AggFunc::Count => acc.row_count as f64,
                    AggFunc::Sum => acc.aggs[i].sum,
                    AggFunc::Avg => {
                        if acc.aggs[i].count > 0 {
                            acc.aggs[i].mean
                        } else {
                            0.0
                        }
                    }
                    AggFunc::Min => {
                        if acc.aggs[i].count > 0 {
                            acc.aggs[i].min
                        } else {
                            0.0
                        }
                    }
                    AggFunc::Max => {
                        if acc.aggs[i].count > 0 {
                            acc.aggs[i].max
                        } else {
                            0.0
                        }
                    }
                    AggFunc::StdDev => acc.aggs[i].stddev().unwrap_or(0.0),
                };
                numeric_vals.push(val);
                if spec.func == AggFunc::Count {
                    key.push(acc.row_count.to_string());
                } else {
                    key.push(format!("{val:.4}"));
                }
            }
            (key, numeric_vals)
        })
        .collect();

    if let Some(col) = sort_by {
        let sort_idx = headers
            .iter()
            .position(|h| h == col)
            .ok_or_else(|| AnalyticsError::UnknownColumn(col.to_string()))?;
        let key_len = group_col_names.len();
        materialized.sort_by(|a, b| {
            let ord = if sort_idx >= key_len {
                let na = a.1[sort_idx - key_len];
                let nb = b.1[sort_idx - key_len];
                na.total_cmp(&nb)
            } else {
                a.0[sort_idx].cmp(&b.0[sort_idx])
            };
            if desc {
                ord.reverse()
            } else {
                ord
            }
        });
    } else {
        materialized.sort_by(|a, b| a.0.cmp(&b.0));
    }

    if let Some(n) = limit {
        materialized.truncate(n);
    }

    Ok(GroupByResult {
        headers,
        rows: materialized.into_iter().map(|(r, _)| r).collect(),
    })
}
