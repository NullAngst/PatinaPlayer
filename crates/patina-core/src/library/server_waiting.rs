//! Plays and hearts a server hasn't heard about yet, because it was away.
//! They wait here and go out with its next sync.

use rusqlite::params;

use super::{Library, Result};

/// Something to tell a server about one of its songs, by its id there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    /// It played at this Unix time.
    Played(i64),
    Hearted(bool),
}

/// One that's waiting, and its row.
#[derive(Debug, Clone, PartialEq)]
pub struct Waiting {
    pub id: i64,
    pub song: String,
    pub told: Told,
}

impl Library {
    pub fn wait_for_server(&self, server: &str, song: &str, told: Told) -> Result<()> {
        let (what, at) = match told {
            Told::Played(at) => ("play", at),
            Told::Hearted(true) => ("star", 0),
            Told::Hearted(false) => ("unstar", 0),
        };
        if matches!(told, Told::Hearted(_)) {
            // Only the last word on it counts.
            self.conn.execute(
                "DELETE FROM server_waiting WHERE server = ?1 AND song = ?2 AND what <> 'play'",
                params![server, song],
            )?;
        }
        self.conn.execute(
            "INSERT INTO server_waiting (server, song, what, at) VALUES (?1, ?2, ?3, ?4)",
            params![server, song, what, at],
        )?;
        Ok(())
    }

    /// What's waiting for a server, oldest first.
    pub fn waiting_for_server(&self, server: &str) -> Result<Vec<Waiting>> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, song, what, at FROM server_waiting WHERE server = ?1 ORDER BY id",
        )?;
        let rows = st.query_map([server], |r| {
            let what: String = r.get(2)?;
            Ok(Waiting {
                id: r.get(0)?,
                song: r.get(1)?,
                told: match what.as_str() {
                    "play" => Told::Played(r.get(3)?),
                    w => Told::Hearted(w == "star"),
                },
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn server_heard(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM server_waiting WHERE id = ?1", [id])?;
        Ok(())
    }
}
