//! Reading a server's list a page at a time, and knowing when to stop.

use serde_json::Value;

use super::{RemoteError, Result};

/// More than any library holds. A list that goes on past this is a server
/// making it up as it goes.
const MOST: usize = 5_000_000;

/// What came before in a list that's being read.
#[derive(Default)]
pub struct Pages {
    last: Vec<String>,
    total: usize,
}

impl Pages {
    /// Take note of a page by its ids. True when it's the last one all over
    /// again, from a server that takes no notice of where we want to start:
    /// that's all there is.
    ///
    /// Pages are compared whole and not id by id, since a playlist can have
    /// the same song many times.
    pub fn over(&mut self, ids: Vec<String>) -> Result<bool> {
        self.total += ids.len();
        if self.total > MOST {
            return Err(RemoteError::Parse("its list never ends".into()));
        }
        let again = !ids.is_empty() && ids == self.last;
        self.last = ids;
        Ok(again)
    }
}

/// The ids of what's in a JSON list, under `key`. A list of one can come
/// without its brackets.
pub fn ids(list: &Value, key: &str) -> Vec<String> {
    let id = |v: &Value| match v.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    };
    match list {
        Value::Array(a) => a.iter().map(id).collect(),
        Value::Object(_) => vec![id(list)],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(from: usize, n: usize) -> Vec<String> {
        (from..from + n).map(|i| i.to_string()).collect()
    }

    #[test]
    fn stops_when_the_same_page_comes_back() {
        let mut p = Pages::default();
        assert!(!p.over(page(0, 500)).unwrap());
        assert!(!p.over(page(500, 500)).unwrap());
        assert!(p.over(page(500, 500)).unwrap());
        // An empty one is the end of a list, which the caller knows.
        let mut p = Pages::default();
        assert!(!p.over(Vec::new()).unwrap());
        assert!(!p.over(Vec::new()).unwrap());
    }

    #[test]
    fn a_list_that_never_ends_is_refused() {
        let mut p = Pages::default();
        let bad = (0..).find(|i| p.over(page(i * 100_000, 100_000)).is_err());
        assert_eq!(bad, Some(50));
    }

    #[test]
    fn reads_ids_as_they_come() {
        let v = serde_json::json!([{"id": "a"}, {"id": 7}, {}]);
        assert_eq!(ids(&v, "id"), ["a", "7", ""]);
        assert_eq!(ids(&serde_json::json!({"id": "a"}), "id"), ["a"]);
        assert!(ids(&Value::Null, "id").is_empty());
    }
}
