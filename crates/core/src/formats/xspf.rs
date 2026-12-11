// SPDX-FileCopyrightText: 2026 Tom André "emptyother" Vibeto
// SPDX-License-Identifier: GPL-3.0-or-later

//! XSPF ("spiff"), the XML Shareable Playlist Format, version 1.
//!
//! Known elements are read into the model. Unknown children of `<playlist>`
//! and `<track>` are kept as raw XML and written back unchanged.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use quick_xml::escape::{escape, unescape};
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

use super::WriteContext;
use crate::model::{EntryInfo, Playlist};
use crate::paths;

type ParseResult<T> = Result<T, String>;

pub(super) fn parse(text: &str, base_dir: &Path) -> ParseResult<Playlist> {
    let mut reader = Reader::from_str(text);
    reader.config_mut().trim_text(true);
    let mut playlist = Playlist::new();
    let mut seen_root = false;
    let mut depth = 0usize; // 1 = inside <playlist>, 2 = inside <trackList>

    loop {
        let start = position(&reader);
        match reader.read_event().map_err(|error| error.to_string())? {
            Event::Start(element) => {
                let name = local_name(&element)?;
                match (depth, name.as_str()) {
                    (0, "playlist") => {
                        seen_root = true;
                        depth = 1;
                    }
                    (0, other) => return Err(format!("root element is <{other}>, not <playlist>")),
                    (1, "trackList") => depth = 2,
                    (1, "title") => {
                        playlist.name = non_empty(read_text(&mut reader, &element)?);
                    }
                    (1, _) => {
                        skip_element(&mut reader, &element)?;
                        playlist
                            .preserved
                            .xspf_elements
                            .push(raw(text, start, &reader));
                    }
                    (2, "track") => parse_track(&mut reader, text, base_dir, &mut playlist)?,
                    _ => skip_element(&mut reader, &element)?,
                }
            }
            Event::Empty(element) => match (depth, local_name(&element)?.as_str()) {
                (0, "playlist") => seen_root = true,
                (1, "trackList" | "title") => {}
                (1, _) => playlist
                    .preserved
                    .xspf_elements
                    .push(raw(text, start, &reader)),
                _ => {}
            },
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Eof => break,
            _ => {}
        }
    }
    if !seen_root {
        return Err("no <playlist> element".into());
    }
    Ok(playlist)
}

fn parse_track(
    reader: &mut Reader<&[u8]>,
    text: &str,
    base_dir: &Path,
    playlist: &mut Playlist,
) -> ParseResult<()> {
    let mut location: Option<String> = None;
    let mut info = EntryInfo::default();
    let mut extras = Vec::new();
    loop {
        let start = position(reader);
        match reader.read_event().map_err(|error| error.to_string())? {
            Event::Start(element) => match local_name(&element)?.as_str() {
                "location" if location.is_none() => location = Some(read_text(reader, &element)?),
                "title" => info.title = non_empty(read_text(reader, &element)?),
                "creator" => info.artist = non_empty(read_text(reader, &element)?),
                "album" => info.album = non_empty(read_text(reader, &element)?),
                "trackNum" => info.track_number = read_text(reader, &element)?.parse().ok(),
                "duration" => {
                    info.duration = read_text(reader, &element)?
                        .parse::<u64>()
                        .ok()
                        .map(Duration::from_millis);
                }
                _ => {
                    skip_element(reader, &element)?;
                    extras.push(raw(text, start, reader));
                }
            },
            Event::Empty(_) => extras.push(raw(text, start, reader)),
            Event::End(_) => break, // </track>
            Event::Eof => return Err("unexpected end of file inside <track>".into()),
            _ => {}
        }
    }
    // A track without a usable location cannot be represented; drop it.
    let Some(parsed) = location
        .as_deref()
        .and_then(|location| paths::parse_uri_reference(location, base_dir))
    else {
        return Ok(());
    };
    let mut entry = playlist.new_entry(parsed.location, parsed.path_mode);
    entry.info = info;
    entry.preserved.xspf_elements = extras;
    playlist.push(entry);
    Ok(())
}

pub(super) fn write(playlist: &Playlist, context: &mut WriteContext<'_>) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\">\n",
    );
    if let Some(name) = &playlist.name {
        let _ = writeln!(out, "  <title>{}</title>", escape(name.as_str()));
    }
    for element in &playlist.preserved.xspf_elements {
        let _ = writeln!(out, "  {element}");
    }
    out.push_str("  <trackList>\n");
    for entry in playlist.entries() {
        out.push_str("    <track>\n");
        let _ = writeln!(
            out,
            "      <location>{}</location>",
            escape(context.uri_text(entry).as_str())
        );

        let meta = entry.meta.as_ref();
        let (mut artist, mut title) = entry.info.artist_and_title();
        if artist.is_none() && title.is_none() {
            artist = meta.and_then(|meta| meta.artist.clone());
            title = meta.and_then(|meta| meta.title.clone());
        }
        let album = entry
            .info
            .album
            .clone()
            .or_else(|| meta.and_then(|meta| meta.album.clone()));
        let track_number = entry
            .info
            .track_number
            .or_else(|| meta.and_then(|meta| meta.track_number));

        if let Some(title) = title {
            let _ = writeln!(out, "      <title>{}</title>", escape(title.as_str()));
        }
        if let Some(artist) = artist {
            let _ = writeln!(out, "      <creator>{}</creator>", escape(artist.as_str()));
        }
        if let Some(album) = album {
            let _ = writeln!(out, "      <album>{}</album>", escape(album.as_str()));
        }
        if let Some(number) = track_number {
            let _ = writeln!(out, "      <trackNum>{number}</trackNum>");
        }
        if let Some(duration) = entry.duration() {
            let _ = writeln!(out, "      <duration>{}</duration>", duration.as_millis());
        }
        for element in &entry.preserved.xspf_elements {
            let _ = writeln!(out, "      {element}");
        }
        out.push_str("    </track>\n");
    }
    out.push_str("  </trackList>\n</playlist>\n");
    out
}

fn position(reader: &Reader<&[u8]>) -> usize {
    usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX)
}

/// The source text from `start` to the reader's position, trimmed: the raw
/// XML of the element just read.
fn raw(text: &str, start: usize, reader: &Reader<&[u8]>) -> String {
    text.get(start..position(reader))
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn local_name(element: &BytesStart<'_>) -> ParseResult<String> {
    // quick-xml decodes names as UTF-8 already; this cannot fail any more,
    // but keeps the call sites uniform.
    Ok(element.local_name().as_ref().to_owned())
}

fn skip_element(reader: &mut Reader<&[u8]>, element: &BytesStart<'_>) -> ParseResult<()> {
    reader
        .read_to_end(element.name())
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// The text content of a simple element, unescaped (CDATA sections taken
/// literally) and trimmed.
fn read_text(reader: &mut Reader<&[u8]>, element: &BytesStart<'_>) -> ParseResult<String> {
    let raw = reader
        .read_text(element.name())
        .map_err(|error| error.to_string())?
        .into_inner();
    let mut out = String::new();
    let mut rest: &str = &raw;
    while let Some(open) = rest.find("<![CDATA[") {
        out.push_str(&unescape(&rest[..open]).map_err(|error| error.to_string())?);
        let after = &rest[open + "<![CDATA[".len()..];
        let close = after.find("]]>").ok_or("unterminated CDATA section")?;
        out.push_str(&after[..close]);
        rest = &after[close + "]]>".len()..];
    }
    out.push_str(&unescape(rest).map_err(|error| error.to_string())?);
    Ok(out.trim().to_owned())
}

fn non_empty(text: String) -> Option<String> {
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Location, PathMode};
    use crate::paths::MountTable;
    use std::path::PathBuf;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<playlist version="1" xmlns="http://xspf.org/ns/0/">
  <title>Bl&#229; &amp; gr&#248;nn</title>
  <creator>Someone</creator>
  <trackList>
    <track>
      <location>file:///home/tom/Musikk/Band/01%20F%C3%B8rste.flac</location>
      <title>Første</title>
      <creator>Band</creator>
      <album><![CDATA[Album <1>]]></album>
      <trackNum>1</trackNum>
      <duration>215400</duration>
      <extension application="http://example.org/app"><x a="1"/></extension>
    </track>
    <track>
      <location>../Band/02%20Andre.flac</location>
    </track>
    <track>
      <title>No location</title>
    </track>
  </trackList>
</playlist>
"#;

    #[test]
    fn parses_known_fields_and_keeps_unknown_elements() {
        let playlist = parse(SAMPLE, Path::new("/home/tom/Musikk/Lister")).unwrap();
        assert_eq!(playlist.name.as_deref(), Some("Blå & grønn"));
        assert_eq!(
            playlist.preserved.xspf_elements,
            ["<creator>Someone</creator>"]
        );

        let [first, second] = playlist.entries() else {
            panic!("two entries")
        };
        assert_eq!(
            first.location,
            Location::Local(PathBuf::from("/home/tom/Musikk/Band/01 Første.flac"))
        );
        assert_eq!(first.path_mode, PathMode::Absolute);
        assert_eq!(first.info.title.as_deref(), Some("Første"));
        assert_eq!(first.info.artist.as_deref(), Some("Band"));
        assert_eq!(first.info.album.as_deref(), Some("Album <1>"));
        assert_eq!(first.info.track_number, Some(1));
        assert_eq!(first.info.duration, Some(Duration::from_millis(215_400)));
        assert_eq!(
            first.preserved.xspf_elements,
            [r#"<extension application="http://example.org/app"><x a="1"/></extension>"#]
        );
        assert_eq!(
            second.location,
            Location::Local(PathBuf::from("/home/tom/Musikk/Band/02 Andre.flac"))
        );
        assert_eq!(second.path_mode, PathMode::Relative);
    }

    #[test]
    fn write_then_parse_round_trips() {
        let base = Path::new("/home/tom/Musikk/Lister");
        let playlist = parse(SAMPLE, base).unwrap();
        let mounts = MountTable::single_root();
        let mut context = WriteContext {
            target_dir: base,
            mounts: &mounts,
            hints: Vec::new(),
        };
        let written = write(&playlist, &mut context);
        assert!(
            written.contains(
                "<location>file:///home/tom/Musikk/Band/01%20F%C3%B8rste.flac</location>"
            )
        );
        assert!(written.contains("<location>../Band/02%20Andre.flac</location>"));
        assert!(written.contains("<album>Album &lt;1&gt;</album>"));
        let reparsed = parse(&written, base).unwrap();
        assert_eq!(reparsed.name, playlist.name);
        assert_eq!(reparsed.preserved, playlist.preserved);
        let pairs = reparsed.entries().iter().zip(playlist.entries());
        for (a, b) in pairs {
            assert_eq!(
                (&a.location, a.path_mode, &a.info, &a.preserved),
                (&b.location, b.path_mode, &b.info, &b.preserved)
            );
        }
    }

    #[test]
    fn rejects_other_documents() {
        assert!(parse("<html/>", Path::new("/")).is_err());
        assert!(parse("<playlist><trackList><track>", Path::new("/")).is_err());
    }
}
