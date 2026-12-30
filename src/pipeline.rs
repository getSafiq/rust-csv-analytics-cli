use crate::error::{AnalyticsError, Result};
use crate::filter::FilterExpr;
use crate::groupby::{finalize_groups, AggSpec, GroupAccumulator, GroupByResult};
use crate::schema::{infer_schema, ColumnSchema};
use crate::stats::{ColumnAccumulator, ColumnStats};
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// Configuration for streaming chunked CSV execution.
#[derive(Debug, Clone)]
pub struct PipelineConfig {
    pub delimiter: u8,
    pub chunk_size: usize,
}

impl Default for PipelineConfig {
    fn default() -> Self {
        Self {
            delimiter: b',',
            chunk_size: 16_384,
        }
    }
}

type CsvReader = csv::Reader<Box<dyn Read>>;

fn open_reader(path: &Path, delimiter: u8) -> Result<CsvReader> {
    let input: Box<dyn Read> = if path.as_os_str() == "-" {
        Box::new(io::stdin())
    } else {
        Box::new(File::open(path).map_err(csv::Error::from)?)
    };
    let reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .from_reader(input);
    Ok(reader)
}

fn read_headers(reader: &mut CsvReader) -> Result<Vec<String>> {
    Ok(reader.headers()?.iter().map(|s| s.to_string()).collect())
}

fn read_next_chunk(reader: &mut CsvReader, chunk_size: usize) -> Result<Vec<Vec<String>>> {
    let mut chunk = Vec::with_capacity(chunk_size);
    let mut record = csv::StringRecord::new();
    while chunk.len() < chunk_size && reader.read_record(&mut record)? {
        chunk.push(record.iter().map(|s| s.to_string()).collect());
    }
    Ok(chunk)
}

/// Inspect headers, inferred column types, and first N preview rows.
pub fn inspect_csv(
    path: &Path,
    cfg: &PipelineConfig,
    sample_rows: usize,
) -> Result<(Vec<ColumnSchema>, Vec<Vec<String>>)> {
    let mut reader = open_reader(path, cfg.delimiter)?;
    let headers = read_headers(&mut reader)?;
    let sample = read_next_chunk(&mut reader, sample_rows.max(1))?;
    let schema = infer_schema(&headers, &sample);
    Ok((schema, sample))
}

/// Compute streaming parallel descriptive statistics across all (or selected) columns.
pub fn compute_stats(
    path: &Path,
    cfg: &PipelineConfig,
    filter_str: Option<&str>,
) -> Result<Vec<ColumnStats>> {
    let mut reader = open_reader(path, cfg.delimiter)?;
    let headers = read_headers(&mut reader)?;
    let filter = match filter_str {
        Some(expr) => Some(FilterExpr::parse(expr, &headers)?),
        None => None,
    };

    let num_cols = headers.len();
    let mut global_accs: Vec<ColumnAccumulator> = vec![ColumnAccumulator::default(); num_cols];

    loop {
        let chunk = read_next_chunk(&mut reader, cfg.chunk_size)?;
        if chunk.is_empty() {
            break;
        }

        let partial = chunk
            .par_chunks(1024)
            .map(|sub| {
                let mut local = vec![ColumnAccumulator::default(); num_cols];
                for row in sub {
                    if let Some(ref f) = filter {
                        if !f.matches(row) {
                            continue;
                        }
                    }
                    for (i, acc) in local.iter_mut().enumerate() {
                        let cell = row.get(i).map(String::as_str).unwrap_or("");
                        acc.push(cell);
                    }
                }
                local
            })
            .reduce(
                || vec![ColumnAccumulator::default(); num_cols],
                |mut a, b| {
                    for (x, y) in a.iter_mut().zip(b) {
                        x.merge(y);
                    }
                    a
                },
            );

        for (g, p) in global_accs.iter_mut().zip(partial) {
            g.merge(p);
        }
    }

    Ok(headers
        .into_iter()
        .zip(global_accs)
        .map(|(name, acc)| ColumnStats::from_accumulator(name, acc))
        .collect())
}

/// Filter rows in parallel using Rayon and return matching headers + rows (with optional limit).
pub fn filter_csv(
    path: &Path,
    cfg: &PipelineConfig,
    filter_str: &str,
    limit: Option<usize>,
) -> Result<(Vec<String>, Vec<Vec<String>>)> {
    let mut reader = open_reader(path, cfg.delimiter)?;
    let headers = read_headers(&mut reader)?;
    let filter = FilterExpr::parse(filter_str, &headers)?;
    let mut matched = Vec::new();

    loop {
        let chunk = read_next_chunk(&mut reader, cfg.chunk_size)?;
        if chunk.is_empty() {
            break;
        }
        let mut batch: Vec<Vec<String>> = chunk
            .into_par_iter()
            .filter(|row| filter.matches(row))
            .collect();
        matched.append(&mut batch);
        if let Some(max_rows) = limit {
            if matched.len() >= max_rows {
                matched.truncate(max_rows);
                break;
            }
        }
    }

    Ok((headers, matched))
}

/// Streaming parallel Group-By aggregation with optional pre-filter, sorting, and top-N limit.
#[allow(clippy::too_many_arguments)]
pub fn groupby_csv(
    path: &Path,
    cfg: &PipelineConfig,
    group_cols: &[String],
    agg_specs_raw: &[String],
    filter_str: Option<&str>,
    sort_by: Option<&str>,
    desc: bool,
    limit: Option<usize>,
) -> Result<GroupByResult> {
    let mut reader = open_reader(path, cfg.delimiter)?;
    let headers = read_headers(&mut reader)?;

    let mut group_indices = Vec::with_capacity(group_cols.len());
    for col in group_cols {
        let idx = headers
            .iter()
            .position(|h| h == col)
            .ok_or_else(|| AnalyticsError::UnknownColumn(col.clone()))?;
        group_indices.push(idx);
    }

    let specs: Vec<AggSpec> = if agg_specs_raw.is_empty() {
        vec![AggSpec::parse("count", &headers)?]
    } else {
        agg_specs_raw
            .iter()
            .map(|s| AggSpec::parse(s, &headers))
            .collect::<Result<Vec<_>>>()?
    };

    let filter = match filter_str {
        Some(expr) => Some(FilterExpr::parse(expr, &headers)?),
        None => None,
    };

    let mut global_map: HashMap<Vec<String>, GroupAccumulator> = HashMap::new();

    loop {
        let chunk = read_next_chunk(&mut reader, cfg.chunk_size)?;
        if chunk.is_empty() {
            break;
        }

        let partial = chunk
            .par_chunks(1024)
            .map(|sub| {
                let mut local: HashMap<Vec<String>, GroupAccumulator> = HashMap::new();
                for row in sub {
                    if let Some(ref f) = filter {
                        if !f.matches(row) {
                            continue;
                        }
                    }
                    let key: Vec<String> = group_indices
                        .iter()
                        .map(|&idx| row.get(idx).cloned().unwrap_or_default())
                        .collect();
                    let entry = local
                        .entry(key)
                        .or_insert_with(|| GroupAccumulator::new(specs.len()));
                    entry.update(row, &specs);
                }
                local
            })
            .reduce(HashMap::new, |mut a, b| {
                for (k, v) in b {
                    a.entry(k)
                        .and_modify(|existing| existing.merge(v.clone()))
                        .or_insert(v);
                }
                a
            });

        for (k, v) in partial {
            global_map
                .entry(k)
                .and_modify(|existing| existing.merge(v.clone()))
                .or_insert(v);
        }
    }

    finalize_groups(global_map, group_cols, &specs, sort_by, desc, limit)
}
