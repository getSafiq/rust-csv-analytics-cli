use crate::error::Result;
use clap::ValueEnum;
use serde::Serialize;
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    Table,
    Json,
    Csv,
    Markdown,
}

/// Render tabular headers + rows in the requested output format.
pub fn render_table(
    headers: &[String],
    rows: &[Vec<String>],
    format: OutputFormat,
) -> Result<String> {
    match format {
        OutputFormat::Table => Ok(format_ascii_table(headers, rows)),
        OutputFormat::Markdown => Ok(format_markdown_table(headers, rows)),
        OutputFormat::Csv => format_csv(headers, rows),
        OutputFormat::Json => {
            let objects: Vec<serde_json::Map<String, serde_json::Value>> = rows
                .iter()
                .map(|r| {
                    headers
                        .iter()
                        .enumerate()
                        .map(|(i, h)| {
                            (
                                h.clone(),
                                serde_json::Value::String(r.get(i).cloned().unwrap_or_default()),
                            )
                        })
                        .collect()
                })
                .collect();
            Ok(serde_json::to_string_pretty(&objects)?)
        }
    }
}

pub fn render_json_value<T: Serialize>(value: &T) -> Result<String> {
    Ok(serde_json::to_string_pretty(value)?)
}

fn format_ascii_table(headers: &[String], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = headers.iter().map(|h| h.len()).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if i < widths.len() {
                widths[i] = widths[i].max(cell.len());
            }
        }
    }

    let sep: String = widths
        .iter()
        .map(|w| "-".repeat(*w + 2))
        .collect::<Vec<_>>()
        .join("+");
    let border = format!("+{sep}+");

    let mut out = String::new();
    let _ = writeln!(out, "{border}");
    write_row(&mut out, headers, &widths);
    let _ = writeln!(out, "{border}");
    for row in rows {
        write_row(&mut out, row, &widths);
    }
    let _ = writeln!(out, "{border}");
    out
}

fn write_row(out: &mut String, row: &[String], widths: &[usize]) {
    out.push('|');
    for (i, w) in widths.iter().enumerate() {
        let cell = row.get(i).map(String::as_str).unwrap_or("");
        let _ = write!(out, " {cell:<w$} |");
    }
    out.push('\n');
}

fn format_markdown_table(headers: &[String], rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "| {} |", headers.join(" | "));
    let dividers: Vec<&str> = headers.iter().map(|_| "---").collect();
    let _ = writeln!(out, "| {} |", dividers.join(" | "));
    for row in rows {
        let _ = writeln!(out, "| {} |", row.join(" | "));
    }
    out
}

fn format_csv(headers: &[String], rows: &[Vec<String>]) -> Result<String> {
    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record(headers)?;
    for row in rows {
        wtr.write_record(row)?;
    }
    let bytes = wtr
        .into_inner()
        .map_err(|e| crate::error::AnalyticsError::Io(e.into_error()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
