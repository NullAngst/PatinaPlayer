//! Changing the tags in music files: one song's, or what the songs of an
//! album have in common.
//!
//! A file is read whole, changed in memory, and read back to check that the
//! new tags are there and the music is as long as it was. Only then does it
//! replace the old one, in one step, so a crash, a full disk or a format
//! that didn't take the change leaves the file as it was. The one playing
//! goes on playing: the player holds on to the old file until it's done.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use lofty::ape::ApeTag;
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::iff::wav::RiffInfoList;
use lofty::ogg::tag::VorbisComments;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, ItemValue, Tag, TagExt, TagItem, TagType};

use crate::library::tags::{self, TrackMeta, split_genres};

/// The tags that can be changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Field {
    Title,
    Artist,
    Album,
    AlbumArtist,
    Track,
    Disc,
    Year,
    Genre,
    Composer,
    Comment,
}

impl Field {
    /// In the order a form shows them.
    pub const SONG: [Field; 10] = [
        Field::Title,
        Field::Artist,
        Field::Album,
        Field::AlbumArtist,
        Field::Track,
        Field::Disc,
        Field::Year,
        Field::Genre,
        Field::Composer,
        Field::Comment,
    ];
    /// The ones that make sense for a whole album.
    pub const ALBUM: [Field; 8] = [
        Field::Album,
        Field::AlbumArtist,
        Field::Artist,
        Field::Genre,
        Field::Year,
        Field::Disc,
        Field::Composer,
        Field::Comment,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Field::Title => "Title",
            Field::Artist => "Artist",
            Field::Album => "Album",
            Field::AlbumArtist => "Album artist",
            Field::Track => "Track number",
            Field::Disc => "Disc number",
            Field::Year => "Year",
            Field::Genre => "Genre",
            Field::Composer => "Composer",
            Field::Comment => "Comment",
        }
    }

    /// What to type, where that isn't plain.
    pub fn hint(self) -> &'static str {
        match self {
            Field::Genre => "Several with ; between",
            _ => "",
        }
    }

    fn of(self, m: &TrackMeta) -> String {
        let number = |n: Option<u32>| n.map(|n| n.to_string());
        let text = match self {
            Field::Title => m.title.clone(),
            Field::Artist => m.artist.clone(),
            Field::Album => m.album.clone(),
            Field::AlbumArtist => m.album_artist.clone(),
            Field::Track => number(m.track_no),
            Field::Disc => number(m.disc_no),
            Field::Year => m.year.map(|y| y.to_string()),
            Field::Genre => (!m.genres.is_empty()).then(|| m.genres.join("; ")),
            Field::Composer => m.composer.clone(),
            Field::Comment => m.comment.clone(),
        };
        text.unwrap_or_default()
    }

    /// Where it's kept. The first one is written, all are taken away.
    fn keys(self) -> &'static [ItemKey] {
        match self {
            Field::Title => &[ItemKey::TrackTitle],
            Field::Artist => &[ItemKey::TrackArtist],
            Field::Album => &[ItemKey::AlbumTitle],
            Field::AlbumArtist => &[ItemKey::AlbumArtist],
            Field::Track => &[ItemKey::TrackNumber],
            Field::Disc => &[ItemKey::DiscNumber],
            Field::Year => &[ItemKey::RecordingDate, ItemKey::Year],
            Field::Genre => &[ItemKey::Genre],
            Field::Composer => &[ItemKey::Composer],
            Field::Comment => &[ItemKey::Comment, ItemKey::Description],
        }
    }
}

/// A tag's new value. Empty takes it out.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Change {
    pub field: Field,
    pub value: String,
}

/// One line of the form.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FormField {
    pub field: Field,
    pub value: String,
    /// The songs don't have the same one. Left empty, each keeps its own.
    pub mixed: bool,
}

/// What the songs at `paths` have in these fields.
pub fn read(paths: &[PathBuf], fields: &[Field]) -> Result<Vec<FormField>, String> {
    let mut all = Vec::with_capacity(paths.len());
    for p in paths {
        all.push(tags::read(p).ok_or_else(|| format!("Couldn't read {}", name(p)))?);
    }
    Ok(fields
        .iter()
        .map(|&field| {
            let mut values = all.iter().map(|m| field.of(m));
            let first = values.next().unwrap_or_default();
            let mixed = values.any(|v| v != first);
            FormField {
                field,
                value: if mixed { String::new() } else { first },
                mixed,
            }
        })
        .collect())
}

/// What's wrong with a value, if anything.
pub fn check(c: &Change) -> Result<(), String> {
    let v = c.value.trim();
    let number: u32 = v.parse().unwrap_or(0);
    match c.field {
        _ if v.is_empty() => Ok(()),
        Field::Track | Field::Disc if !(1..=9999).contains(&number) => {
            Err(format!("{} should be digits, like 7", c.field.label()))
        }
        Field::Year if v.len() != 4 || number == 0 => {
            Err("Year should be four digits, like 1994".into())
        }
        _ => Ok(()),
    }
}

/// Make the changes in the file at `path`. What's wrong comes back in
/// words, and the file is as it was then.
pub fn write(path: &Path, changes: &[Change]) -> Result<(), String> {
    changes.iter().try_for_each(check)?;
    // A link stays one: what it points at is changed.
    let file = std::fs::canonicalize(path).map_err(|e| format!("Couldn't open it: {e}"))?;
    let mut data = Cursor::new(std::fs::read(&file).map_err(|e| format!("Couldn't read it: {e}"))?);
    let cant = |e: &dyn std::fmt::Display| {
        let ext = file.extension().unwrap_or_default().to_string_lossy();
        format!("Couldn't change the tags of this .{ext} file: {e}")
    };
    let old = parse(&mut data, None).map_err(|e| cant(&e))?;
    let old_v23 = data.get_ref().starts_with(b"ID3\x03");
    let mut new = parse(&mut data, None).map_err(|e| cant(&e))?;
    add_main_tag(&mut new);
    for kind in new.tags().iter().map(Tag::tag_type).collect::<Vec<_>>() {
        // All of them: the ones that aren't changed would show through
        // where the main one was emptied.
        let tag = new.tag_mut(kind).expect("just listed");
        for c in changes {
            set(tag, c, old_v23);
        }
    }
    // Players in cars and old iPods read ID3v2.3 only, so a file that had
    // that keeps it.
    let opts = WriteOptions::new().use_id3v23(old_v23);
    save(&new, &mut data, opts).map_err(|e| cant(&e))?;

    let after = parse(&mut data, Some(old.file_type())).map_err(|e| cant(&e))?;
    let (a, b) = (old.properties(), after.properties());
    let as_long = a.duration().abs_diff(b.duration()).as_millis() <= 50;
    if !as_long || a.sample_rate() != b.sample_rate() || a.channels() != b.channels() {
        return Err(cant(&"the music in it came out different"));
    }
    let now = tags::from_tagged(&after);
    if let Some(c) = changes.iter().find(|c| !took(&now, c)) {
        return Err(cant(&format_args!("it can't hold {}", c.field.label())));
    }
    crate::atomic_write::write(&file, data.into_inner())
        .map_err(|e| format!("Couldn't save it: {e}"))
}

fn parse(data: &mut Cursor<Vec<u8>>, kind: Option<FileType>) -> Result<TaggedFile, String> {
    data.set_position(0);
    let probe = Probe::new(data);
    let probe = match kind {
        Some(k) => probe.set_file_type(k),
        None => probe.guess_file_type().map_err(|e| e.to_string())?,
    };
    probe.read().map_err(|e| e.to_string())
}

/// Put the tags in the file. Not with [`AudioFile::save_to`]: that leaves
/// out tags lofty has no name for in the kinds that aren't ID3 or MP4, and
/// people keep things of their own in those.
fn save(f: &TaggedFile, data: &mut Cursor<Vec<u8>>, opts: WriteOptions) -> Result<(), String> {
    for t in f.tags() {
        if !f.file_type().tag_support(t.tag_type()).is_writable() {
            continue;
        }
        data.set_position(0);
        match t.tag_type() {
            TagType::VorbisComments => VorbisComments::from(t.clone()).save_to(data, opts),
            TagType::Ape => ApeTag::from(t.clone()).save_to(data, opts),
            TagType::RiffInfo => RiffInfoList::from(t.clone()).save_to(data, opts),
            _ => t.save_to(data, opts),
        }
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The kind of tag this format is meant to have, if it has only others (an
/// MP3 with nothing but ID3v1, whose titles end after 30 letters): made
/// from what those say.
fn add_main_tag(f: &mut TaggedFile) {
    let kind = f.primary_tag_type();
    if f.tag(kind).is_some() {
        return;
    }
    let mut main = Tag::new(kind);
    for t in f.tags() {
        for i in t.items() {
            if main.get(i.key()).is_none() {
                main.push(i.clone());
            }
        }
        for p in t.pictures() {
            main.push_picture(p.clone());
        }
    }
    f.insert_tag(main);
}

fn set(tag: &mut Tag, c: &Change, one_genre: bool) {
    // Comments with a name on them are other programs' notes (iTunes keeps
    // its volume there). Yours is the one without.
    for &k in c.field.keys() {
        tag.take_filter(k, |i| i.description().is_empty())
            .for_each(drop);
    }
    let v = c.value.trim();
    if v.is_empty() {
        return;
    }
    let key = c.field.keys()[0];
    let several = matches!(
        tag.tag_type(),
        TagType::VorbisComments | TagType::Mp4Ilst | TagType::Ape | TagType::Id3v2
    ) && !one_genre;
    let values = match c.field {
        Field::Genre if several => split_genres(v),
        Field::Track | Field::Disc => vec![v.trim_start_matches('0').to_string()],
        _ => vec![v.to_string()],
    };
    for v in values {
        // One this kind of tag has no place for is left out of it: the main
        // one has it, which is checked after.
        tag.push(TagItem::new(key, ItemValue::Text(v)));
    }
    if c.field == Field::Year && tag.date().is_none() {
        tag.insert_text(ItemKey::Year, v.to_string());
    }
}

/// Whether the file says what it was told to.
fn took(now: &TrackMeta, c: &Change) -> bool {
    let same = |a: &str, b: &str| a.trim() == b.trim();
    match c.field {
        // Two spellings of one genre are read as one.
        Field::Genre => {
            let mut seen = std::collections::HashSet::new();
            let mut wanted = split_genres(&c.value);
            wanted.retain(|g| seen.insert(tags::normalize_genre(g)));
            wanted == now.genres
        }
        Field::Track | Field::Disc => c.field.of(now) == c.value.trim().trim_start_matches('0'),
        f => same(&f.of(now), &c.value),
    }
}

/// A file's name, for messages.
pub fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}
