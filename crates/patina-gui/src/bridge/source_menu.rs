//! The source menu of the Library and Record Wall layouts: what the
//! library shows, how each server is doing, and adding more.

use super::*;
use patina_core::library::scope::Pick;
use patina_core::remote::{ServerKind, is_remote, server_of};

/// What a row of the menu stands for.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum SourceAt {
    Pick(Pick),
    /// An Icecast server, which has streams and no songs to show.
    Icecast(String),
}

impl State {
    /// The rows, read when the menu opens and while it's open.
    pub(super) fn sync_sources(&mut self, ui: &AppWindow) {
        if self.classic() {
            return;
        }
        let servers = self.b.servers.clone();
        let state = |name: &str| {
            servers
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.state.clone())
        };
        ui.set_scope_dot(match self.b.scope() {
            Pick::Server(n) => light(state(n).as_ref()),
            _ if servers.iter().any(|s| light(Some(&s.state)) == 2) => 2,
            _ => 0,
        });
        if ui.get_menu() != 1 {
            return;
        }
        let roots = self.b.source_rows();
        // Another player's counts stay with it.
        let far = self.b.is_far();
        let songs = |of: &dyn Fn(&std::path::Path) -> bool| -> String {
            if far {
                return String::new();
            }
            count(roots.iter().filter(|r| of(&r.root)).map(|r| r.tracks).sum())
        };
        let scope = self.b.scope().clone();
        let mut at = Vec::new();
        let mut rows = Vec::new();
        for p in self.b.scope_choices() {
            let picked = p == scope;
            let label = ss(p.label());
            let row = match &p {
                Pick::All => SourceRow {
                    sub: ss(songs(&|_| true)),
                    dot: 3,
                    menu: 0,
                    label,
                    picked,
                },
                Pick::Local => {
                    let folders = &self.b.config.library.folders;
                    let gone = folders.iter().filter(|f| !f.is_dir()).count();
                    let (sub, dot) = if gone > 0 && !self.b.is_far() {
                        (format!("{gone} folder{} missing", s_(gone as i64)), 2)
                    } else {
                        let n = folders.len() as i64;
                        let all = songs(&|r| !is_remote(r));
                        (and(format!("{n} folder{}", s_(n)), all), 0)
                    };
                    SourceRow {
                        sub: ss(sub),
                        dot,
                        menu: 1,
                        label,
                        picked,
                    }
                }
                Pick::Server(name) => {
                    let st = state(name);
                    let kind = self.b.server(name).map(|c| c.kind);
                    let what = kind.map(kind_name).unwrap_or("Server");
                    SourceRow {
                        sub: ss(match doing(st.as_ref()) {
                            Some(d) => format!("{what}, {d}"),
                            None => and(what.into(), songs(&|r| server_of(r) == Some(name))),
                        }),
                        dot: light(st.as_ref()),
                        menu: 2,
                        label,
                        picked,
                    }
                }
            };
            rows.push(row);
            at.push(SourceAt::Pick(p));
        }
        for c in &self.b.config.servers {
            if c.kind.has_songs() {
                continue;
            }
            let st = state(&c.name);
            rows.push(SourceRow {
                label: ss(&c.name),
                sub: ss(format!(
                    "{}, {}",
                    kind_name(c.kind),
                    doing(st.as_ref()).unwrap_or_else(|| "its streams are in Radio".into())
                )),
                dot: light(st.as_ref()),
                picked: false,
                menu: 3,
            });
            at.push(SourceAt::Icecast(c.name.clone()));
        }
        self.source_at = at;
        update_model(&self.source_rows, rows);
    }

    /// The library has nothing in it at all, and isn't still looking. The
    /// Classic layout has always said "Nothing here."
    pub(super) fn no_music(&self) -> bool {
        !self.classic()
            && !self.b.is_far()
            && !self.b.library_status().is_some_and(|s| !s.ready)
            && self.b.source_rows().iter().all(|r| r.tracks == 0)
    }

    pub(super) fn source_pick(&mut self, i: usize) {
        if self.b.section != self.library_section {
            // What's picked is what the library shows, so go and see it.
            self.b.switch_soon(self.library_section);
        }
        match self.source_at.get(i).cloned() {
            Some(SourceAt::Pick(p)) => self.b.set_scope(p),
            Some(SourceAt::Icecast(_)) => self.b.switch_soon(Section::Radio),
            None => {}
        }
    }

    pub(super) fn source_act(&mut self, ui: &AppWindow, i: usize, act: &str) {
        let name = match self.source_at.get(i) {
            Some(SourceAt::Pick(Pick::Server(n)) | SourceAt::Icecast(n)) => n.clone(),
            Some(SourceAt::Pick(Pick::Local)) => {
                return match act {
                    "rescan" => self.b.rescan(),
                    _ => {
                        self.b.switch(Section::Settings);
                        ui.set_search_text(ss("folder"));
                        self.b.set_settings_filter("folder");
                    }
                };
            }
            _ => return,
        };
        match act {
            "sync" => self.b.sync_server(Some(&name)),
            "edit" => self.open_server(ui, Some(name)),
            "remove" => self.ask_remove_server(ui, name),
            _ => {
                let page = match self.b.server(&name).map(|c| c.kind) {
                    Some(ServerKind::Plex) => Section::Plex,
                    Some(ServerKind::Dlna) => Section::Dlna,
                    Some(ServerKind::Icecast) => Section::Icecast,
                    _ => Section::MusicServers,
                };
                self.b.switch_soon(page);
            }
        }
    }

    pub(super) fn source_add(&mut self, ui: &AppWindow, what: &str) {
        match what {
            "folder" => self.pick_folder(ui),
            "plex" => self
                .b
                .change_setting(&SettingKey::PlexSignIn, Change::Toggle),
            "plex-hand" => self.open_add_plex(ui),
            "server" => self.open_server(ui, None),
            "dlna" => self.b.find_dlna(),
            "icecast" => self.open_add_icecast(ui),
            "station" => self.open_station(ui, None),
            "podcast" => self.open_feed(ui),
            _ => {}
        }
    }
}

fn count(n: i64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("{out} song{}", s_(n))
}

fn kind_name(k: ServerKind) -> &'static str {
    match k {
        ServerKind::Plex => "Plex",
        ServerKind::Dlna => "DLNA",
        ServerKind::Icecast => "Icecast",
        ServerKind::Ampache => "Ampache",
        _ => "Music server",
    }
}

/// "Plex, 1,204 songs", or only the first when there's no second.
fn and(a: String, b: String) -> String {
    if b.is_empty() { a } else { format!("{a}, {b}") }
}

/// 0 fine, 1 busy, 2 trouble.
fn light(s: Option<&ServerState>) -> i32 {
    match s {
        Some(ServerState::Ready) => 0,
        Some(ServerState::Connecting | ServerState::Syncing { .. }) | None => 1,
        _ => 2,
    }
}

/// What a server's doing, when it isn't simply there.
fn doing(s: Option<&ServerState>) -> Option<String> {
    Some(match s? {
        ServerState::Ready => return None,
        ServerState::Connecting => "connecting".into(),
        ServerState::Syncing { done, total } if *total > 0 => format!("syncing, {done} of {total}"),
        ServerState::Syncing { .. } => "syncing".into(),
        ServerState::Offline(_) => "can't be reached".into(),
        ServerState::NoPassword => "needs its password".into(),
        ServerState::BadLogin => "wouldn't take the login".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_are_counted_with_commas() {
        assert_eq!(count(1), "1 song");
        assert_eq!(count(0), "0 songs");
        assert_eq!(count(999), "999 songs");
        assert_eq!(count(85_000), "85,000 songs");
        assert_eq!(count(1_234_567), "1,234,567 songs");
    }

    #[test]
    fn a_server_says_whats_wrong() {
        assert_eq!(doing(Some(&ServerState::Ready)), None);
        let off = ServerState::Offline("timed out".into());
        assert_eq!(light(Some(&off)), 2);
        assert_eq!(doing(Some(&off)).unwrap(), "can't be reached");
        let busy = ServerState::Syncing { done: 3, total: 9 };
        assert_eq!(
            (light(Some(&busy)), doing(Some(&busy)).unwrap().as_str()),
            (1, "syncing, 3 of 9")
        );
    }
}
