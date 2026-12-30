use rust_csv_analytics_cli::output::{render_table, OutputFormat};
use rust_csv_analytics_cli::pipeline::{
    compute_stats, filter_csv, groupby_csv, inspect_csv, PipelineConfig,
};
use std::io::Write;
use std::process::{Command, Stdio};
use tempfile::NamedTempFile;

fn create_sample_csv() -> NamedTempFile {
    let mut f = NamedTempFile::new().unwrap();
    writeln!(f, "order_id,region,status,amount").unwrap();
    writeln!(f, "1,APAC,paid,100.0").unwrap();
    writeln!(f, "2,APAC,paid,200.0").unwrap();
    writeln!(f, "3,APAC,cancelled,999.0").unwrap();
    writeln!(f, "4,EU,paid,300.0").unwrap();
    writeln!(f, "5,EU,paid,500.0").unwrap();
    writeln!(f, "6,US,paid,50.0").unwrap();
    writeln!(f, "7,US,paid,").unwrap();
    f.flush().unwrap();
    f
}

#[test]
fn inspect_and_stats_pipeline() {
    let f = create_sample_csv();
    let cfg = PipelineConfig {
        delimiter: b',',
        chunk_size: 2,
    };

    let (schema, preview) = inspect_csv(f.path(), &cfg, 10).unwrap();
    assert_eq!(schema.len(), 4);
    assert_eq!(preview.len(), 7);

    let stats = compute_stats(f.path(), &cfg, Some(r#"status == "paid""#)).unwrap();
    let amount = stats.iter().find(|s| s.column == "amount").unwrap();
    assert_eq!(amount.count, 6);
    assert_eq!(amount.nulls, 1);
    assert_eq!(amount.numeric_count, 5);
    assert!((amount.sum.unwrap() - 1150.0).abs() < 1e-6);
    assert!((amount.mean.unwrap() - 230.0).abs() < 1e-6);
}

#[test]
fn filter_and_parallel_groupby_pipeline() {
    let f = create_sample_csv();
    let cfg = PipelineConfig {
        delimiter: b',',
        chunk_size: 2,
    };

    let (headers, matched) = filter_csv(
        f.path(),
        &cfg,
        r#"status == "paid" AND amount >= 200"#,
        None,
    )
    .unwrap();
    assert_eq!(headers.len(), 4);
    assert_eq!(matched.len(), 3);

    let res = groupby_csv(
        f.path(),
        &cfg,
        &["region".into()],
        &["count".into(), "sum:amount".into(), "avg:amount".into()],
        Some(r#"status == "paid""#),
        Some("sum_amount"),
        true,
        Some(2),
    )
    .unwrap();

    assert_eq!(res.rows.len(), 2);
    assert_eq!(res.rows[0][0], "EU");
    assert_eq!(res.rows[0][1], "2");
    assert_eq!(res.rows[0][2], "800.0000");
    assert_eq!(res.rows[1][0], "APAC");
    assert_eq!(res.rows[1][2], "300.0000");

    let md = render_table(&res.headers, &res.rows, OutputFormat::Markdown).unwrap();
    assert!(md.contains("| region | count | sum_amount | avg_amount |"));
    let json = render_table(&res.headers, &res.rows, OutputFormat::Json).unwrap();
    assert!(json.contains(r#""EU""#));
    let csv_out = render_table(&res.headers, &res.rows, OutputFormat::Csv).unwrap();
    assert!(csv_out.contains("EU,2,800.0000"));
}

#[test]
fn filter_reads_piped_csv_with_custom_delimiter() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_csvx"))
        .args(["-d", ";", "-f", "csv", "--chunk-size", "1"])
        .args(["filter", "-", "--where", "amount > 10"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"region;amount\nAPAC;5\nEU;20\n")
        .unwrap();

    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows = String::from_utf8(output.stdout).unwrap();
    assert_eq!(rows.trim(), "region,amount\nEU,20");
}
