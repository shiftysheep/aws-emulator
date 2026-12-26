// SPDX-License-Identifier: CC0-1.0

//! The EVIDENCE a project of a governance environment holds: the document itself, every
//! version of it, and the wording of each refusal an evidence call is answered with.
//!
//! Evidence is addressed by an environment, a PROJECT and an `evidenceId`
//! (`smithy_query(query="operation",operation="GetEvidence")`), so it is held under the
//! project it was added to — one store, read by every evidence operation, so what
//! `PutEvidence` wrote is what a later read reports.
//!
//! An evidence item is a DOCUMENT WITH VERSIONS: "To add a new version of existing evidence,
//! specify `evidenceId`" (`smithy_query(query="doc",shape="PutEvidence")`), and a read may
//! name the version it wants (`GetEvidenceInput$evidenceVersion`), so each version keeps its
//! own content, title, links and timestamp, and the item keeps what the versions share — its
//! id and its purpose, which "every later version keeps"
//! (`smithy_query(query="shape",shape="EvidencePurpose")`).

use std::collections::BTreeMap;

use crate::ops::types::{ControlReference, ControlReferenceDetail};

/// The scheme an evidence ID this service derived from a title carries.
///
/// `PutEvidenceInput$title`: "AWS Assurance derives the evidence ID from the title, in the
/// form `assurance://{sanitized-title}`."
pub const EVIDENCE_ID_PREFIX: &str = "assurance://";

/// The characters a derived evidence ID keeps from the title it is derived from, beside
/// ASCII letters and digits.
///
/// The model's own example derives `assurance://PCI-DSS-user-access-review.pdf` from the
/// title `PCI-DSS user access review.pdf`: letters keep their case, the period of the file
/// extension and the hyphens of the name survive, and the spaces between the words become
/// hyphens. So these are the punctuation characters a title carries into its id, and every
/// run of anything else becomes one hyphen (see [`sanitized_title`]).
pub const EVIDENCE_ID_PUNCTUATION: [char; 3] = ['.', '_', '-'];

/// The status evidence this emulator stored reaches.
///
/// `EvidenceStatus$VALID`: "Upload verified and (for scanned paths) clean — downloadable,
/// assessable, classifiable", which is the status the model's own `GetEvidence` example
/// reports for an uploaded document. It is a terminal status: nothing this emulator runs
/// afterwards moves it.
pub const STATUS_VALID: &str = "VALID";

/// The purpose evidence a request named none for is added under.
///
/// `PutEvidenceInput$purpose`: "If you omit this parameter, a new version keeps the purpose
/// of the existing evidence, and new evidence uses `CONTROL_EVIDENCE`."
pub const PURPOSE_CONTROL_EVIDENCE: &str = "CONTROL_EVIDENCE";

/// The purpose AWS Assurance keeps for the scan results it produces itself.
///
/// `EvidencePurpose$SCAN_EVIDENCE`: "Set by AWS Assurance; cannot be requested", which
/// `PutEvidenceInput$purpose` words as "You can't specify `SCAN_EVIDENCE`".
pub const PURPOSE_SCAN_EVIDENCE: &str = "SCAN_EVIDENCE";

/// The linking mode under which AWS Assurance analyses the document itself.
///
/// `LinkMode$AUTO`: "AWS Assurance analyzes the evidence content and links the controls it
/// is relevant to."
pub const LINK_MODE_AUTO: &str = "AUTO";

/// The linking mode under which the caller names the links.
///
/// `PutEvidenceInput$linkMode`: "If you omit this parameter, the default is `AUTO` for
/// those accounts [in the preview] and `MANUAL` for all other accounts" — and this emulator
/// publishes no preview account, which is why an omitted mode is this one.
pub const LINK_MODE_MANUAL: &str = "MANUAL";

/// The linking mode of evidence that cannot be linked to controls at all.
///
/// `PutEvidenceInput$linkMode`: "Evidence whose `purpose` isn't `CONTROL_EVIDENCE` always
/// has the mode `DISABLED`, which means that it can't be linked to controls."
pub const LINK_MODE_DISABLED: &str = "DISABLED";

/// How a link the CALLER named was created.
///
/// `ControlReferenceDetail$linkSource`: "`MANUAL` – You added the link", which is what a
/// link named in `controlReferences` is.
pub const LINK_SOURCE_MANUAL: &str = "MANUAL";

/// The version number the first version of an evidence item carries, as the model's own
/// `PutEvidence` example reports for a document that was just added.
pub const FIRST_EVIDENCE_VERSION: i32 = 1;

/// How many evidence items one project holds at once, past which `PutEvidence` refuses
/// rather than growing this process's memory for as long as a caller keeps adding.
///
/// An emulator-chosen bound rather than an AWS-published quota, in step with the other
/// bounds this store keeps. It is no larger than what a listing can report about one
/// project at all: `EvidenceSummaryList` is modelled `length ..1000`.
pub const MAX_EVIDENCE_PER_PROJECT: usize = 100;

/// How many versions one evidence item holds at once, past which a further `PutEvidence`
/// against it is refused.
///
/// Also an emulator-chosen bound: each version holds the document it was added with, up to
/// the `EvidenceContent` maximum of 10 MiB, so the number of versions is what this store's
/// size grows with.
pub const MAX_EVIDENCE_VERSIONS: usize = 100;

/// How many bytes of uploaded document content one project retains at once, past which an
/// add that carries content is refused.
///
/// The two counts above bound how many records a project holds, but a record holds a
/// document of up to the modelled 10 MiB — so the bytes themselves are bounded here as well,
/// and a caller uploading large documents in a loop meets a refusal rather than this
/// process's memory limit. An emulator-chosen bound, like the counts: AWS publishes no quota
/// for the storage a project's evidence occupies.
pub const MAX_EVIDENCE_CONTENT_BYTES_PER_PROJECT: usize = 100 * 1024 * 1024;

/// One version of one evidence item: the document as it was added, and what was said about
/// it at the time.
#[derive(Debug, Clone)]
pub struct EvidenceVersion {
    /// This version's number, which a read may address it by
    /// (`GetEvidenceInput$evidenceVersion`).
    pub version: i32,
    /// "The human-readable title of the evidence" (`EvidenceSummary$title`) — the title the
    /// request supplied, or the name of the referenced document when it supplied none.
    pub title: String,
    /// "The optional description of the evidence" (`PutEvidenceInput$description`), absent
    /// when the request carried none.
    pub description: Option<String>,
    /// The file content of a direct upload (`PutEvidenceInput$content`) — absent for
    /// evidence added as a reference, which this service reads nothing through.
    pub content: Option<Vec<u8>>,
    /// "The declared Multipurpose Internet Mail Extensions (MIME) type of the file"
    /// (`PutEvidenceInput$contentMIMEType`), as the request declared it.
    pub content_mime_type: Option<String>,
    /// The digest of [`Self::content`] (`GetEvidenceOutput$checksum`), absent for evidence
    /// that carries no content of its own. See [`content_checksum`].
    pub checksum: Option<String>,
    /// "A link to the document" (`PutEvidenceInput$reference`), absent for a direct upload.
    pub reference: Option<String>,
    /// "The ID of the connection to read `reference` through"
    /// (`PutEvidenceInput$connectionId`), as the request named it. No modelled member of a
    /// read reports it back; it is held because it is the connection the caller chose for
    /// this version and every later one.
    pub connection_id: Option<String>,
    /// "The controls this evidence is linked to" (`EvidenceSummary$linkedControls`).
    pub linked_controls: Vec<ControlReferenceDetail>,
    /// "The auto-linking mode in effect for the evidence" (`EvidenceSummary$linkMode`).
    pub link_mode: String,
    /// "The current status of the evidence item" (`EvidenceSummary$status`).
    pub status: String,
    /// "The principal that supplied this evidence" (`EvidenceSummary$uploadedBy`).
    pub uploaded_by: String,
    /// When this version was added, which is what a read of it reports as the instant the
    /// evidence was last updated.
    pub created_at: ::aws_smithy_types::DateTime,
}

/// One evidence item: what every version of it shares, and the versions themselves.
#[derive(Debug, Clone)]
pub struct StoredEvidence {
    /// "The unique identifier of the evidence item" (`EvidenceSummary$evidenceId`) — the id
    /// the request named, or the one derived from the title (see [`evidence_id_of_title`]).
    pub evidence_id: String,
    /// "What the evidence is for" (`EvidenceSummary$purpose`). Held on the ITEM rather than
    /// on each version because "you set the purpose when you add the evidence, and every
    /// later version keeps it" (`smithy_query(query="shape",shape="EvidencePurpose")`).
    pub purpose: String,
    /// When the evidence was first added (`EvidenceSummary$createdAt`), which no later
    /// version changes.
    pub created_at: ::aws_smithy_types::DateTime,
    /// Every version of this document, keyed by its version number.
    pub versions: BTreeMap<i32, EvidenceVersion>,
}

impl StoredEvidence {
    /// A new evidence item under `evidence_id`, holding no version yet.
    pub fn new(evidence_id: &str, purpose: &str, created_at: ::aws_smithy_types::DateTime) -> Self {
        Self {
            evidence_id: evidence_id.to_string(),
            purpose: purpose.to_string(),
            created_at,
            versions: BTreeMap::new(),
        }
    }

    /// The newest version of this document — the one a read that names no version is served.
    pub fn latest(&self) -> Option<&EvidenceVersion> {
        self.versions.values().next_back()
    }

    /// The version a read addressed: the one it named, or the newest when it named none.
    pub fn version(&self, version: Option<i32>) -> Option<&EvidenceVersion> {
        match version {
            Some(addressed) => self.versions.get(&addressed),
            None => self.latest(),
        }
    }

    /// The number the next version of this document gets: one past the newest it holds, and
    /// [`FIRST_EVIDENCE_VERSION`] for a document that holds none.
    pub fn next_version(&self) -> i32 {
        self.latest()
            .map_or(FIRST_EVIDENCE_VERSION, |newest| {
                newest.version.saturating_add(1)
            })
    }

    /// Whether this document already holds as many versions as it may
    /// ([`MAX_EVIDENCE_VERSIONS`]), past which a further add is refused.
    pub fn versions_are_full(&self) -> bool {
        self.versions.len() >= MAX_EVIDENCE_VERSIONS
    }
}

/// The evidence ID a title derives, in the form `PutEvidenceInput$title` states:
/// [`EVIDENCE_ID_PREFIX`] followed by the sanitized title.
pub fn evidence_id_of_title(title: &str) -> String {
    format!("{EVIDENCE_ID_PREFIX}{}", sanitized_title(title))
}

/// `title` with everything an evidence ID does not carry replaced by a hyphen.
///
/// Each run of characters outside the ASCII letters, the digits and
/// [`EVIDENCE_ID_PUNCTUATION`] becomes ONE hyphen, and a hyphen a run produced at either end
/// is dropped — so the title `PCI-DSS user access review.pdf` derives
/// `PCI-DSS-user-access-review.pdf`, as the model's own `PutEvidence` example reports. A
/// title made only of such characters sanitizes to nothing, which names no document (see
/// [`underivable_title_message`]).
pub fn sanitized_title(title: &str) -> String {
    let mut sanitized = String::with_capacity(title.len());
    let mut dropped = false;
    for character in title.chars() {
        if character.is_ascii_alphanumeric() || EVIDENCE_ID_PUNCTUATION.contains(&character) {
            // A run of dropped characters INSIDE the title is what becomes a hyphen; a run
            // before the first kept character becomes nothing.
            if dropped && !sanitized.is_empty() {
                sanitized.push('-');
            }
            dropped = false;
            sanitized.push(character);
        } else {
            dropped = true;
        }
    }
    sanitized
}

/// The name of the document `reference` links to — the title evidence added as a reference
/// without one carries.
///
/// `PutEvidenceInput$title`: "If you omit it, AWS Assurance uses the name of the referenced
/// document." Every form the member documents addresses the document by a PATH under a host
/// or a bucket — a file in a repository, a document in a site, an object in a bucket — so the
/// document's name is the last segment of that path, with anything a link appends to it (a
/// query string or a fragment) left off. `None` when the link carries no path at all: a
/// scheme and a host name a location, not a document, so there is no name in it to take.
pub fn document_name_of(reference: &str) -> Option<String> {
    let path = reference
        .split(['?', '#'])
        .next()
        .unwrap_or(reference)
        .trim_end_matches('/');
    let located = path.split_once("://").map_or(path, |(_, rest)| rest);
    let (_, name) = located.rsplit_once('/')?;
    (!name.is_empty()).then(|| name.to_string())
}

/// The digest of the evidence content a direct upload carried.
///
/// `GetEvidenceContentOutput$checksum` is a 64-character lowercase hexadecimal value in the
/// model's own example, which is the SHA-256 of the content it serves beside it — so the
/// checksum is a function of the document, computed here rather than taken from the request,
/// and the same content always answers with the same value.
pub fn content_checksum(content: &[u8]) -> String {
    use ::sha2::Digest;
    ::hex::encode(::sha2::Sha256::digest(content))
}

/// The links a request's `controlReferences` make, as a read reports them.
///
/// The caller named them, so each one's source is [`LINK_SOURCE_MANUAL`] whatever the
/// linking mode: `LinkMode$AUTO` is about the links AWS Assurance ADDS from the content, not
/// about the ones the request carried.
pub fn manual_links(references: &[ControlReference]) -> Vec<ControlReferenceDetail> {
    references
        .iter()
        .map(|reference| ControlReferenceDetail {
            framework: reference.framework.clone(),
            framework_version: reference.framework_version.clone(),
            control_id: reference.control_id.clone(),
            link_source: Some(LINK_SOURCE_MANUAL.to_string()),
        })
        .collect()
}

/// The linking mode evidence of `purpose` carries when a request named `requested`.
///
/// `PutEvidenceInput$linkMode`: evidence whose purpose is not `CONTROL_EVIDENCE` "always has
/// the mode `DISABLED`", so the request cannot choose one for it; for control evidence the
/// requested mode stands, and an omitted one is [`LINK_MODE_MANUAL`].
pub fn link_mode_of(purpose: &str, requested: Option<String>) -> String {
    if purpose != PURPOSE_CONTROL_EVIDENCE {
        return LINK_MODE_DISABLED.to_string();
    }
    requested.unwrap_or_else(|| LINK_MODE_MANUAL.to_string())
}

/// How this service states that the evidence a request named does not exist.
///
/// The not-found template this service words every missing resource in: the fixed text
/// naming the kind of resource, then the identifier the request asked for.
pub fn evidence_not_found_message(evidence_id: &str) -> String {
    format!("Evidence not found: {evidence_id}")
}

/// How this service states that the evidence VERSION a read addressed does not exist.
///
/// The same text as [`evidence_not_found_message`], then the fixed text " version " and the
/// version the request asked for, so a caller can tell an id nothing was added under from a
/// version of an id something was.
pub fn evidence_version_not_found_message(evidence_id: &str, version: i32) -> String {
    format!("{} version {version}", evidence_not_found_message(evidence_id))
}

/// How this service states that an add carried both the document and a link to it.
///
/// `PutEvidenceInput$content` states the rule in exactly these words.
pub fn content_and_reference_message() -> String {
    "You can't specify both content and reference.".to_string()
}

/// How this service states that an add carried neither the document nor a link to it.
///
/// `PutEvidence` states the rule in these words: there is no third way to supply the
/// document, so an add that names neither has nothing to store.
pub fn content_or_reference_message() -> String {
    "Provide either the file content in content or a link to the document in reference."
        .to_string()
}

/// How this service states that a direct upload named no title.
///
/// `PutEvidenceInput$title`: "Required when you specify `content`."
pub fn title_required_for_content_message() -> String {
    "title is required when you specify content.".to_string()
}

/// How this service states that a reference it would take the title from names no document.
///
/// `PutEvidenceInput$title`: "If you omit it, AWS Assurance uses the name of the referenced
/// document" — so a reference with no document name at its end leaves the evidence untitled,
/// which the caller resolves by naming a title.
pub fn title_required_for_reference_message() -> String {
    "title is required when the reference names no document.".to_string()
}

/// How this service states that a title derives no evidence ID.
///
/// The ID is the title sanitized ([`sanitized_title`]), so a title holding none of the
/// characters an ID carries derives nothing to name the evidence by. The sentence names the
/// characters a title needs, which is what the caller rewrites it with.
pub fn underivable_title_message() -> String {
    "The title must contain at least one letter, digit, period, underscore or hyphen, which \
     the evidence ID is derived from."
        .to_string()
}

/// How this service states that a purpose is AWS Assurance's to set rather than a caller's.
///
/// `PutEvidenceInput$purpose`: "You can't specify `SCAN_EVIDENCE`", because that purpose
/// belongs to the scan results the service produces during an assessment.
pub fn scan_evidence_purpose_message() -> String {
    format!("You can't specify {PURPOSE_SCAN_EVIDENCE} as the purpose.")
}

/// How this service states that a new version may not be given another purpose.
///
/// `PutEvidenceInput$purpose` states the rule in exactly these words.
pub fn purpose_change_message() -> String {
    "You can't change the purpose in a new version.".to_string()
}

/// How this service states that only control evidence carries control links.
///
/// `PutEvidenceInput$controlReferences` states the rule in exactly these words.
pub fn control_links_purpose_message() -> String {
    format!("You can specify control links only when purpose is {PURPOSE_CONTROL_EVIDENCE}.")
}

/// How this service states that evidence that cannot be linked cannot be analysed either.
///
/// `PutEvidenceInput$linkMode`: evidence whose purpose is not `CONTROL_EVIDENCE` "always has
/// the mode `DISABLED` … You can't specify `AUTO` for that evidence."
pub fn auto_link_mode_message() -> String {
    format!(
        "You can't specify {LINK_MODE_AUTO} for evidence whose purpose isn't \
         {PURPOSE_CONTROL_EVIDENCE}."
    )
}

/// How this service states that a connection is only for a document read through one.
///
/// `PutEvidenceInput$connectionId`: "Use this parameter only with `reference`."
pub fn connection_id_message() -> String {
    "Use connectionId only with reference.".to_string()
}

/// How this service states that a project holds as many evidence items as it may.
///
/// The quota template this service words every bound in: the limit, what it is a limit on,
/// and what to do about it.
pub fn evidence_quota_message(project: &str) -> String {
    format!(
        "The request would exceed the quota of {MAX_EVIDENCE_PER_PROJECT} evidence items for \
         project {project}. Review your quota and request an increase if needed."
    )
}

/// How this service states that an evidence item holds as many versions as it may.
pub fn evidence_version_quota_message(evidence_id: &str) -> String {
    format!(
        "The request would exceed the quota of {MAX_EVIDENCE_VERSIONS} versions for evidence \
         {evidence_id}. Review your quota and request an increase if needed."
    )
}

/// How this service states that a project retains as much document content as it may.
pub fn evidence_content_quota_message(project: &str) -> String {
    format!(
        "The request would exceed the quota of {MAX_EVIDENCE_CONTENT_BYTES_PER_PROJECT} bytes \
         of evidence content for project {project}. Review your quota and request an increase \
         if needed."
    )
}

/// How many bytes of uploaded document content `evidence` retains — what
/// [`MAX_EVIDENCE_CONTENT_BYTES_PER_PROJECT`] bounds.
pub fn stored_content_bytes(evidence: &BTreeMap<String, StoredEvidence>) -> usize {
    evidence
        .values()
        .flat_map(|item| item.versions.values())
        .filter_map(|version| version.content.as_ref().map(Vec::len))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The derivation `PutEvidenceInput$title` documents, over the forms a title takes: the
    /// model's own example is the first row.
    #[test]
    fn an_evidence_id_is_the_prefix_and_the_sanitized_title() {
        for (case, title, expected) in [
            (
                "the title of the model's own example",
                "PCI-DSS user access review.pdf",
                "assurance://PCI-DSS-user-access-review.pdf",
            ),
            (
                "a title that needs no sanitizing",
                "access-review.pdf",
                "assurance://access-review.pdf",
            ),
            (
                "a run of characters an id does not carry",
                "Q3   access // review",
                "assurance://Q3-access-review",
            ),
            (
                "punctuation at both ends",
                " (access review) ",
                "assurance://access-review",
            ),
            (
                "characters outside ASCII",
                "Zugangsprüfung 2026",
                "assurance://Zugangspr-fung-2026",
            ),
        ] {
            let derived = evidence_id_of_title(title);
            assert_eq!(
                derived, expected,
                "case {case:?}: expected {expected:?}, got {derived:?}"
            );
        }
    }

    /// A title holding nothing an id carries derives an empty name, which names no document.
    #[test]
    fn a_title_of_only_dropped_characters_sanitizes_to_nothing() {
        for (case, title) in [
            ("a title of spaces", "   "),
            ("a title of slashes", "///"),
            ("a title of one dropped character", "ü"),
        ] {
            let sanitized = sanitized_title(title);
            assert!(
                sanitized.is_empty(),
                "case {case:?}: expected nothing to be derived, got {sanitized:?}"
            );
        }
    }

    /// The name of a referenced document is the last path segment of the link, whatever form
    /// `PutEvidenceInput$reference` documents it in.
    #[test]
    fn the_title_of_a_reference_is_the_name_of_the_document_it_links_to() {
        for (case, reference, expected) in [
            (
                "an object in Amazon S3",
                "s3://evidence-bucket/reviews/access-review.pdf",
                Some("access-review.pdf"),
            ),
            (
                "a file in GitHub",
                "https://github.com/octo/repo/blob/main/docs/policy.md",
                Some("policy.md"),
            ),
            (
                "a sharing link in SharePoint",
                "https://contoso.sharepoint.com/sites/audit/Shared%20Documents/report.docx?csf=1",
                Some("report.docx"),
            ),
            (
                "a link with a trailing slash",
                "s3://evidence-bucket/reviews/",
                Some("reviews"),
            ),
            (
                "a link that carries no path",
                "https://contoso.sharepoint.com",
                None,
            ),
            ("a bucket with no key", "s3://evidence-bucket", None),
        ] {
            let name = document_name_of(reference);
            assert_eq!(
                name.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {name:?}"
            );
        }
    }

    /// The checksum is the digest of the content, so the same document always answers with
    /// the same value and two documents answer with different ones.
    ///
    /// The pinned pair is the model's own `GetEvidenceContent` example: the content
    /// `JVBERi0xLjQK` (`%PDF-1.4\n`) and the checksum it is served with.
    #[test]
    fn the_checksum_is_a_function_of_the_content() {
        let content = b"%PDF-1.4\n".to_vec();
        let checksum = content_checksum(&content);
        assert_eq!(
            checksum, "e5c62df5dab5c87b6a015ef3d43597074d1eec433b15f51aec63b8582d0e4ab4",
            "case the example document: expected the checksum the model's example reports, \
             got {checksum:?}"
        );
        assert_eq!(
            checksum,
            content_checksum(&content),
            "case the same content twice: expected one digest, got {checksum:?}"
        );
        assert_eq!(
            checksum.len(),
            64,
            "case the digest's form: expected 64 hexadecimal characters, got {checksum:?}"
        );
        assert!(
            checksum
                .chars()
                .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_uppercase()),
            "case the digest's alphabet: expected lowercase hexadecimal, got {checksum:?}"
        );
        let other = content_checksum(b"%PDF-1.5\n");
        assert_ne!(
            checksum, other,
            "case two documents: expected different digests, got {checksum:?} twice"
        );
    }
}
