//! Reading a smart playlist's rules from text: the lexer, the parser,
//! the limits on what it takes, and reading values (numbers, ranges,
//! ages, dates).

use super::*;

pub(super) fn err<T>(msg: impl Into<String>) -> std::result::Result<T, ParseError> {
    Err(ParseError(msg.into()))
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Tok {
    Word(String),
    Str(String),
    Sym(&'static str),
    Open,
    Close,
}

pub(super) fn lex(s: &str) -> std::result::Result<Vec<Tok>, ParseError> {
    let mut out = Vec::new();
    let mut it = s.chars().peekable();
    while let Some(&c) = it.peek() {
        if c.is_whitespace() || c == ',' {
            it.next();
        } else if c == '(' {
            it.next();
            out.push(Tok::Open);
        } else if c == ')' {
            it.next();
            out.push(Tok::Close);
        } else if c == '"' || c == '\'' || c == '\u{201c}' || c == '\u{2018}' {
            let close = match c {
                '\u{201c}' => '\u{201d}',
                '\u{2018}' => '\u{2019}',
                q => q,
            };
            it.next();
            let mut v = String::new();
            let mut closed = false;
            for ch in it.by_ref() {
                if ch == close || (close != c && ch == c) {
                    closed = true;
                    break;
                }
                v.push(ch);
            }
            if !closed {
                return err("A quote isn't closed");
            }
            out.push(Tok::Str(v));
        } else if "=!<>~^$".contains(c) {
            it.next();
            let two = it.peek().copied();
            let sym = match (c, two) {
                ('=', Some('=')) => {
                    it.next();
                    "="
                }
                ('!', Some('=')) | ('<', Some('>')) => {
                    it.next();
                    "!="
                }
                ('<', Some('=')) => {
                    it.next();
                    "<="
                }
                ('>', Some('=')) => {
                    it.next();
                    ">="
                }
                ('^', Some('=')) => {
                    it.next();
                    "^="
                }
                ('$', Some('=')) => {
                    it.next();
                    "$="
                }
                ('=', _) => "=",
                ('<', _) => "<",
                ('>', _) => ">",
                ('~', _) => "~",
                ('!', _) => "!",
                _ => return err(format!("\"{c}\" isn't something I know here")),
            };
            out.push(Tok::Sym(sym));
        } else {
            let mut w = String::new();
            while let Some(&ch) = it.peek() {
                if ch.is_whitespace() || "()=!<>~,\"".contains(ch) {
                    break;
                }
                // "^" and "$" only start an operator.
                if (ch == '^' || ch == '$') && !w.is_empty() {
                    break;
                }
                w.push(ch);
                it.next();
            }
            out.push(Tok::Word(w));
        }
    }
    Ok(out)
}

/// Limits on a query, so a pasted wall of text or ten thousand nested
/// parentheses gets a plain message instead of a stack overflow in the
/// parser or a query SQLite refuses. Far above anything a person types.
pub(super) const MAX_CHARS: usize = 4000;

pub(super) const MAX_DEPTH: usize = 32;

pub(super) const MAX_CONDITIONS: usize = 200;

pub(super) struct Parser {
    pub(super) toks: Vec<Tok>,
    pub(super) pos: usize,
    /// How many "(" and "not" deep the parser is right now.
    pub(super) depth: usize,
    /// Conditions read so far.
    pub(super) conds: usize,
}

impl Parser {
    pub(super) fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    pub(super) fn peek_word(&self) -> Option<String> {
        match self.peek() {
            Some(Tok::Word(w)) => Some(w.to_lowercase()),
            _ => None,
        }
    }

    pub(super) fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }

    pub(super) fn eat_word(&mut self, w: &str) -> bool {
        if self.peek_word().as_deref() == Some(w) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    /// Where the condition part stops: the end, a ")" or "sort"/"limit".
    pub(super) fn at_tail(&self) -> bool {
        match self.peek() {
            None | Some(Tok::Close) => true,
            Some(Tok::Word(w)) => matches!(w.to_lowercase().as_str(), "sort" | "limit"),
            _ => false,
        }
    }

    pub(super) fn expr(&mut self) -> std::result::Result<Expr, ParseError> {
        let mut parts = vec![self.and_expr()?];
        while self.eat_word("or") {
            parts.push(self.and_expr()?);
        }
        Ok(if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Expr::Or(parts)
        })
    }

    pub(super) fn and_expr(&mut self) -> std::result::Result<Expr, ParseError> {
        let mut parts = vec![self.unary()?];
        loop {
            if self.eat_word("and") {
                parts.push(self.unary()?);
                continue;
            }
            if self.at_tail() || self.peek_word().as_deref() == Some("or") {
                break;
            }
            // Clauses side by side mean "and".
            parts.push(self.unary()?);
        }
        Ok(if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Expr::And(parts)
        })
    }

    pub(super) fn deeper(&mut self) -> std::result::Result<(), ParseError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return err(format!(
                "That's nested more than {MAX_DEPTH} deep. Take out some parentheses or nots"
            ));
        }
        Ok(())
    }

    pub(super) fn unary(&mut self) -> std::result::Result<Expr, ParseError> {
        if self.eat_word("not") || matches!(self.peek(), Some(Tok::Sym("!"))) {
            if matches!(self.peek(), Some(Tok::Sym("!"))) {
                self.pos += 1;
            }
            self.deeper()?;
            let e = Expr::Not(Box::new(self.unary()?));
            self.depth -= 1;
            return Ok(e);
        }
        if matches!(self.peek(), Some(Tok::Open)) {
            self.pos += 1;
            self.deeper()?;
            let e = self.expr()?;
            if !matches!(self.next(), Some(Tok::Close)) {
                return err("A \"(\" isn't closed");
            }
            self.depth -= 1;
            return Ok(e);
        }
        self.conds += 1;
        if self.conds > MAX_CONDITIONS {
            return err(format!(
                "That's more than {MAX_CONDITIONS} rules. Split it into two smart playlists"
            ));
        }
        self.cond()
    }

    pub(super) fn cond(&mut self) -> std::result::Result<Expr, ParseError> {
        let word = match self.next() {
            Some(Tok::Word(w)) => w.to_lowercase(),
            Some(Tok::Str(s)) => {
                return err(format!(
                    "\"{s}\" needs a field in front, like artist is \"{s}\""
                ));
            }
            Some(Tok::Close) => return err("There's a \")\" with no \"(\""),
            Some(Tok::Sym(s)) => return err(format!("\"{s}\" needs a field in front of it")),
            Some(Tok::Open) => unreachable!(),
            None => return err("The query stops halfway through a clause"),
        };
        // Words that stand alone.
        match word.as_str() {
            "lossy" => {
                return Ok(Expr::Cond {
                    field: Field::Lossless,
                    op: Op::Is,
                    value: "no".into(),
                });
            }
            "never" if self.eat_word("played") => return Ok(Expr::Never(Field::Played)),
            "unrated" => {
                return Ok(Expr::Cond {
                    field: Field::Rating,
                    op: Op::Is,
                    value: "0".into(),
                });
            }
            _ => {}
        }
        // "album artist" as two words.
        let word = if word == "album" && self.peek_word().as_deref() == Some("artist") {
            self.pos += 1;
            "albumartist".to_string()
        } else {
            word
        };
        let Some(field) = Field::parse(&word) else {
            return err(format!(
                "I don't know the field \"{word}\". {}",
                HELP.split(". Example").next().unwrap_or(HELP)
            ));
        };
        if field == Field::Lossless && !self.at_op() {
            return Ok(Expr::Cond {
                field,
                op: Op::Is,
                value: "yes".into(),
            });
        }
        if field == Field::Played && self.eat_word("never") {
            return Ok(Expr::Never(field));
        }
        let op = self.op(field)?;
        if field == Field::Played && op == Op::Is && self.eat_word("never") {
            return Ok(Expr::Never(field));
        }
        let value = match self.next() {
            Some(Tok::Word(w)) => w,
            Some(Tok::Str(s)) => s,
            _ => {
                return err(format!(
                    "{} {} needs a value after it",
                    field.name(),
                    op_name(op)
                ));
            }
        };
        let cond = Expr::Cond { field, op, value };
        check(&cond)?;
        Ok(cond)
    }

    pub(super) fn at_op(&self) -> bool {
        match self.peek() {
            Some(Tok::Sym(_)) => true,
            Some(Tok::Word(w)) => matches!(
                w.to_lowercase().as_str(),
                "is" | "isnt" | "isn't" | "contains" | "has" | "starts" | "ends"
            ),
            _ => false,
        }
    }

    pub(super) fn op(&mut self, field: Field) -> std::result::Result<Op, ParseError> {
        let op = match self.next() {
            Some(Tok::Sym(s)) => match s {
                "=" => Op::Is,
                "!=" => Op::IsNot,
                "<" => Op::Lt,
                "<=" => Op::Le,
                ">" => Op::Gt,
                ">=" => Op::Ge,
                "~" => Op::Contains,
                "^=" => Op::Starts,
                "$=" => Op::Ends,
                _ => return err(format!("\"{s}\" can't go after {}", field.name())),
            },
            Some(Tok::Word(w)) => match w.to_lowercase().as_str() {
                "is" => {
                    if self.eat_word("not") {
                        Op::IsNot
                    } else {
                        Op::Is
                    }
                }
                "isnt" | "isn't" => Op::IsNot,
                "contains" | "has" => Op::Contains,
                "starts" => {
                    self.eat_word("with");
                    Op::Starts
                }
                "ends" => {
                    self.eat_word("with");
                    Op::Ends
                }
                // "year 1990-1999", "rating 5": a value straight after.
                _ => {
                    self.pos -= 1;
                    Op::Is
                }
            },
            Some(Tok::Str(_)) => {
                self.pos -= 1;
                Op::Is
            }
            _ => return err(format!("{} needs something to compare with", field.name())),
        };
        Ok(op)
    }

    pub(super) fn tail(&mut self, q: &mut Query) -> std::result::Result<(), ParseError> {
        loop {
            if self.eat_word("sort") || self.eat_word("order") {
                self.eat_word("by");
                let Some(w) = self.peek_word() else {
                    return err(
                        "sort by needs one of: album, title, artist, year, added, played, plays, rating, length, random",
                    );
                };
                self.pos += 1;
                let Some(key) = SortKey::parse(&w) else {
                    return err(format!(
                        "I can't sort by \"{w}\". Sort by album, title, artist, year, added, played, plays, rating, length or random"
                    ));
                };
                let desc = if self.eat_word("desc") || self.eat_word("descending") {
                    true
                } else if self.eat_word("asc") || self.eat_word("ascending") {
                    false
                } else {
                    key.desc_by_default()
                };
                q.sort = Some((key, desc));
            } else if self.eat_word("limit") || self.eat_word("first") {
                // "100", "90 minutes", "2 hours", "700 mb", or "4gb" as one word.
                let w = match self.next() {
                    Some(Tok::Word(w)) => w.to_lowercase(),
                    _ => String::new(),
                };
                let (num, mut unit) = split_unit(&w);
                let n = num.parse::<u32>().ok().filter(|n| *n > 0);
                let Some(n) = n else {
                    return err(
                        "limit needs a number: limit 100 (songs), limit 90 minutes, limit 2 hours, limit 700 mb, limit 4 gb",
                    );
                };
                let next = self.peek_word().unwrap_or_default();
                if unit.is_empty()
                    && !next.is_empty()
                    && !matches!(next.as_str(), "sort" | "order" | "limit" | "first")
                {
                    self.pos += 1;
                    unit = next.as_str();
                }
                let Some(make) = Limit::unit(unit) else {
                    return err(format!(
                        "limit takes songs, minutes, hours, mb or gb, not \"{unit}\""
                    ));
                };
                q.limit = Some(make(n));
            } else if self.peek().is_none() {
                return Ok(());
            } else {
                return err(match self.peek() {
                    Some(Tok::Close) => "There's a \")\" with no \"(\"".to_string(),
                    _ => "Only sort by and limit can come after them".to_string(),
                });
            }
        }
    }
}

pub(super) fn op_name(op: Op) -> &'static str {
    match op {
        Op::Is => "is",
        Op::IsNot => "isn't",
        Op::Contains => "contains",
        Op::Starts => "starts with",
        Op::Ends => "ends with",
        Op::Lt => "<",
        Op::Le => "<=",
        Op::Gt => ">",
        Op::Ge => ">=",
    }
}

/// Reject a clause whose operator or value can't work for its field, at
/// parse time, so a bad query never gets saved.
pub(super) fn check(e: &Expr) -> std::result::Result<(), ParseError> {
    let Expr::Cond { field, op, value } = e else {
        return Ok(());
    };
    let name = field.name();
    match field.kind() {
        Kind::Text | Kind::Genre => {
            if matches!(op, Op::Lt | Op::Le | Op::Gt | Op::Ge) {
                return err(format!(
                    "{name} is text: use is, isn't, contains, starts with or ends with"
                ));
            }
            if *field == Field::Genre && matches!(op, Op::Starts | Op::Ends) {
                return err("genre takes is, isn't or contains");
            }
        }
        Kind::Number => {
            if matches!(op, Op::Contains | Op::Starts | Op::Ends) {
                return err(format!("{name} is a number: use =, !=, <, <=, > or >="));
            }
            if range(value).is_some() && matches!(op, Op::Is | Op::IsNot) {
                return Ok(());
            }
            if number(*field, value).is_none() {
                return err(match field {
                    Field::Length => format!("\"{value}\" isn't a length. Try 4:30, 5m or 300s"),
                    Field::Rate => {
                        format!("\"{value}\" isn't a sample rate. Try 44100, 96k or 44.1k")
                    }
                    Field::Year => {
                        format!("\"{value}\" isn't a year. Try 1994, or 1990-1999 for a span")
                    }
                    _ => format!("\"{value}\" isn't a number"),
                });
            }
        }
        Kind::Time => {
            if !matches!(op, Op::Lt | Op::Le | Op::Gt | Op::Ge) {
                return err(format!(
                    "{name} takes < or > with an age or a date: {name} < 30d is in the last 30 days, \
                     {name} > 6mo is longer ago than six months, {name} > 2024-01-01 is after that day"
                ));
            }
            if age(value).is_none() && date(value).is_none() {
                return err(format!(
                    "\"{value}\" isn't an age or a date. Ages: 12h, 30d, 2w, 6mo, 1y. Dates: 2024-01-31"
                ));
            }
        }
        Kind::Bool => {
            if !matches!(op, Op::Is | Op::IsNot) || truth(value).is_none() {
                return err("lossless stands alone, or takes is yes or is no");
            }
        }
        Kind::Folder => {
            if !matches!(op, Op::Is | Op::IsNot | Op::Contains) {
                return err(
                    "folder takes is (the folder and everything under it), isn't or contains",
                );
            }
        }
        Kind::Source => {
            if !matches!(op, Op::Is | Op::IsNot) {
                return err("source takes is or isn't: source is local, source is Home");
            }
        }
    }
    Ok(())
}

/// Parse a query. An empty one matches everything.
pub fn parse(text: &str) -> std::result::Result<Query, ParseError> {
    if text.chars().count() > MAX_CHARS {
        return err(format!(
            "That's longer than {MAX_CHARS} characters. Shorten it, or split it into two smart playlists"
        ));
    }
    let toks = lex(text)?;
    let mut p = Parser {
        toks,
        pos: 0,
        depth: 0,
        conds: 0,
    };
    let mut q = Query {
        expr: None,
        exclude: None,
        sort: None,
        limit: None,
    };
    if !p.at_tail() {
        q.expr = Some(p.expr()?);
    }
    p.tail(&mut q)?;
    Ok(q)
}

/// Both boxes: the songs to take (`include`, with any sort and limit), and
/// the songs to leave out (`exclude`, rules only). Either can be empty;
/// an empty first box takes every song.
pub fn parse_with(include: &str, exclude: &str) -> std::result::Result<Query, ParseError> {
    let mut q = parse(include)?;
    if !exclude.trim().is_empty() {
        let x = parse(exclude).map_err(|e| ParseError(format!("Leave out: {e}")))?;
        if x.sort.is_some() || x.limit.is_some() {
            return err("Leave out: sort by and limit go in the first box");
        }
        q.exclude = x.expr;
    }
    Ok(q)
}

/// "4:30", "5m", "300s", "1h", "300" (seconds) as seconds; a sample rate
/// "96k", "44.1k", "96khz" as Hz; anything else as a plain number.
pub(super) fn number(field: Field, v: &str) -> Option<i64> {
    let v = v.trim().to_lowercase();
    match field {
        Field::Length => {
            if let Some((m, s)) = v.split_once(':') {
                let (m, s) = (m.parse::<i64>().ok()?, s.parse::<i64>().ok()?);
                return m.checked_mul(60)?.checked_add(s);
            }
            let (n, unit) = split_unit(&v);
            let n: f64 = n.parse().ok()?;
            let mul = match unit {
                "" | "s" | "sec" | "secs" => 1.0,
                "m" | "min" | "mins" => 60.0,
                "h" | "hr" | "hrs" => 3600.0,
                _ => return None,
            };
            Some((n * mul).round() as i64)
        }
        Field::Rate => {
            let (n, unit) = split_unit(&v);
            let n: f64 = n.parse().ok()?;
            let mul = match unit {
                "" | "hz" => 1.0,
                "k" | "khz" => 1000.0,
                _ => return None,
            };
            Some((n * mul).round() as i64)
        }
        _ => v.parse().ok(),
    }
}

pub(super) fn range(v: &str) -> Option<(i64, i64)> {
    let (a, b) = v.split_once('-')?;
    let (a, b) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    Some(if a <= b { (a, b) } else { (b, a) })
}

pub(super) fn split_unit(v: &str) -> (&str, &str) {
    let i = v
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(v.len());
    (&v[..i], v[i..].trim())
}

/// An age in seconds: "12h", "30d", "2w", "6mo", "1y". A bare number is days.
pub(super) fn age(v: &str) -> Option<i64> {
    let v = v.trim().to_lowercase();
    let (n, unit) = split_unit(&v);
    let n: f64 = n.parse().ok()?;
    let day = 86_400.0;
    let mul = match unit {
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
        "" | "d" | "day" | "days" => day,
        "w" | "wk" | "week" | "weeks" => 7.0 * day,
        // "m" is months here: nobody asks for songs added in the last
        // ten minutes.
        "m" | "mo" | "mon" | "month" | "months" => 30.0 * day,
        "y" | "yr" | "year" | "years" => 365.0 * day,
        _ => return None,
    };
    Some((n * mul).round() as i64)
}

/// A date, "2024-01-31" or "2024-01" or "2024", as the Unix time it starts,
/// in local time.
pub(super) fn date(v: &str) -> Option<i64> {
    period(v).map(|(from, _)| from)
}

/// The Unix times that day, month or year starts, and the next one.
pub(super) fn period(v: &str) -> Option<(i64, i64)> {
    use chrono::{Days, Local, Months, NaiveDate, TimeZone};
    let parts: Vec<&str> = v.split('-').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let (y, m, d) = match parts.as_slice() {
        [y] if y.len() == 4 => (y.parse().ok()?, 1, 1),
        [y, m] => (y.parse().ok()?, m.parse().ok()?, 1),
        [y, m, d] => (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?),
        _ => return None,
    };
    let from = NaiveDate::from_ymd_opt(y, m, d)?;
    let to = match parts.len() {
        1 => from.checked_add_months(Months::new(12)),
        2 => from.checked_add_months(Months::new(1)),
        _ => from.checked_add_days(Days::new(1)),
    }?;
    let starts = |day: NaiveDate| {
        let midnight = day.and_hms_opt(0, 0, 0)?;
        Some(Local.from_local_datetime(&midnight).earliest()?.timestamp())
    };
    Some((starts(from)?, starts(to)?))
}

pub(super) fn truth(v: &str) -> Option<bool> {
    match v.to_lowercase().as_str() {
        "yes" | "y" | "true" | "on" | "1" => Some(true),
        "no" | "n" | "false" | "off" | "0" => Some(false),
        _ => None,
    }
}
