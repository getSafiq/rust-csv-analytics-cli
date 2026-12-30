use clap::{Parser, Subcommand};
use rust_csv_analytics_cli::output::{render_json_value, render_table, OutputFormat};
use rust_csv_analytics_cli::pipeline::{
    compute_stats, filter_csv, groupby_csv, inspect_csv, PipelineConfig,
};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;
use tracing::error;
use tracing_subscriber::EnvFilter;

/// Blazing-fast parallel CSV analytics CLI powered by Rayon.
#[derive(Debug, Parser)]
#[command(name = "csvx", version, about)]
struct Cli {
    /// Field delimiter character
    #[arg(short = 'd', long, default_value_t = ',', env = "CSVX_DELIMITER")]
    delimiter: char,

    /// Streaming batch size (rows per chunk)
    #[arg(long, default_value_t = 16_384, env = "CSVX_CHUNK_SIZE")]
    chunk_size: usize,

    /// Number of Rayon worker threads (defaults to CPU count)
    #[arg(short = 'j', long, env = "CSVX_THREADS")]
    threads: Option<usize>,

    /// Output format
    #[arg(
        short = 'f',
        long,
        value_enum,
        default_value = "table",
        env = "CSVX_FORMAT"
    )]
    format: OutputFormat,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Infer column types and preview the first N rows
    Inspect {
        /// Input CSV file, or - to read from standard input
        file: PathBuf,
        #[arg(short = 'n', long, default_value_t = 100)]
        sample: usize,
    },
    /// Compute streaming descriptive statistics (count, nulls, distinct, mean, stddev, min, max)
    Stats {
        /// Input CSV file, or - to read from standard input
        file: PathBuf,
        #[arg(long = "where")]
        filter: Option<String>,
    },
    /// Filter rows with a SQL-like boolean expression
    Filter {
        /// Input CSV file, or - to read from standard input
        file: PathBuf,
        #[arg(long = "where")]
        expr: String,
        #[arg(short = 'n', long)]
        limit: Option<usize>,
    },
    /// Parallel group-by aggregation (count, sum:col, avg:col, min:col, max:col, stddev:col)
    Groupby {
        /// Input CSV file, or - to read from standard input
        file: PathBuf,
        /// Comma-separated group-by column names
        #[arg(short = 'g', long, value_delimiter = ',')]
        by: Vec<String>,
        /// Aggregation expressions (repeatable), e.g. -a count -a sum:revenue -a avg:revenue
        #[arg(short = 'a', long = "agg")]
        aggs: Vec<String>,
        /// Optional pre-filter expression
        #[arg(long = "where")]
        filter: Option<String>,
        /// Sort output by column name
        #[arg(long)]
        sort_by: Option<String>,
        /// Sort descending
        #[arg(long, default_value_t = false)]
        desc: bool,
        /// Limit output rows
        #[arg(short = 'n', long)]
        limit: Option<usize>,
    },
    /// Generate a synthetic CSV in temp storage and benchmark parallel groupby throughput
    Bench {
        #[arg(short = 'n', long, default_value_t = 250_000)]
        rows: usize,
    },
}

fn main() -> ExitCode {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    if let Some(threads) = cli.threads {
        let _ = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build_global();
    }

    let cfg = PipelineConfig {
        delimiter: cli.delimiter as u8,
        chunk_size: cli.chunk_size.max(64),
    };

    match run(cli, cfg) {
        Ok(out) => {
            print!("{out}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            error!(error = %e, "command failed");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli, cfg: PipelineConfig) -> rust_csv_analytics_cli::error::Result<String> {
    match cli.command {
        Commands::Inspect { file, sample } => {
            let (schema, _preview) = inspect_csv(&file, &cfg, sample)?;
            if cli.format == OutputFormat::Json {
                return render_json_value(&schema);
            }
            let headers = vec![
                "column".into(),
                "type".into(),
                "non_null_sampled".into(),
                "null_sampled".into(),
            ];
            let rows: Vec<Vec<String>> = schema
                .into_iter()
                .map(|c| {
                    vec![
                        c.name,
                        c.inferred_type.to_string(),
                        c.non_null_sampled.to_string(),
                        c.null_sampled.to_string(),
                    ]
                })
                .collect();
            render_table(&headers, &rows, cli.format)
        }
        Commands::Stats { file, filter } => {
            let stats = compute_stats(&file, &cfg, filter.as_deref())?;
            if cli.format == OutputFormat::Json {
                return render_json_value(&stats);
            }
            let headers = vec![
                "column".into(),
                "count".into(),
                "nulls".into(),
                "distinct".into(),
                "mean".into(),
                "stddev".into(),
                "min".into(),
                "max".into(),
            ];
            let fmt_opt =
                |v: Option<f64>| v.map(|x| format!("{x:.3}")).unwrap_or_else(|| "-".into());
            let rows: Vec<Vec<String>> = stats
                .into_iter()
                .map(|s| {
                    vec![
                        s.column,
                        s.count.to_string(),
                        s.nulls.to_string(),
                        if s.distinct_capped {
                            format!("{}+", s.distinct)
                        } else {
                            s.distinct.to_string()
                        },
                        fmt_opt(s.mean),
                        fmt_opt(s.stddev),
                        fmt_opt(s.min),
                        fmt_opt(s.max),
                    ]
                })
                .collect();
            render_table(&headers, &rows, cli.format)
        }
        Commands::Filter { file, expr, limit } => {
            let (headers, rows) = filter_csv(&file, &cfg, &expr, limit)?;
            render_table(&headers, &rows, cli.format)
        }
        Commands::Groupby {
            file,
            by,
            aggs,
            filter,
            sort_by,
            desc,
            limit,
        } => {
            let res = groupby_csv(
                &file,
                &cfg,
                &by,
                &aggs,
                filter.as_deref(),
                sort_by.as_deref(),
                desc,
                limit,
            )?;
            render_table(&res.headers, &res.rows, cli.format)
        }
        Commands::Bench { rows } => {
            let path = std::env::temp_dir().join("csvx_bench.csv");
            {
                let f = std::fs::File::create(&path)?;
                let mut w = BufWriter::new(f);
                writeln!(w, "id,region,category,amount")?;
                let regions = ["APAC", "EU", "NA", "LATAM"];
                let cats = ["cloud", "saas", "support", "hardware"];
                for i in 0..rows {
                    writeln!(
                        w,
                        "{},{},{},{:.2}",
                        i,
                        regions[i % 4],
                        cats[(i / 4) % 4],
                        (i % 500) as f64 + 12.5
                    )?;
                }
            }
            let t0 = Instant::now();
            let res = groupby_csv(
                &path,
                &cfg,
                &["region".into(), "category".into()],
                &["count".into(), "sum:amount".into(), "avg:amount".into()],
                Some("amount >= 50"),
                Some("sum_amount"),
                true,
                Some(10),
            )?;
            let elapsed = t0.elapsed().as_secs_f64();
            let _ = std::fs::remove_file(&path);
            let table = render_table(&res.headers, &res.rows, cli.format)?;
            Ok(format!(
                "Processed {rows} rows in {elapsed:.3}s ({:.0} rows/s)\n{table}",
                rows as f64 / elapsed.max(1e-6)
            ))
        }
    }
}
