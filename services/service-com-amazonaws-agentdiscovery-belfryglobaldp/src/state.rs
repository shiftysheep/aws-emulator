// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-agentdiscovery-belfryglobaldp service.
//!
//! This service binds ONE operation, `SearchPublicRecords`, and it is `@readonly`: the
//! model declares no operation that publishes a public record, so the index a search
//! reports is the authoritative and crawler index the service's own ingest paths stand
//! up ([`ComAmazonawsAgentdiscoveryBelfryglobaldpState::stand_up_index`], over the
//! entries in [`public_index`]) and write through
//! [`ComAmazonawsAgentdiscoveryBelfryglobaldpState::insert_record`] — and read, never
//! written, by the handler.

mod public_index;

use crate::ops::types::{Identifier, InternalServerException, PublicRecord, ValidationException};

use ::service_common::page_tokens::PageTokenKey;

/// Per-service state for com-amazonaws-agentdiscovery-belfryglobaldp. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsAgentdiscoveryBelfryglobaldpState {
    /// The public record index, in the order it was published: the stable order a
    /// search pages over, so two pages of one result set neither repeat nor skip a
    /// record.
    records: Vec<PublicRecord>,
    /// The secret this store's pagination tokens are authenticated under, so a
    /// position no search offered cannot be named by a value a caller assembled.
    page_token_key: PageTokenKey,
}

impl ComAmazonawsAgentdiscoveryBelfryglobaldpState {
    /// Publish the authoritative and crawler index into this store, which is what the
    /// service's own ingest paths do before the surface serves its first search: the
    /// model binds no operation a caller publishes a record through, so a store nothing
    /// has published into would otherwise report an empty directory for every search.
    ///
    /// Ingest, not a read: it is called where the service is built over the engine, so
    /// the index a search reports is already standing whenever a request arrives, and no
    /// request changes it.
    ///
    /// A store that already holds records was written by an ingest path and is left
    /// exactly as that path wrote it — standing the published index up over it would
    /// undo an update or re-date a record — so building the service a second time over
    /// one engine neither duplicates an entry nor overwrites one.
    pub fn stand_up_index(&mut self) {
        if !self.records.is_empty() {
            return;
        }
        for record in public_index::published_records() {
            self.insert_record(record);
        }
    }

    /// Publish `record` into the index, replacing the record its `identifier` already
    /// names and keeping that record's position.
    ///
    /// An identifier is what a public record is known by — the union carries either the
    /// domain it is published under or its URI — so re-publishing one updates the record
    /// rather than listing it twice; a record nothing names yet is appended, which is
    /// what makes the index's order the order it was published in.
    ///
    /// Whether an identifier already names a held record is decided by
    /// [`identifies_same_record`], the comparison the identifier's own member documents,
    /// so a record re-published under another spelling of the identity it is already
    /// held by updates that record instead of being listed beside it.
    pub fn insert_record(&mut self, record: PublicRecord) {
        match self
            .records
            .iter_mut()
            .find(|held| identifies_same_record(&held.identifier, &record.identifier))
        {
            Some(held) => *held = record,
            None => self.records.push(record),
        }
    }

    /// The index, in publication order.
    pub fn records(&self) -> &[PublicRecord] {
        &self.records
    }

    /// The key this store's pagination tokens are minted and verified under.
    pub fn page_token_key(&self) -> PageTokenKey {
        self.page_token_key
    }
}

/// The string an `Identifier` carries, whichever member of the union it is: a public
/// record is identified by its domain or by its URI, and both are compared, prefixed
/// and reported as the text they are.
pub fn identifier_value(identifier: &Identifier) -> &str {
    match identifier {
        Identifier::Domain(domain) => domain.as_str(),
        Identifier::Uri(uri) => uri.as_str(),
    }
}

/// Whether `left` and `right` name the one domain.
///
/// A `DomainName` is "FQDN per RFC-1035/1123, case-insensitive, at least two labels", so
/// two spellings differing only in ASCII case name the same domain; a domain name's labels
/// are letters, digits and hyphens, so folding ASCII folds the whole name.
///
/// The one comparison this crate applies to a domain wherever it compares one — the index's
/// own record identity and a search condition on a domain-valued field both decide through
/// it — so a domain is never held under one comparison and searched under another.
pub fn same_domain_name(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

/// Whether two identifiers name the same public record.
///
/// `Identifier` is a discriminated union — "exactly one member is set" — so an identity is
/// the member that is set together with the value it carries, compared the way that
/// member's own modelled type documents rather than byte for byte: a domain member is a
/// `DomainName`, so it is compared through [`same_domain_name`], while a URI member carries
/// no such rule and names a record as the text it is. Two identifiers setting different
/// members name different records, whatever text they carry.
pub fn identifies_same_record(left: &Identifier, right: &Identifier) -> bool {
    match (left, right) {
        (Identifier::Domain(left), Identifier::Domain(right)) => same_domain_name(left, right),
        (Identifier::Uri(left), Identifier::Uri(right)) => left == right,
        (Identifier::Domain(_), Identifier::Uri(_))
        | (Identifier::Uri(_), Identifier::Domain(_)) => false,
    }
}

/// `ArdErrorCode$INVALID_ARGUMENT`, which the model makes the code of a refused
/// request on this surface. One of the model's own `ARD_ERROR_CODE_VALUES`.
pub const ERROR_CODE_INVALID_ARGUMENT: &str = "INVALID_ARGUMENT";

/// `ArdErrorCode$INTERNAL_ERROR`, the code of a failure of the service itself. One of
/// the model's own `ARD_ERROR_CODE_VALUES`.
pub const ERROR_CODE_INTERNAL_ERROR: &str = "INTERNAL_ERROR";

/// The modelled `ValidationException` for a request this service refuses, carrying the
/// `errorCode` the ARD surface makes required of every error body.
///
/// Shared, so one refusal is worded one way however many places can raise it; each
/// operation lifts it into its own error channel with `.into()`.
pub fn invalid_argument(message: impl Into<String>) -> ValidationException {
    ValidationException {
        message: Some(message.into()),
        error_code: Some(ERROR_CODE_INVALID_ARGUMENT.to_string()),
    }
}

/// The modelled `InternalServerException` for an engine carrying no store for this
/// service: a defect in how the emulator was assembled, which is exactly what the
/// model documents this error for.
pub fn store_unavailable() -> InternalServerException {
    InternalServerException {
        message: Some(
            "The request could not be completed: this service's record index is unavailable."
                .to_string(),
        ),
        error_code: Some(ERROR_CODE_INTERNAL_ERROR.to_string()),
    }
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsAgentdiscoveryBelfryglobaldpState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsAgentdiscoveryBelfryglobaldpState>)
}
