// SPDX-License-Identifier: CC0-1.0

//! The ENTRIES an Amazon Rekognition Custom Labels dataset holds: the JSON Line a single
//! image is stated by, the identity one carries, and what a set of them adds up to.
//!
//! ## The rule this module implements
//!
//! A dataset is a set of entries and "a single update or addition is an entry (JSON Line) that
//! provides information about a single image"
//! (`smithy_query(query="shape",shape="DatasetChanges")`), so an entry's identity is the image
//! it is about: the `source-ref` it names. That is what makes a set of entries a SET —
//! "to update an existing entry, you match the `source-ref` field of the update entry with the
//! `source-ref` field of the entry that you want to update. If the `source-ref` field doesn't
//! match an existing entry, the entry is added to dataset as a new entry" (same shape) — and it
//! is the whole of [`DatasetContents::apply`]: an entry naming an image the dataset already
//! holds REPLACES the statement the dataset held about that image, and one naming an image it
//! does not hold is added beside them.
//!
//! What a dataset REPORTS about itself is then counted off the entries it holds rather than
//! tracked beside them: the four members of `DatasetStats` are "the total number of images in
//! the dataset", "the total number of images in the dataset that have labels", "the total
//! number of labels declared in the dataset" and "the total number of entries that contain at
//! least one error" (`smithy_query(query="shape",shape="DatasetStats")`), each a function of
//! the same entries, so no count can drift from what the dataset holds.
//!
//! The entries themselves are read the same way wherever they come from — the Ground Truth
//! manifest a `CreateDataset` names ([`super::dataset_source`]) and the `Changes` an
//! `UpdateDatasetEntries` carries are both JSON Lines in the Amazon SageMaker Ground Truth
//! form — so one reading of a line serves both: [`DatasetEntry::read`] states what one line
//! says about one image, and nothing here reads the image itself. An entry is a statement
//! about an image, and what this module keeps is the statements.

use std::collections::BTreeSet;

use ::serde_json::Value;

use crate::ops::types::DatasetStats;

/// The member of one entry that names the image the entry is about: "you match the
/// `source-ref` field of the update entry with the `source-ref` field of the entry that you
/// want to update" (`DatasetChanges$GroundTruth`), so an entry without it is about no image.
const SOURCE_REF_MEMBER: &str = "source-ref";

/// The suffix of the member that carries the METADATA of a label attribute: a Ground Truth
/// entry states a label under an attribute name and its metadata under that name plus this
/// suffix, which is where the label's own NAME is written.
const METADATA_SUFFIX: &str = "-metadata";

/// The member a label attribute's metadata names an image-level label in.
const CLASS_NAME_MEMBER: &str = "class-name";

/// The member a label attribute's metadata names the labels of a localization attribute in: a
/// map from the class id each annotation carries to that class's own name.
const CLASS_MAP_MEMBER: &str = "class-map";

/// How many entries one dataset of this store will hold before an update is refused with the
/// modelled `LimitExceededException`.
///
/// The same reasoning as [`super::MAX_PROJECTS`]: the store is this process's memory, so a
/// caller repeating `UpdateDatasetEntries` is refused rather than allowed to grow it without
/// limit. It is the EMULATOR's ceiling and far below Rekognition's own published quota, and
/// the modelled error is the one AWS answers past that quota, so a client sees a limit refusal
/// either way.
pub const MAX_ENTRIES_PER_DATASET: usize = 1_000;

/// The longest ONE entry of a dataset may be: the top of the modelled `DatasetEntry` length
/// range (`length 1..100000`, `smithy_query(query="shape",shape="DatasetEntry")`), which is the
/// longest JSON Line this API reports an entry of a dataset as. A line longer than that is not
/// an entry a dataset can hold, so a change carrying one is refused rather than stored in a
/// form no read could report.
pub const MAX_ENTRY_BYTES: usize = 100_000;

/// ONE entry of a dataset: the JSON Line as it was written, the image it is about, and what it
/// declares about that image.
///
/// The line is kept verbatim because the entry IS the line — a `DatasetEntry` on the wire is
/// "a JSON Line which contains the information for a single image"
/// (`smithy_query(query="shape",shape="DatasetEntry")`) — while the image it names and the
/// labels it declares are read off it once, here, so every reader of the dataset agrees on
/// them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatasetEntry {
    /// The `source-ref` the entry names, and `None` for a line that is not an entry about an
    /// image at all: one that is not a JSON object, or one that names no image. Such a line is
    /// an entry that "contains at least one error", which is what `ErrorEntries` counts.
    pub source_ref: Option<String>,
    /// The JSON Line as the manifest or the update wrote it.
    pub line: String,
    /// The distinct label names this entry declares; see [`labels_of_entry`].
    pub labels: BTreeSet<String>,
    /// Whether the entry declares a label attribute at all, which is what `LabeledEntries`
    /// counts. An attribute whose metadata declares no name still makes the entry a labeled
    /// one, so this is not "declares a label name".
    pub labeled: bool,
}

impl DatasetEntry {
    /// What ONE JSON Line says about one image.
    ///
    /// A line that is not a JSON object, and an object naming no image, are entries that carry
    /// an error: nothing is invented for them, and neither is reported as being about an image.
    pub fn read(line: &str) -> Self {
        let line = line.to_string();
        let Ok(Value::Object(entry)) = ::serde_json::from_str::<Value>(&line) else {
            return Self {
                source_ref: None,
                line,
                labels: BTreeSet::new(),
                labeled: false,
            };
        };
        let Some(source_ref) = entry
            .get(SOURCE_REF_MEMBER)
            .and_then(Value::as_str)
            .filter(|reference| !reference.is_empty())
            .map(ToString::to_string)
        else {
            // An object that names no image states nothing ABOUT an image, so it declares
            // neither a label nor a label attribute: it is an entry carrying an error and
            // nothing else.
            return Self {
                source_ref: None,
                line,
                labels: BTreeSet::new(),
                labeled: false,
            };
        };
        let labeled = entry.keys().any(|member| is_label_attribute(member));
        let labels = labels_of_entry(&entry);
        Self {
            source_ref: Some(source_ref),
            line,
            labels,
            labeled,
        }
    }

    /// Whether this entry is one that "contains at least one error": a line that states nothing
    /// about an image.
    pub fn has_errors(&self) -> bool {
        self.source_ref.is_none()
    }
}

/// What a dataset HOLDS: its entries, in the order they entered it.
///
/// The counts a dataset reports are read off these entries ([`Self::modeled`]) rather than
/// tracked beside them, so a dataset copied from another reports that dataset's entries and an
/// updated one reports what the update left it holding.
#[derive(Debug, Clone, Default)]
pub struct DatasetContents {
    /// Every entry the dataset holds, in the order it entered. An update of an entry the
    /// dataset already holds keeps that entry's position: it is a statement about the same
    /// image, not a new one.
    pub entries: Vec<DatasetEntry>,
}

impl DatasetContents {
    /// The entries `text` declares: one per non-blank JSON Line, read in the order written.
    ///
    /// The same reading serves a Ground Truth manifest a dataset is created from and the
    /// `Changes` an update carries, both being JSON Lines in the same form. A blank line
    /// declares no entry, so it contributes none — not an erroring one.
    pub fn of_lines(text: &str) -> Self {
        let mut contents = Self::default();
        contents.apply(read_lines(text));
        contents
    }

    /// Add or replace `updates`, each entry matched to the one it is about by its `source-ref`.
    ///
    /// This is the rule `UpdateDatasetEntries` performs: an entry whose `source-ref` matches a
    /// stored entry's replaces it where it stands, so the dataset holds ONE statement per
    /// image and the replaced labels are gone; an entry naming an image the dataset does not
    /// hold is appended. An entry that names no image at all matches nothing — there is
    /// nothing to match it by — so it is appended and counted among the erroring ones.
    pub fn apply(&mut self, updates: Vec<DatasetEntry>) {
        for update in updates {
            let held = update.source_ref.as_deref().and_then(|reference| {
                self.entries
                    .iter_mut()
                    .find(|entry| entry.source_ref.as_deref() == Some(reference))
            });
            match held {
                Some(entry) => *entry = update,
                None => self.entries.push(update),
            }
        }
    }

    /// The same as [`Self::apply`], answered as a new set of contents, so a caller can judge
    /// what the update WOULD leave the dataset holding before it commits to it.
    pub fn applied(&self, updates: Vec<DatasetEntry>) -> Self {
        let mut applied = self.clone();
        applied.apply(updates);
        applied
    }

    /// Every entry of the dataset, counted: `TotalEntries`, "the total number of images in the
    /// dataset".
    pub fn total_entries(&self) -> usize {
        self.entries.len()
    }

    /// Those entries that declare a label attribute: `LabeledEntries`, "the total number of
    /// images in the dataset that have labels".
    pub fn labeled_entries(&self) -> usize {
        self.entries.iter().filter(|entry| entry.labeled).count()
    }

    /// Those entries that state nothing about an image: `ErrorEntries`, "the total number of
    /// entries that contain at least one error".
    pub fn error_entries(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.has_errors())
            .count()
    }

    /// The distinct label names the dataset's entries declare, which is what `TotalLabels`
    /// counts: a name two entries declare is one label of the dataset.
    pub fn labels(&self) -> BTreeSet<String> {
        self.entries
            .iter()
            .flat_map(|entry| entry.labels.iter().cloned())
            .collect()
    }

    /// These contents as the modelled `DatasetStats`: the four counts, each read off the
    /// entries the dataset really holds.
    pub fn modeled(&self) -> DatasetStats {
        DatasetStats {
            labeled_entries: Some(counted(self.labeled_entries())),
            total_entries: Some(counted(self.total_entries())),
            total_labels: Some(counted(self.labels().len())),
            error_entries: Some(counted(self.error_entries())),
        }
    }
}

/// One count as the modelled `UInteger` (`range min 0`) carries it.
fn counted(count: usize) -> i32 {
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// The entries `text` declares, one per non-blank JSON Line; see
/// [`DatasetContents::of_lines`].
pub fn read_lines(text: &str) -> Vec<DatasetEntry> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(DatasetEntry::read)
        .collect()
}

/// The label names ONE entry declares.
///
/// A label attribute's own metadata member is where the name is written: an image-level label
/// states it as [`CLASS_NAME_MEMBER`], and a localization attribute states the names of its
/// classes as the [`CLASS_MAP_MEMBER`] from class id to name. An entry whose metadata declares
/// neither contributes no label — not an invented one.
fn labels_of_entry(entry: &::serde_json::Map<String, Value>) -> BTreeSet<String> {
    let mut labels = BTreeSet::new();
    for (member, value) in entry {
        if member == SOURCE_REF_MEMBER || !member.ends_with(METADATA_SUFFIX) {
            continue;
        }
        let Some(metadata) = value.as_object() else {
            continue;
        };
        if let Some(name) = metadata
            .get(CLASS_NAME_MEMBER)
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
        {
            labels.insert(name.to_string());
        }
        if let Some(classes) = metadata.get(CLASS_MAP_MEMBER).and_then(Value::as_object) {
            labels.extend(
                classes
                    .values()
                    .filter_map(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .map(ToString::to_string),
            );
        }
    }
    labels
}

/// Whether an entry declares a LABEL ATTRIBUTE under `member`: a member that is neither the
/// image reference nor the metadata of another attribute.
fn is_label_attribute(member: &str) -> bool {
    member != SOURCE_REF_MEMBER && !member.ends_with(METADATA_SUFFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the entry table: the JSON Line, the image it is about, whether it is labeled,
    /// the labels it declares and whether it carries an error.
    struct EntryRow {
        case: &'static str,
        line: &'static str,
        source_ref: Option<&'static str>,
        labeled: bool,
        labels: &'static [&'static str],
    }

    /// The forms a Ground Truth JSON Line takes, as the entry documentation describes them:
    /// an image-level label (`class-name`), a localization attribute (`class-map`), an entry
    /// with no label attribute at all, an entry naming no image, and a line that is not JSON.
    fn entry_rows() -> Vec<EntryRow> {
        vec![
            EntryRow {
                case: "an image-level label",
                line: r#"{"source-ref":"s3://pics/one.png","kind":0,"kind-metadata":{"class-name":"cat"}}"#,
                source_ref: Some("s3://pics/one.png"),
                labeled: true,
                labels: &["cat"],
            },
            EntryRow {
                case: "a localization class map",
                line: r#"{"source-ref":"s3://pics/two.png","boxes":{"annotations":[{"class_id":0}]},"boxes-metadata":{"class-map":{"0":"car","1":"van"}}}"#,
                source_ref: Some("s3://pics/two.png"),
                labeled: true,
                labels: &["car", "van"],
            },
            EntryRow {
                case: "an entry with no label attribute",
                line: r#"{"source-ref":"s3://pics/three.png"}"#,
                source_ref: Some("s3://pics/three.png"),
                labeled: false,
                labels: &[],
            },
            EntryRow {
                case: "an entry naming no image",
                line: r#"{"kind":0}"#,
                source_ref: None,
                labeled: false,
                labels: &[],
            },
            EntryRow {
                case: "a line that is not an entry",
                line: "not json at all",
                source_ref: None,
                labeled: false,
                labels: &[],
            },
        ]
    }

    #[test]
    fn an_entry_states_the_image_it_is_about_and_the_labels_it_declares() {
        for row in entry_rows() {
            let case = row.case;
            let entry = DatasetEntry::read(row.line);
            assert_eq!(
                entry.source_ref.as_deref(),
                row.source_ref,
                "case {case:?}: expected the entry to be about {:?}, got {:?}",
                row.source_ref,
                entry.source_ref
            );
            assert_eq!(
                entry.labeled, row.labeled,
                "case {case:?}: expected labeled {}, got {}",
                row.labeled, entry.labeled
            );
            let expected: BTreeSet<String> =
                row.labels.iter().map(ToString::to_string).collect();
            assert_eq!(
                entry.labels, expected,
                "case {case:?}: expected the labels {expected:?}, got {:?}",
                entry.labels
            );
            assert_eq!(
                entry.has_errors(),
                row.source_ref.is_none(),
                "case {case:?}: an entry carries an error exactly when it is about no image, \
                 got {:?}",
                entry
            );
        }
    }

    #[test]
    fn an_update_of_a_held_source_ref_replaces_the_statement_about_that_image() {
        let mut contents = DatasetContents::of_lines(
            "{\"source-ref\":\"s3://pics/one.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"cat\"}}\n\
             {\"source-ref\":\"s3://pics/two.png\"}\n",
        );
        assert_eq!(
            (
                contents.total_entries(),
                contents.labeled_entries(),
                contents.labels().len()
            ),
            (2, 1, 1),
            "the dataset must start from the two entries it was given, got {contents:?}"
        );
        contents.apply(read_lines(
            "{\"source-ref\":\"s3://pics/one.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"dog\"}}\n\
             {\"source-ref\":\"s3://pics/three.png\",\"kind\":0,\"kind-metadata\":{\"class-name\":\"bus\"}}\n",
        ));
        assert_eq!(
            contents.total_entries(),
            3,
            "a replaced entry must not add an image, got {contents:?}"
        );
        assert_eq!(
            contents.labels(),
            ["bus", "dog"].iter().map(ToString::to_string).collect(),
            "the replaced label must be gone from the dataset's labels, got {contents:?}"
        );
        assert_eq!(
            contents.entries[0].source_ref.as_deref(),
            Some("s3://pics/one.png"),
            "a replaced entry keeps its position, got {contents:?}"
        );
    }
}
