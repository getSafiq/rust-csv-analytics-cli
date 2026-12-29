use serde::Serialize;

/// Inferred logical column type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnType {
    Null,
    Boolean,
    Integer,
    Float,
    String,
}

impl ColumnType {
    pub fn widen(self, next: ColumnType) -> ColumnType {
        use ColumnType::*;
        match (self, next) {
            (Null, x) | (x, Null) => x,
            (a, b) if a == b => a,
            (Integer, Float) | (Float, Integer) => Float,
            _ => String,
        }
    }
}

impl std::fmt::Display for ColumnType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            ColumnType::Null => "null",
            ColumnType::Boolean => "bool",
            ColumnType::Integer => "int",
            ColumnType::Float => "float",
            ColumnType::String => "string",
        };
        write!(f, "{s}")
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ColumnSchema {
    pub name: String,
    pub inferred_type: ColumnType,
    pub non_null_sampled: usize,
    pub null_sampled: usize,
}

pub fn classify_cell(raw: &str) -> ColumnType {
    let s = raw.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("null") || s.eq_ignore_ascii_case("na") {
        return ColumnType::Null;
    }
    if s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("false") {
        return ColumnType::Boolean;
    }
    if s.parse::<i64>().is_ok() {
        return ColumnType::Integer;
    }
    if s.parse::<f64>().is_ok() {
        return ColumnType::Float;
    }
    ColumnType::String
}

pub fn infer_schema(headers: &[String], sample_rows: &[Vec<String>]) -> Vec<ColumnSchema> {
    headers
        .iter()
        .enumerate()
        .map(|(col_idx, name)| {
            let mut ty = ColumnType::Null;
            let mut non_null = 0usize;
            let mut nulls = 0usize;
            for row in sample_rows {
                let cell = row.get(col_idx).map(String::as_str).unwrap_or("");
                let ctype = classify_cell(cell);
                if ctype == ColumnType::Null {
                    nulls += 1;
                } else {
                    non_null += 1;
                    ty = ty.widen(ctype);
                }
            }
            ColumnSchema {
                name: name.clone(),
                inferred_type: ty,
                non_null_sampled: non_null,
                null_sampled: nulls,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_mixed_column_types() {
        let headers = vec!["id".into(), "price".into(), "active".into(), "name".into()];
        let rows = vec![
            vec!["1".into(), "10".into(), "true".into(), "Widget".into()],
            vec!["2".into(), "12.5".into(), "false".into(), "".into()],
        ];
        let schema = infer_schema(&headers, &rows);
        assert_eq!(schema[0].inferred_type, ColumnType::Integer);
        assert_eq!(schema[1].inferred_type, ColumnType::Float);
        assert_eq!(schema[2].inferred_type, ColumnType::Boolean);
        assert_eq!(schema[3].inferred_type, ColumnType::String);
        assert_eq!(schema[3].null_sampled, 1);
    }
}
