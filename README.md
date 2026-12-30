# rust-csv-analytics-cli

[![CI](https://github.com/getSafiq/rust-csv-analytics-cli/actions/workflows/ci.yml/badge.svg)](https://github.com/getSafiq/rust-csv-analytics-cli/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2021-orange.svg)](https://www.rust-lang.org/)

A blazing-fast, memory-bounded CSV analytics CLI (`csvx`) written in Rust. Stream multi-gigabyte CSV files in parallel chunks using **Rayon** to infer schemas, run SQL-like boolean filters, compute numerically stable descriptive statistics (Chan's parallel Welford algorithm), and execute multi-column `GROUP BY` aggregations with Table, Markdown, CSV, and JSON output.

## Why / Benefits

- **Parallel & Memory-Bounded:** Reads CSV files in configurable row chunks (`--chunk-size`) and fans each batch out across CPU cores via **Rayon**, merging partial accumulators without loading the entire file into RAM.
- **Numerically Stable Streaming Stats:** Uses **Chan's parallel Welford algorithm** so mean, variance, and standard deviation remain accurate across millions of rows and parallel worker merges.
- **Expressive Filter Engine:** Built-in recursive-descent parser supporting `==`, `!=`, `>`, `>=`, `<`, `<=`, `contains`, `startswith`, `endswith`, `AND`, `OR`, `NOT`, and parentheses.
- **Zero-Runtime Single Binary:** Drop onto any Linux/macOS/Windows server or CI runner without Python, Pandas, or JVM overhead.

## Use Cases

- **Data engineering & ETL inspection:** Quickly profile raw exports, detect nulls and mixed types, and validate column distributions before ingestion.
- **Log & transaction aggregation:** Run fast `GROUP BY` sums, averages, and standard deviations over millions of billing or telemetry rows from the terminal.
- **CI/CD data-quality checks:** Filter and summarize CSV artifacts into JSON or Markdown reports inside automated pipelines.

## Who It's For

- Data engineers and backend developers working with large CSV/TSV datasets
- DevOps and SRE engineers analyzing tabular exports on remote hosts
- Rust engineers looking for a clean example of Rayon chunked map-reduce and expression parsing

## Features

- `inspect`: automatic type inference (`int`, `float`, `bool`, `string`, `null`) and null sampling
- `stats`: parallel streaming `count`, `nulls`, `distinct`, `mean`, `stddev`, `min`, `max` with optional `--where` filter
- `filter`: parallel row filtering with SQL-like boolean expressions and `--limit`
- `groupby`: multi-column grouping with `count`, `sum:col`, `avg:col`, `min:col`, `max:col`, `stddev:col`, `--where`, `--sort-by`, `--desc`, and `--limit`
- `bench`: synthetic dataset generator and throughput benchmark
- Multiple output formats: ASCII `table`, `markdown`, `csv`, and `json`

## Architecture

```mermaid
flowchart LR
    CSV[CSV / TSV File] --> Chunker[Streaming Chunk Reader]
    Chunker -->|Row Batches| Rayon[Rayon Parallel Pool]
    Rayon --> Filter[Compiled Filter AST]
    Filter --> Stats[Chan's Parallel Welford Accumulators]
    Filter --> Group[Partial HashMap Group Accumulators]
    Stats --> Merge[Associative Reduce / Merge]
    Group --> Merge
    Merge --> Out[ASCII Table / JSON / CSV / Markdown]
```

## Tech Stack

- **Language:** Rust (Edition 2021)
- **Parallelism:** `rayon`
- **CSV Parsing:** `csv`
- **CLI & Env Config:** `clap` (derive + env)
- **Serialization & Logging:** `serde`, `serde_json`, `thiserror`, `tracing`

## Quick Start

### Local (Cargo)

```bash
git clone https://github.com/getSafiq/rust-csv-analytics-cli.git
cd rust-csv-analytics-cli
cargo build --release

# Built-in 250k-row parallel benchmark
./target/release/csvx bench -n 250000
```

### Docker

```bash
docker build -t rust-csv-analytics-cli .
docker run --rm -v "$(pwd):/work" rust-csv-analytics-cli stats /work/sales.csv
```

## Usage Examples

Pass `-` instead of a file name to read from standard input with `inspect`, `stats`, `filter` or `groupby`. Use `./-` for a file literally named `-`.

```bash
cat sales.csv | csvx stats -
csvx filter - --where 'amount > 10' < sales.csv
```

```bash
# Infer schema from first 500 rows
csvx inspect sales.csv -n 500

# Compute descriptive stats for paid orders only, output as JSON
csvx stats sales.csv --where 'status == "paid"' --format json

# Multi-column group-by with pre-filter, sorting, and top-10 limit
csvx groupby sales.csv \
  --by region,category \
  -a count -a sum:amount -a avg:amount -a stddev:amount \
  --where 'amount >= 50 AND NOT status == "cancelled"' \
  --sort-by sum_amount --desc --limit 10 \
  --format markdown

# Filter TSV file with custom delimiter and write CSV
csvx -d $'\t' filter events.tsv --where 'service contains "auth" AND latency_ms > 250' -f csv > slow.csv
```

## Configuration

| Environment Variable | CLI Flag | Default | Description |
| --- | --- | --- | --- |
| `CSVX_DELIMITER` | `-d, --delimiter` | `,` | Field delimiter character |
| `CSVX_CHUNK_SIZE` | `--chunk-size` | `16384` | Rows read per streaming batch |
| `CSVX_THREADS` | `-j, --threads` | *(CPU cores)* | Rayon worker thread count |
| `CSVX_FORMAT` | `-f, --format` | `table` | Output format (`table`, `json`, `csv`, `markdown`) |
| `RUST_LOG` | *(env only)* | `warn` | Tracing log filter |

## Testing

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

## Project Structure

```text
rust-csv-analytics-cli/
├── src/
│   ├── error.rs       # Typed AnalyticsError definitions
│   ├── filter.rs      # Tokenizer, recursive-descent AST parser, evaluator
│   ├── groupby.rs     # Aggregation specs & parallel GroupAccumulator
│   ├── lib.rs         # Public library exports
│   ├── main.rs        # csvx CLI entrypoint
│   ├── output.rs      # Table, Markdown, CSV, JSON renderers
│   ├── pipeline.rs    # Streaming chunk reader & Rayon map-reduce pipelines
│   ├── schema.rs      # Automatic column type inference
│   └── stats.rs       # Chan's parallel Welford streaming statistics
├── tests/
│   └── integration_tests.rs
├── Cargo.toml
├── Dockerfile
└── README.md
```

## Roadmap

- [ ] Streaming quantile estimation (t-digest / P² algorithm for p50/p95/p99)
- [ ] Reading compressed `.csv.gz` and `stdin` streams directly
- [ ] Column projection (`--select col1,col2`) for `filter`
- [ ] Join command for merging two CSV files on key columns

## Contributing

Contributions are warmly welcome! Whether you want to add gzip streaming, quantile estimation, new filter operators, or benchmarks, we'd love to see your PR.

- Read our [Contributing Guide](CONTRIBUTING.md) to set up locally.
- Browse open [`good first issue`](https://github.com/getSafiq/rust-csv-analytics-cli/labels/good%20first%20issue) tickets for beginner-friendly improvements.
- Participation follows our [Code of Conduct](CODE_OF_CONDUCT.md).

## License

Licensed under the [MIT License](LICENSE).

## Author

**MD. Safiqul Islam Sumon**
- GitHub: [https://github.com/getSafiq](https://github.com/getSafiq)
- LinkedIn: [https://www.linkedin.com/in/safiqul-islam-sumon/](https://www.linkedin.com/in/safiqul-islam-sumon/)
