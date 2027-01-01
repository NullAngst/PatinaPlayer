//! Turning parsed rules into SQL. A value from the user only ever reaches
//! the SQL through `Sql::arg`, as a bound `?N` parameter: never `format!`
//! a user's value into the SQL text. `cargo test -p patina-core --test
//! picking cannot_inject` throws injection payloads at it.

use super::*;
use crate::path_bytes::path_bytes;

pub(super) fn like_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

/// SQL for a query's conditions, with its parameters.
pub(super) struct Sql {
    pub(super) args: Vec<Value>,
    pub(super) now: i64,
}

impl Sql {
    pub(super) fn arg(&mut self, v: impl Into<Value>) -> String {
        self.args.push(v.into());
        format!("?{}", self.args.len())
    }

    pub(super) fn expr(&mut self, e: &Expr) -> String {
        match e {
            Expr::And(v) => format!(
                "({})",
                v.iter()
                    .map(|x| self.expr(x))
                    .collect::<Vec<_>>()
                    .join(" AND ")
            ),
            Expr::Or(v) => format!(
                "({})",
                v.iter()
                    .map(|x| self.expr(x))
                    .collect::<Vec<_>>()
                    .join(" OR ")
            ),
            // A rule on a tag a song doesn't have is unknown to SQL, and
            // NOT unknown is still unknown, so the song would drop out of
            // both a rule and its opposite. Unknown counts as false here,
            // so "not (artist is x)" keeps songs with no artist.
            Expr::Not(x) => format!("NOT COALESCE({}, 0)", self.expr(x)),
            Expr::Never(_) => "(last_played IS NULL)".into(),
            Expr::Cond { field, op, value } => self.cond(*field, *op, value),
        }
    }

    pub(super) fn cond(&mut self, field: Field, op: Op, value: &str) -> String {
        let col = field.column();
        match field.kind() {
            Kind::Text => {
                let (pat, eq) = match op {
                    Op::Is | Op::IsNot => (value.to_string(), true),
                    Op::Contains => (format!("%{}%", like_escape(value)), false),
                    Op::Starts => (format!("{}%", like_escape(value)), false),
                    Op::Ends => (format!("%{}", like_escape(value)), false),
                    _ => unreachable!("checked"),
                };
                let a = self.arg(pat);
                let test = if eq {
                    format!("{col} = {a} COLLATE NOCASE")
                } else {
                    format!("{col} LIKE {a} ESCAPE '\\'")
                };
                if op == Op::IsNot {
                    // No tag at all isn't the value either.
                    format!("NOT COALESCE(({test}), 0)")
                } else {
                    format!("({test})")
                }
            }
            Kind::Genre => {
                let norm = normalize_genre(value);
                let (test, a) = match op {
                    Op::Contains => (
                        "genre_norm LIKE",
                        self.arg(format!("%{}%", like_escape(&norm))),
                    ),
                    _ => ("genre_norm =", self.arg(norm)),
                };
                let esc = if op == Op::Contains {
                    " ESCAPE '\\'"
                } else {
                    ""
                };
                let exists = format!(
                    "EXISTS (SELECT 1 FROM track_genres g WHERE g.track_id = tracks.id AND g.{test} {a}{esc})"
                );
                if op == Op::IsNot {
                    format!("NOT {exists}")
                } else {
                    exists
                }
            }
            Kind::Number => {
                if let Some((lo, hi)) = range(value)
                    && matches!(op, Op::Is | Op::IsNot)
                {
                    let (a, b) = (self.arg(lo), self.arg(hi));
                    let not = if op == Op::IsNot { "NOT " } else { "" };
                    return format!("({col} IS NOT NULL AND {not}({col} BETWEEN {a} AND {b}))");
                }
                let n = number(field, value).unwrap_or(0);
                let a = self.arg(n);
                let sym = match op {
                    Op::Is => "=",
                    Op::IsNot => "!=",
                    Op::Lt => "<",
                    Op::Le => "<=",
                    Op::Gt => ">",
                    Op::Ge => ">=",
                    _ => unreachable!("checked"),
                };
                // A song with no year has no year below 2000 either.
                format!("({col} IS NOT NULL AND {col} {sym} {a})")
            }
            Kind::Time => {
                if let Some(secs) = age(value) {
                    let a = self.arg(self.now - secs);
                    // Younger than the age: after that time. Older than it:
                    // before it, and never for a song never played.
                    match op {
                        Op::Lt | Op::Le => format!("({col} IS NOT NULL AND {col} >= {a})"),
                        _ => format!("({col} IS NULL OR {col} < {a})"),
                    }
                } else {
                    let (t, end) = period(value).unwrap_or_default();
                    let a = self.arg(t);
                    let sym = match op {
                        Op::Lt => "<",
                        Op::Le => "<",
                        Op::Gt | Op::Ge => ">=",
                        _ => unreachable!("checked"),
                    };
                    // "> 2024-01-01" is from that day on; "<= 2024-01-01"
                    // takes the day in too, and "<= 2024-01" the whole month.
                    if op == Op::Le {
                        let b = self.arg(end);
                        let _ = a;
                        return format!("({col} IS NOT NULL AND {col} < {b})");
                    }
                    format!("({col} IS NOT NULL AND {col} {sym} {a})")
                }
            }
            Kind::Bool => {
                let want = truth(value).unwrap_or(true) != (op == Op::IsNot);
                format!("({col} = {})", i64::from(want))
            }
            Kind::Folder => {
                let p = crate::config::expand_tilde(value);
                let test = if op == Op::Contains {
                    // Bytes, since paths are stored as their raw bytes.
                    let a = self.arg(Value::Blob(
                        format!(
                            "%{}%",
                            like_escape(&String::from_utf8_lossy(&path_bytes(&p)))
                        )
                        .into_bytes(),
                    ));
                    format!("(CAST(path AS TEXT) LIKE CAST({a} AS TEXT) ESCAPE '\\')")
                } else {
                    let (lo, hi) = subtree_range(&p);
                    let (a, b) = (self.arg(lo), self.arg(hi));
                    format!("(path >= {a} AND path < {b})")
                };
                if op == Op::IsNot {
                    format!("NOT {test}")
                } else {
                    test
                }
            }
            Kind::Source => {
                let prefix = b"server://".to_vec();
                let test = if value.eq_ignore_ascii_case("local") {
                    let a = self.arg(Value::Blob(prefix.clone()));
                    format!("(substr(path, 1, {}) != {a})", prefix.len())
                } else {
                    let (lo, hi) = subtree_range(&crate::remote::root(value));
                    let (a, b) = (self.arg(lo), self.arg(hi));
                    format!("(path >= {a} AND path < {b})")
                };
                if op == Op::IsNot {
                    format!("NOT {test}")
                } else {
                    test
                }
            }
        }
    }
}

/// The WHERE for both boxes: the first box's rules, and none of the
/// second's. A song the second box's rules are unknown for (a tag it
/// doesn't have) isn't left out.
pub(super) fn where_clause(sql: &mut Sql, q: &Query) -> String {
    let mut parts = Vec::new();
    if let Some(e) = &q.expr {
        parts.push(sql.expr(e));
    }
    if let Some(x) = &q.exclude {
        parts.push(format!("NOT COALESCE({}, 0)", sql.expr(x)));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", parts.join(" AND "))
    }
}
