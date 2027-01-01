// SPDX-License-Identifier: CC0-1.0

//! The workflow DEFINITION a create carried, kept so that a run started from that workflow
//! has something to carry out.
//!
//! `CreateWorkflow` / `CreateWorkflowVersion` accept the definition as a ZIP archive
//! (`definitionZip`). The archive's bytes are what the reported `digest` covers
//! ([`super::definition_digest`]); what is kept HERE is its CONTENT — the documents inside
//! it — because a run of the workflow is the performance of one of those documents
//! ([`super::workflow_execution`]), and a workflow whose content was never read is a
//! workflow no run can carry out.
//!
//! The archive is read with the `zip` crate, the maintained reader this workspace already
//! reads caller-supplied archives with: no entry is extracted to a host path, each entry is
//! read through a reader capped by what is LEFT of the budget rather than by the size its
//! header claims, and an archive past any of the three bounds below is one nothing is kept
//! for. Only text entries are kept: a workflow document is source text, and a binary entry
//! is not something any engine reads as one.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

/// The most entries this emulator keeps out of ONE definition archive.
///
/// The EMULATOR's bound on caller-supplied content rather than a published quota: the
/// archive arrives inline on a create, so what one of them can cost this process is bounded
/// here. A workflow definition is a handful of documents.
pub const MAX_DEFINITION_ENTRIES: usize = 64;

/// The most bytes this emulator keeps for ONE entry of a definition archive, for the same
/// reason: a WDL, Nextflow or CWL document is source text.
pub const MAX_DEFINITION_ENTRY_BYTES: usize = 256 * 1024;

/// The most bytes this emulator keeps for a WHOLE definition archive, so neither one large
/// entry nor very many small ones grow this process without a stated ceiling.
///
/// It bounds the ARCHIVE the request carried and the content read out of it alike: the
/// compressed bytes are refused past it ([`definition_bounds_rejection`]) and the entries are
/// read against what is LEFT of it, so a highly compressible archive expands to no more than
/// this however its own headers describe it.
pub const MAX_DEFINITION_BYTES: usize = 1024 * 1024;

/// Why the definition archive a request carries is unacceptable, or `None` when it is within
/// [`MAX_DEFINITION_BYTES`].
///
/// `definitionZip` is a blob the model publishes no length for, so the centralized walk cannot
/// refuse an oversized one and this is where that bound lives — beside the bounds on the other
/// caller-sized members a create carries. The archive's content is held in this process's
/// memory for the life of the record, so an archive past the ceiling is REFUSED rather than
/// accepted and silently kept nothing of.
#[must_use]
pub fn definition_bounds_rejection(definition_zip: Option<&[u8]>) -> Option<String> {
    let length = definition_zip.map_or(0, <[u8]>::len);
    (length > MAX_DEFINITION_BYTES).then(|| {
        format!(
            "definitionZip carries {length} bytes, more than the {MAX_DEFINITION_BYTES} this \
             service accepts"
        )
    })
}

/// What a request that does not settle on ONE definition source is refused with.
///
/// The whole sentence is fixed text for this error class: it names the three members a caller
/// may provide and nothing of the request, so there is no variable part to fill in. The service
/// answers it both for a request that names none of the three and for one that names more than
/// one, because neither settles which definition the resource performs.
pub const DEFINITION_SOURCE_REQUIRED: &str = "A definition source is required. Provide either a \
                                              definition URI, definition ZIP, or definition \
                                              repository, and try again.";

/// How many of the three definition sources a request NAMES.
///
/// `definitionZip`, `definitionUri` and `definitionRepository` are the three ways of naming the
/// definition a workflow, or one of its versions, performs. A `definitionZip` of no bytes and an
/// empty `definitionUri` name no definition, so neither is counted.
#[must_use]
pub fn definition_sources_named(
    definition_zip: Option<&[u8]>,
    definition_uri: Option<&str>,
    definition_repository: Option<&crate::ops::types::DefinitionRepository>,
) -> usize {
    usize::from(definition_zip.is_some_and(|zip| !zip.is_empty()))
        + usize::from(definition_uri.is_some_and(|uri| !uri.is_empty()))
        + usize::from(definition_repository.is_some())
}

/// Why a request names no SINGLE definition to run, or `None` when it names exactly one.
///
/// A workflow version IS the performance of a definition, and it is the performance of ONE: a
/// request naming none of the three sources describes nothing that could ever run, and one
/// naming several describes no single definition either, so neither is stored.
#[must_use]
pub fn definition_source_rejection(
    definition_zip: Option<&[u8]>,
    definition_uri: Option<&str>,
    definition_repository: Option<&crate::ops::types::DefinitionRepository>,
) -> Option<String> {
    let named = definition_sources_named(definition_zip, definition_uri, definition_repository);
    (named != 1).then(|| DEFINITION_SOURCE_REQUIRED.to_string())
}

/// Why a request names SEVERAL definitions where one resource performs one, or `None` when it
/// names at most one.
///
/// The half of the rule above that holds wherever a definition is named at all: the three
/// sources are mutually exclusive, so a request carrying more than one of them leaves it
/// unsettled which definition the resource would be built from, and is refused with that class's
/// own sentence rather than stored as a resource built from whichever source this emulator
/// happened to prefer.
#[must_use]
pub fn several_definition_sources_rejection(
    definition_zip: Option<&[u8]>,
    definition_uri: Option<&str>,
    definition_repository: Option<&crate::ops::types::DefinitionRepository>,
) -> Option<String> {
    let named = definition_sources_named(definition_zip, definition_uri, definition_repository);
    (named > 1).then(|| DEFINITION_SOURCE_REQUIRED.to_string())
}

/// The document name a WDL workflow's entry point carries when the create named no `main`.
///
/// `main`'s own documentation on `CreateWorkflow` calls it "The path of the main definition
/// file for the workflow", and the convention the service's own examples use for a WDL
/// workflow is this name; a create that named one is followed instead.
pub const DEFAULT_WDL_MAIN_DOCUMENT: &str = "main.wdl";

/// The file extension of a WDL document, used to pick the entry point of an archive that
/// carries exactly one such document and whose create named no `main`.
pub const WDL_DOCUMENT_EXTENSION: &str = ".wdl";

/// The documents of one workflow definition archive, keyed by the path the archive named
/// them under.
///
/// Empty for a workflow created from a `definitionUri` or a `definitionRepository` alone:
/// this emulator read no archive for one, so it holds none of its content — exactly as it
/// reports no `digest` for it.
#[derive(Debug, Clone, Default)]
pub struct WorkflowDefinitionArchive {
    /// Entry path -> the text that entry carries.
    pub documents: BTreeMap<String, String>,
}

impl WorkflowDefinitionArchive {
    /// Whether this emulator holds no definition content for the workflow.
    pub fn is_empty(&self) -> bool {
        self.documents.is_empty()
    }

    /// The entry point document: the path it is keyed by and the text it carries.
    ///
    /// The `main` the create named is what is looked for first — spelled as the archive
    /// keys it, or with the `./` prefix a client may have written it with. A workflow that
    /// named none falls back to the conventional [`DEFAULT_WDL_MAIN_DOCUMENT`], and then to
    /// the archive's single WDL document, which is what a one-document archive's entry
    /// point can only be.
    ///
    /// `None` when no entry point can be settled: an archive this emulator kept nothing of,
    /// one whose `main` names an entry it does not carry, and one carrying several documents
    /// with no `main` to choose between them.
    pub fn main_document(&self, main: Option<&str>) -> Option<(&str, &str)> {
        if let Some(named) = main {
            let trimmed = named.trim_start_matches("./");
            return self
                .documents
                .get_key_value(named)
                .or_else(|| self.documents.get_key_value(trimmed))
                .map(|(path, text)| (path.as_str(), text.as_str()));
        }
        if let Some((path, text)) = self.documents.get_key_value(DEFAULT_WDL_MAIN_DOCUMENT) {
            return Some((path.as_str(), text.as_str()));
        }
        let mut wdl = self
            .documents
            .iter()
            .filter(|(path, _)| path.ends_with(WDL_DOCUMENT_EXTENSION));
        match (wdl.next(), wdl.next()) {
            (Some((path, text)), None) => Some((path.as_str(), text.as_str())),
            _ => None,
        }
    }
}

/// The content of the definition archive a create carried, or `None` when it carried none.
///
/// `Some` with an EMPTY archive is a readable archive this emulator kept no document of (one
/// holding only directories, or only binary entries); `None` is a create that carried no
/// `definitionZip` at all, or one whose bytes no zip reader can open or that is past one of
/// the bounds above — none of which is content a run could be carried out from.
pub fn definition_archive(definition_zip: Option<&[u8]>) -> Option<WorkflowDefinitionArchive> {
    let bytes = definition_zip?;
    if bytes.len() > MAX_DEFINITION_BYTES {
        return None;
    }
    let mut archive = ::zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    if archive.len() > MAX_DEFINITION_ENTRIES {
        return None;
    }
    let mut documents = BTreeMap::new();
    let mut kept = 0usize;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).ok()?;
        // An entry whose name is not valid UTF-8 names no document this emulator can key,
        // so the archive it belongs to is one nothing is kept for.
        let name = entry.name().ok()?.to_string();
        if name.ends_with('/') {
            continue;
        }
        // The remaining budget plus one byte: reading MORE than the budget is what says the
        // entry is over it, and the limited reader stops there whatever the entry's header
        // claimed.
        let allowed = MAX_DEFINITION_BYTES
            .saturating_sub(kept)
            .min(MAX_DEFINITION_ENTRY_BYTES);
        let mut content = Vec::new();
        Read::take(&mut entry, allowed as u64 + 1)
            .read_to_end(&mut content)
            .ok()?;
        if content.len() > allowed {
            return None;
        }
        kept += content.len();
        // Only text entries are kept: a definition document is source text.
        if let Ok(text) = String::from_utf8(content) {
            documents.insert(name, text);
        }
    }
    Some(WorkflowDefinitionArchive { documents })
}
