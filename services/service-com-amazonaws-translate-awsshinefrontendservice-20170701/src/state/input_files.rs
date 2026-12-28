// SPDX-License-Identifier: CC0-1.0

//! The INPUT FILES this service reads a resource's content out of, and the one
//! reading of each format they come in.
//!
//! Two resources are built from such a file: the custom terminology
//! `ImportTerminology` uploads, and the parallel data resource
//! `CreateParallelData` names in object storage. Both carry the same three
//! formats — `CSV`, `TSV` and `TMX` — and both lay their content out the same
//! way: a first row naming the LANGUAGE of each column, every later row holding
//! one entry's text in each of those languages (a TMX document says the same
//! thing with `<header srclang>` and one `<tuv xml:lang><seg>` per language).
//!
//! So the reading lives here once rather than in each operation: the languages a
//! resource declares, the entries it holds, how many rows the service could not
//! use and what it has to report about each of those are read by ONE parse,
//! whichever resource asked for it. What differs between the two is only the
//! BOUNDS they hold a file to, which the caller states ([`Limits`]).

use std::collections::BTreeMap;

use super::{
    canonical_language, TermEntry, FORMAT_CSV, FORMAT_TMX, FORMAT_TSV, MAX_AUXILIARY_WARNINGS,
};

/// The fewest language columns such a file declares: one to translate from and
/// one to translate into.
pub const MIN_LANGUAGE_COLUMNS: usize = 2;

/// The fewest non-empty cells a row needs to state a term in one language and
/// its translation in another; a row with fewer is counted as skipped rather
/// than refusing the whole file.
pub const MIN_FILLED_CELLS: usize = 2;

/// The bounds one resource's input file is read under: how many entries it may
/// declare before the parse stops reading, and how long one cell's text may be.
///
/// Stated by the caller because they are the OWNING resource's quotas rather
/// than the format's: a custom terminology holds at most 256 terms whose text a
/// `Term` can carry, while a parallel data resource holds the translation
/// examples its own quota bounds.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_rows: usize,
    pub max_cell_chars: usize,
}

/// What one input file declares: the language code of each column, in the order
/// the file declares them, one entry per usable row, how many rows the service
/// could not use, and what it has to report about each of those — the "errors or
/// warnings that were produced by your input file" an auxiliary location names.
pub struct ParsedRows {
    pub languages: Vec<&'static str>,
    pub entries: Vec<TermEntry>,
    pub skipped: usize,
    pub warnings: Vec<String>,
}

impl ParsedRows {
    /// How many UTF-8 CHARACTERS the entries this parse accepted carry, counting
    /// only the text of the examples themselves.
    pub fn imported_characters(&self) -> usize {
        self.entries
            .iter()
            .flat_map(|entry| entry.values.values())
            .map(|text| text.chars().count())
            .sum()
    }
}

/// Record one warning about the input file, up to the bound the report carries
/// ([`MAX_AUXILIARY_WARNINGS`]).
fn note(warnings: &mut Vec<String>, row: &str, reason: &str) {
    if warnings.len() < MAX_AUXILIARY_WARNINGS {
        warnings.push(format!("{row} was not imported: {reason}"));
    }
}

/// Parse the input file in the format the request declared.
pub fn parse_rows(file: &[u8], format: &str, limits: Limits) -> Result<ParsedRows, String> {
    match format {
        FORMAT_CSV => parse_delimited(file, b',', limits),
        FORMAT_TSV => parse_delimited(file, b'\t', limits),
        FORMAT_TMX => parse_tmx(file, limits),
        other => Err(format!("{other} is not a terminology data format")),
    }
}

/// Parse a CSV or TSV file: the first row names the languages of the columns,
/// every later row is one entry.
///
/// The parsing itself is the `csv` crate's; this only interprets the rows it
/// hands back. `flexible` accepts a short row (the service skips it) rather
/// than failing the whole file on one ragged line.
fn parse_delimited(file: &[u8], delimiter: u8, limits: Limits) -> Result<ParsedRows, String> {
    let mut reader = ::csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(file);
    let mut records = reader.records();
    let header = match records.next() {
        Some(row) => row.map_err(|error| format!("the header row could not be read ({error})"))?,
        None => return Err("the file holds no rows".to_string()),
    };
    let languages = language_columns(header.iter())?;

    let mut entries = Vec::new();
    let mut skipped = 0usize;
    let mut warnings = Vec::new();
    // The header row is the file's first, so the rows carrying entries start at
    // its second — which is the row a warning names.
    for (offset, row) in records.enumerate() {
        let row = row.map_err(|error| format!("a row could not be read ({error})"))?;
        let numbered = format!("row {}", offset + 2);
        let mut values = BTreeMap::new();
        let mut oversized = false;
        for (language, cell) in languages.iter().zip(row.iter()) {
            let cell = cell.trim();
            // A cell longer than an entry may carry is dropped with its row
            // rather than stored: no response could report it.
            if cell.chars().count() > limits.max_cell_chars {
                oversized = true;
                break;
            }
            if !cell.is_empty() {
                values.insert((*language).to_string(), cell.to_string());
            }
        }
        if oversized {
            skipped = skipped.saturating_add(1);
            note(
                &mut warnings,
                &numbered,
                &format!(
                    "it states a term longer than {} characters",
                    limits.max_cell_chars
                ),
            );
            continue;
        }
        if row.len() > languages.len() {
            skipped = skipped.saturating_add(1);
            note(
                &mut warnings,
                &numbered,
                &format!(
                    "it holds {} cells and the file declares {} language column(s)",
                    row.len(),
                    languages.len()
                ),
            );
            continue;
        }
        if values.len() < MIN_FILLED_CELLS {
            skipped = skipped.saturating_add(1);
            note(
                &mut warnings,
                &numbered,
                &format!(
                    "it states {} language(s) and a term needs at least {MIN_FILLED_CELLS}",
                    values.len()
                ),
            );
            continue;
        }
        entries.push(TermEntry { values });
        if entries.len() > limits.max_rows {
            // Stop reading rather than growing the store further: the caller
            // is already past the per-resource entry limit the import refuses.
            break;
        }
    }
    Ok(ParsedRows {
        languages,
        entries,
        skipped,
        warnings,
    })
}

/// The language code of each column of an input file's header row.
fn language_columns<'a>(
    declared: impl Iterator<Item = &'a str>,
) -> Result<Vec<&'static str>, String> {
    let mut languages: Vec<&'static str> = Vec::new();
    for column in declared {
        let language = canonical_language(column).ok_or_else(|| {
            format!("{column:?} is not a language Amazon Translate supports")
        })?;
        if languages.contains(&language) {
            return Err(format!("{language} is declared by two columns"));
        }
        languages.push(language);
    }
    if languages.len() < MIN_LANGUAGE_COLUMNS {
        return Err(format!(
            "the file declares {} language column(s), and a terminology needs at least {MIN_LANGUAGE_COLUMNS}",
            languages.len()
        ));
    }
    Ok(languages)
}

/// One language code read off a TMX attribute.
fn tmx_language(
    tag: &::quick_xml::events::BytesStart<'_>,
    attribute: &[u8],
) -> Option<&'static str> {
    for found in tag.attributes() {
        let Ok(found) = found else { continue };
        if found.key.as_ref() != attribute {
            continue;
        }
        let Ok(declared) = ::std::str::from_utf8(found.value.as_ref()) else {
            continue;
        };
        return canonical_language(declared);
    }
    None
}

/// Parse a TMX file: `<header srclang=…>` names the source language, and each
/// `<tu>` holds one `<tuv xml:lang=…><seg>` per language.
///
/// The XML parsing itself is the `quick-xml` crate's; this only interprets the
/// events it hands back, and stops once the file declares more entries than one
/// resource may hold.
fn parse_tmx(file: &[u8], limits: Limits) -> Result<ParsedRows, String> {
    let mut reader = ::quick_xml::Reader::from_reader(file);
    let mut buffer = Vec::new();

    let mut languages: Vec<&'static str> = Vec::new();
    let mut entries: Vec<TermEntry> = Vec::new();
    let mut skipped = 0usize;
    let mut warnings = Vec::new();
    let mut units = 0usize;

    let mut row: Option<BTreeMap<String, String>> = None;
    let mut row_oversized = false;
    let mut unit_language: Option<&'static str> = None;
    let mut segment: Option<String> = None;

    loop {
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(|error| format!("the file is not well-formed XML ({error})"))?;
        match event {
            ::quick_xml::events::Event::Eof => break,
            ::quick_xml::events::Event::Start(tag) | ::quick_xml::events::Event::Empty(tag) => {
                match tag.local_name().as_ref() {
                    b"header" => {
                        if let Some(language) = tmx_language(&tag, b"srclang") {
                            if !languages.contains(&language) {
                                languages.push(language);
                            }
                        }
                    }
                    b"tu" => {
                        row = Some(BTreeMap::new());
                        row_oversized = false;
                    }
                    b"tuv" => {
                        unit_language = tmx_language(&tag, b"xml:lang")
                            .or_else(|| tmx_language(&tag, b"lang"));
                    }
                    b"seg" => segment = Some(String::new()),
                    _ => {}
                }
            }
            ::quick_xml::events::Event::Text(text) => {
                if let Some(segment) = segment.as_mut() {
                    // The two steps the vendored XML codec takes for a text
                    // value: decode the bytes, then resolve the entity
                    // references `quick-xml` leaves verbatim.
                    let decoded = text
                        .xml10_content()
                        .map_err(|error| format!("a segment could not be read ({error})"))?;
                    let unescaped = ::quick_xml::escape::unescape(&decoded)
                        .map_err(|error| format!("a segment could not be read ({error})"))?;
                    segment.push_str(unescaped.as_ref());
                }
            }
            ::quick_xml::events::Event::CData(data) => {
                if let Some(segment) = segment.as_mut() {
                    segment.push_str(&String::from_utf8_lossy(data.as_ref()));
                }
            }
            ::quick_xml::events::Event::End(tag) => match tag.local_name().as_ref() {
                b"seg" => {
                    if let (Some(language), Some(text), Some(row)) =
                        (unit_language, segment.take(), row.as_mut())
                    {
                        let text = text.trim();
                        // A segment longer than an entry may carry takes its
                        // whole unit out of the resource: no response could
                        // report it.
                        if text.chars().count() > limits.max_cell_chars {
                            row_oversized = true;
                        } else if !text.is_empty() {
                            row.insert(language.to_string(), text.to_string());
                            if !languages.contains(&language) {
                                languages.push(language);
                            }
                        }
                    }
                }
                b"tuv" => unit_language = None,
                b"tu" => {
                    units = units.saturating_add(1);
                    if let Some(values) = row.take() {
                        let numbered = format!("translation unit {units}");
                        if row_oversized {
                            skipped = skipped.saturating_add(1);
                            note(
                                &mut warnings,
                                &numbered,
                                &format!(
                                    "it states a term longer than {} characters",
                                    limits.max_cell_chars
                                ),
                            );
                        } else if values.len() < MIN_FILLED_CELLS {
                            skipped = skipped.saturating_add(1);
                            note(
                                &mut warnings,
                                &numbered,
                                &format!(
                                    "it states {} language(s) and a term needs at least \
                                     {MIN_FILLED_CELLS}",
                                    values.len()
                                ),
                            );
                        } else {
                            entries.push(TermEntry { values });
                        }
                    }
                    row_oversized = false;
                    if entries.len() > limits.max_rows {
                        break;
                    }
                }
                _ => {}
            },
            _ => {}
        }
        buffer.clear();
    }

    if languages.len() < MIN_LANGUAGE_COLUMNS {
        return Err(format!(
            "the file declares {} language(s), and a terminology needs at least {MIN_LANGUAGE_COLUMNS}",
            languages.len()
        ));
    }
    Ok(ParsedRows {
        languages,
        entries,
        skipped,
        warnings,
    })
}
