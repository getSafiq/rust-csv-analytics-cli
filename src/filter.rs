use crate::error::{AnalyticsError, Result};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Ident(String),
    Str(String),
    Num(f64),
    Op(CompOp),
    And,
    Or,
    Not,
    LParen,
    RParen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompOp {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
    Contains,
    StartsWith,
    EndsWith,
}

#[derive(Debug, Clone)]
pub enum Literal {
    Num(f64),
    Str(String),
}

/// Compiled filter AST bound to column indices for fast row evaluation.
#[derive(Debug, Clone)]
pub enum FilterExpr {
    Compare {
        col_idx: usize,
        op: CompOp,
        rhs: Literal,
    },
    And(Box<FilterExpr>, Box<FilterExpr>),
    Or(Box<FilterExpr>, Box<FilterExpr>),
    Not(Box<FilterExpr>),
}

impl FilterExpr {
    /// Parse a filter expression string against the CSV header list.
    pub fn parse(input: &str, headers: &[String]) -> Result<Self> {
        let tokens = tokenize(input)?;
        if tokens.is_empty() {
            return Err(AnalyticsError::InvalidFilter(
                "empty expression".to_string(),
            ));
        }
        let col_map: HashMap<&str, usize> = headers
            .iter()
            .enumerate()
            .map(|(i, h)| (h.as_str(), i))
            .collect();
        let mut parser = Parser {
            tokens: &tokens,
            pos: 0,
            col_map: &col_map,
        };
        let expr = parser.parse_or()?;
        if parser.pos < parser.tokens.len() {
            return Err(AnalyticsError::InvalidFilter(format!(
                "unexpected trailing token at position {}",
                parser.pos
            )));
        }
        Ok(expr)
    }

    /// Evaluate the compiled expression against a single CSV row.
    pub fn matches(&self, row: &[String]) -> bool {
        match self {
            FilterExpr::Compare { col_idx, op, rhs } => {
                let cell = row.get(*col_idx).map(String::as_str).unwrap_or("").trim();
                eval_compare(cell, *op, rhs)
            }
            FilterExpr::And(a, b) => a.matches(row) && b.matches(row),
            FilterExpr::Or(a, b) => a.matches(row) || b.matches(row),
            FilterExpr::Not(inner) => !inner.matches(row),
        }
    }
}

fn eval_compare(cell: &str, op: CompOp, rhs: &Literal) -> bool {
    match rhs {
        Literal::Num(r) => {
            let Ok(l) = cell.parse::<f64>() else {
                return false;
            };
            match op {
                CompOp::Eq => (l - r).abs() < 1e-12,
                CompOp::Ne => (l - r).abs() >= 1e-12,
                CompOp::Gt => l > *r,
                CompOp::Ge => l >= *r,
                CompOp::Lt => l < *r,
                CompOp::Le => l <= *r,
                CompOp::Contains | CompOp::StartsWith | CompOp::EndsWith => false,
            }
        }
        Literal::Str(r) => match op {
            CompOp::Eq => cell == r,
            CompOp::Ne => cell != r,
            CompOp::Gt => cell > r.as_str(),
            CompOp::Ge => cell >= r.as_str(),
            CompOp::Lt => cell < r.as_str(),
            CompOp::Le => cell <= r.as_str(),
            CompOp::Contains => cell.contains(r.as_str()),
            CompOp::StartsWith => cell.starts_with(r.as_str()),
            CompOp::EndsWith => cell.ends_with(r.as_str()),
        },
    }
}

fn tokenize(input: &str) -> Result<Vec<Token>> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            '=' if i + 1 < chars.len() && chars[i + 1] == '=' => {
                tokens.push(Token::Op(CompOp::Eq));
                i += 2;
            }
            '!' if i + 1 < chars.len() && chars[i + 1] == '=' => {
                tokens.push(Token::Op(CompOp::Ne));
                i += 2;
            }
            '>' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Op(CompOp::Ge));
                    i += 2;
                } else {
                    tokens.push(Token::Op(CompOp::Gt));
                    i += 1;
                }
            }
            '<' => {
                if i + 1 < chars.len() && chars[i + 1] == '=' {
                    tokens.push(Token::Op(CompOp::Le));
                    i += 2;
                } else {
                    tokens.push(Token::Op(CompOp::Lt));
                    i += 1;
                }
            }
            '"' | '\'' => {
                let quote = c;
                i += 1;
                let mut s = String::new();
                while i < chars.len() && chars[i] != quote {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    s.push(chars[i]);
                    i += 1;
                }
                if i >= chars.len() {
                    return Err(AnalyticsError::InvalidFilter(
                        "unterminated string literal".to_string(),
                    ));
                }
                i += 1;
                tokens.push(Token::Str(s));
            }
            '-' if i + 1 < chars.len() && chars[i + 1].is_ascii_digit() => {
                let start = i;
                i += 1;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let raw: String = chars[start..i].iter().collect();
                let num = raw.parse::<f64>().map_err(|_| {
                    AnalyticsError::InvalidFilter(format!("invalid number '{raw}'"))
                })?;
                tokens.push(Token::Num(num));
            }
            c if c.is_ascii_digit() => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let raw: String = chars[start..i].iter().collect();
                let num = raw.parse::<f64>().map_err(|_| {
                    AnalyticsError::InvalidFilter(format!("invalid number '{raw}'"))
                })?;
                tokens.push(Token::Num(num));
            }
            c if c.is_alphanumeric() || c == '_' || c == '-' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '-')
                {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                match word.to_ascii_uppercase().as_str() {
                    "AND" => tokens.push(Token::And),
                    "OR" => tokens.push(Token::Or),
                    "NOT" => tokens.push(Token::Not),
                    "CONTAINS" => tokens.push(Token::Op(CompOp::Contains)),
                    "STARTSWITH" => tokens.push(Token::Op(CompOp::StartsWith)),
                    "ENDSWITH" => tokens.push(Token::Op(CompOp::EndsWith)),
                    _ => tokens.push(Token::Ident(word)),
                }
            }
            other => {
                return Err(AnalyticsError::InvalidFilter(format!(
                    "unexpected character '{other}'"
                )));
            }
        }
    }
    Ok(tokens)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    col_map: &'a HashMap<&'a str, usize>,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<&Token> {
        let tok = self.tokens.get(self.pos);
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn parse_or(&mut self) -> Result<FilterExpr> {
        let mut left = self.parse_and()?;
        while matches!(self.peek(), Some(Token::Or)) {
            self.next();
            let right = self.parse_and()?;
            left = FilterExpr::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self) -> Result<FilterExpr> {
        let mut left = self.parse_unary()?;
        while matches!(self.peek(), Some(Token::And)) {
            self.next();
            let right = self.parse_unary()?;
            left = FilterExpr::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<FilterExpr> {
        if matches!(self.peek(), Some(Token::Not)) {
            self.next();
            return Ok(FilterExpr::Not(Box::new(self.parse_unary()?)));
        }
        if matches!(self.peek(), Some(Token::LParen)) {
            self.next();
            let inner = self.parse_or()?;
            if !matches!(self.next(), Some(Token::RParen)) {
                return Err(AnalyticsError::InvalidFilter(
                    "missing closing ')'".to_string(),
                ));
            }
            return Ok(inner);
        }
        self.parse_comparison()
    }

    fn parse_comparison(&mut self) -> Result<FilterExpr> {
        let col_name = match self.next() {
            Some(Token::Ident(name)) => name.clone(),
            _ => {
                return Err(AnalyticsError::InvalidFilter(
                    "expected column name".to_string(),
                ));
            }
        };
        let col_idx = *self
            .col_map
            .get(col_name.as_str())
            .ok_or_else(|| AnalyticsError::UnknownColumn(col_name.clone()))?;

        let op = match self.next() {
            Some(Token::Op(op)) => *op,
            _ => {
                return Err(AnalyticsError::InvalidFilter(
                    "expected comparison operator (==, !=, >, >=, <, <=, contains)".to_string(),
                ));
            }
        };

        let rhs = match self.next() {
            Some(Token::Num(n)) => Literal::Num(*n),
            Some(Token::Str(s)) => Literal::Str(s.clone()),
            Some(Token::Ident(s)) => Literal::Str(s.clone()),
            _ => {
                return Err(AnalyticsError::InvalidFilter(
                    "expected literal value after operator".to_string(),
                ));
            }
        };

        Ok(FilterExpr::Compare { col_idx, op, rhs })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_evaluates_compound_filters() {
        let headers = vec!["region".into(), "revenue".into(), "status".into()];
        let expr = FilterExpr::parse(
            r#"revenue >= 100 AND (region == "APAC" OR region == "EU") AND NOT status == "cancelled""#,
            &headers,
        )
        .unwrap();

        assert!(expr.matches(&["APAC".into(), "250.5".into(), "paid".into()]));
        assert!(!expr.matches(&["US".into(), "250.5".into(), "paid".into()]));
        assert!(!expr.matches(&["EU".into(), "250.5".into(), "cancelled".into()]));
        assert!(!expr.matches(&["EU".into(), "50".into(), "paid".into()]));
    }
}
