// SPDX-License-Identifier: CC0-1.0

//! The DOMAIN VERIFICATION: what one holds, the CHALLENGE its owner is asked to publish, and
//! the status a read of it derives.
//!
//! "Starts the domain verification process for a custom domain name"
//! (`StartDomainVerification`'s own documentation), so a verification is a RESOURCE of this
//! service — it has an id, an ARN, tags and an instant — and lives in the one store beside the
//! services whose custom domain names it proves ownership of. Every operation that reports one
//! reads it from here, and the challenge it reports is the one its start issued, stored once
//! and never rebuilt, so two reads of one verification ask its owner for the same record.
//!
//! The challenge itself is the TXT RECORD the domain's owner publishes in that domain's own
//! zone ([`DomainVerification::txt_method_config`]): a name under the domain and a value this
//! service drew for this one verification.
//!
//! WHAT MOVES THE STATUS: the real service reads that record out of the domain's public zone
//! and only then calls the domain verified. Nothing inside this emulator can read it — the
//! zone belongs to the domain's owner, out in the public DNS this process makes no query to —
//! so a verification this store holds reports the `PENDING` its start answered with for as
//! long as it stands, and `lastVerifiedTime` stays absent: `VERIFIED` would claim a record
//! nothing read. No clock owes the transition either, because the real service does not make
//! it on its own: it makes it when the owner publishes the record.

use std::collections::HashMap;
use std::time::SystemTime;

use crate::ops::types::ResourceNotFoundException;

use super::{
    id_from_identifier, name_key, ComAmazonawsVpclatticeMercurycontrolplaneState, ResourceKind,
};

/// The ARN resource kind of a domain verification: `.../domainverification/dv-…`
/// (`DomainVerificationArn`'s modelled pattern).
pub const KIND_DOMAIN_VERIFICATION: &str = "domainverification";

/// The id prefix of a domain verification (`^dv-[a-fA-F0-9]{17}$`).
pub const PREFIX_DOMAIN_VERIFICATION: &str = "dv-";

/// The `VerificationStatus` a verification carries while the record its owner was asked to
/// publish has not been read (`smithy_query(query="shape",shape="VerificationStatus")`).
pub const VERIFICATION_STATUS_PENDING: &str = "PENDING";

/// The `VerificationStatus` of a domain whose record HAS been read: the status a
/// verification reaches only once this service has seen the challenge published, which is
/// what [`DomainVerification::verified_at`] records.
pub const VERIFICATION_STATUS_VERIFIED: &str = "VERIFIED";

/// How many domain verifications this emulator will hold for the account.
///
/// The real service caps them with a service quota and `StartDomainVerification` models
/// `ServiceQuotaExceededException` (HTTP 402) for exceeding one. The number here is NOT a
/// fidelity claim about the published quota (which is smaller and adjustable): it is the
/// emulator's own ceiling, set generously so no realistic workflow meets it, so that a caller
/// looping on starts cannot grow this process's memory without bound.
pub const MAX_DOMAIN_VERIFICATIONS: usize = 1_000;

/// The quota a start past that ceiling names, in the form this service's other quota
/// refusals name theirs (`<resource>s-per-account`).
pub const DOMAIN_VERIFICATION_QUOTA_CODE: &str = "domain-verifications-per-account";

/// The name an error MESSAGE of this service calls a domain verification by on the path that
/// DELETES one.
///
/// SOURCE: recorded AWS behaviour. This service words a not-found refusal per the PATH that
/// raises it: a READ of a verification the account does not hold is refused over
/// `DomainVerification` in the construction every other kind of this service follows
/// ([`ResourceKind::not_found_message`]), while the DELETE of one is refused over
/// `CustomDomainVerification` — the custom domain name the verification proves ownership of —
/// in a sentence of its own ([`domain_verification_delete_not_found`]).
pub const DOMAIN_VERIFICATION_DELETE_MESSAGE_NAME: &str = "CustomDomainVerification";

/// AWS's `ResourceNotFoundException` for a DELETE whose identifier names no stored domain
/// verification: `"CustomDomainVerification <identifier> not found"`.
///
/// SOURCE: recorded AWS behaviour. The fixed text is `CustomDomainVerification ` …
/// ` not found`, with no closing period, so it is built here rather than through the
/// construction the reads of this service follow. The variable part is the identifier the
/// CALLER submitted, in whichever modelled form it sent, so the message names back the thing
/// the request named and is reportable even when nothing resolved.
pub fn domain_verification_delete_not_found(identifier: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!("{DOMAIN_VERIFICATION_DELETE_MESSAGE_NAME} {identifier} not found"),
        resource_id: identifier.to_string(),
        resource_type: ResourceKind::DomainVerification.wire_type().to_string(),
    }
}

/// The label the TXT record of a verification is published under, prefixed onto the domain
/// being verified.
///
/// CHOSEN, not modelled: `TxtMethodConfig$name` is an unconstrained `String` documented only
/// as "The name of the TXT record that must be created for domain verification"
/// (`smithy_query(query="shape",shape="TxtMethodConfig")`), so the model pins no label. It is
/// one fixed label beginning with the underscore an underscored service label carries, so the
/// name is a name UNDER the domain the caller asked to verify and never a host of it.
pub const TXT_CHALLENGE_LABEL: &str = "_vpc-lattice-domain-verification";

/// How many characters the challenge value carries: 32 of the lowercase hex alphabet, which
/// is the 128-bit draw [`super::fresh_entropy`] hands out rendered in full.
///
/// `TxtMethodConfig$value` is an unconstrained `String` as well, so the length is this
/// service's own: long enough that no two verifications of one run are told to publish one
/// value, and short enough to sit in one TXT character-string.
const CHALLENGE_VALUE_LEN: usize = 32;

/// One domain verification of the account.
///
/// Every member a read reports is stored: the identity this service minted, the domain name
/// the start asked about, the challenge issued for it, the tags the start carried and the
/// instant of this service's clock. The status is NOT stored — it is derived from
/// [`Self::verified_at`] ([`Self::status`]), so no path can leave a stored status disagreeing
/// with whether the challenge was ever read.
#[derive(Debug, Clone)]
pub struct DomainVerification {
    pub id: String,
    pub arn: String,
    /// `domainName` as the start stated it, so a read reports the domain the caller named;
    /// the name is COMPARED folded ([`folded_domain_name`]), not stored folded.
    pub domain_name: String,
    /// The name of the TXT record the domain's owner publishes, built once from the domain
    /// name and [`TXT_CHALLENGE_LABEL`].
    pub txt_record_name: String,
    /// The value that record carries: drawn for this one verification and kept, so every
    /// read asks its owner to publish the same value.
    pub txt_record_value: String,
    pub tags: HashMap<String, String>,
    pub created_at: SystemTime,
    /// `lastVerifiedTime`: the instant this service last READ the challenge published for
    /// this domain, and `None` for a verification whose challenge has not been read — which
    /// is every verification this emulator holds (see the module docs).
    pub verified_at: Option<SystemTime>,
    /// Creation order, so a listing pages deterministically. See [`super::encode_cursor`].
    pub sequence: u64,
}

impl DomainVerification {
    /// `VerificationStatus` for this record: `VERIFIED` once the challenge has been read,
    /// `PENDING` until then. A pure function of stored state, so reading it changes nothing a
    /// later caller sees.
    pub fn status(&self) -> &'static str {
        if self.verified_at.is_some() {
            VERIFICATION_STATUS_VERIFIED
        } else {
            VERIFICATION_STATUS_PENDING
        }
    }

    /// The `txtMethodConfig` a response reports for this verification: the stored record name
    /// and the stored value.
    ///
    /// Built here rather than in each handler, so the start that issues the challenge and
    /// every later read of it report the same two values.
    pub fn txt_method_config(&self) -> crate::ops::types::TxtMethodConfig {
        crate::ops::types::TxtMethodConfig {
            name: self.txt_record_name.clone(),
            value: self.txt_record_value.clone(),
        }
    }
}

/// `domain_name` as domain names are COMPARED: without the trailing dot that spells the root
/// explicitly, and case-folded — a DNS name is compared without regard to case (RFC 4343).
///
/// Two spellings of one domain name therefore name one verification, which is what keeps a
/// second start for a domain the account already verifies from storing a second record.
pub fn folded_domain_name(domain_name: &str) -> String {
    let named = domain_name.trim();
    named
        .strip_suffix('.')
        .unwrap_or(named)
        .to_ascii_lowercase()
}

/// The [`ComAmazonawsVpclatticeMercurycontrolplaneState::name_index`] key of a domain
/// verification: one entry per verified domain name of the account, so the uniqueness of the
/// domain is read out of the same index every other account-unique name of this service is.
pub fn domain_verification_key(domain_name: &str) -> String {
    name_key(KIND_DOMAIN_VERIFICATION, &folded_domain_name(domain_name))
}

/// The TXT record name a verification of `domain_name` asks its owner to publish:
/// [`TXT_CHALLENGE_LABEL`] under the domain itself, folded the way a name is compared.
pub fn txt_record_name(domain_name: &str) -> String {
    format!("{TXT_CHALLENGE_LABEL}.{}", folded_domain_name(domain_name))
}

/// A fresh challenge value: [`CHALLENGE_VALUE_LEN`] characters of the lowercase hex alphabet,
/// drawn from the same entropy every minted identifier of this service is drawn from
/// ([`super::fresh_entropy`]) and carrying nothing the caller sent.
///
/// A proof-of-control challenge is a value this service handed to the owner of ONE domain, so
/// no two verifications are ever told to publish the same value. EMULATOR-GRADE: a draw of
/// this process's entropy, not an unforgeable secret.
pub fn mint_challenge_value() -> String {
    super::encode_in(
        super::fresh_entropy(),
        CHALLENGE_VALUE_LEN,
        super::HEX_LOWER,
    )
}

impl ComAmazonawsVpclatticeMercurycontrolplaneState {
    /// The verification `identifier` names, or `None` when this store holds none.
    ///
    /// Both forms `DomainVerificationIdentifier` admits resolve through the shared reader, so
    /// a caller that holds the ARN and one that holds the bare id read the same record.
    pub fn domain_verification(&self, identifier: &str) -> Option<&DomainVerification> {
        let id = id_from_identifier(identifier, PREFIX_DOMAIN_VERIFICATION)?;
        self.domain_verifications.get(&id)
    }

    /// The verification of `domain_name`, if the account already holds one: the domain names
    /// are compared folded ([`folded_domain_name`]).
    pub fn domain_verification_of(&self, domain_name: &str) -> Option<&DomainVerification> {
        let id = self.name_index.get(&domain_verification_key(domain_name))?;
        self.domain_verifications.get(id)
    }

    /// Every verification the account holds, in creation order — the one order a listing
    /// pages by.
    pub fn domain_verifications_in_order(&self) -> Vec<&DomainVerification> {
        let mut held: Vec<&DomainVerification> = self.domain_verifications.values().collect();
        held.sort_by_key(|verification| verification.sequence);
        held
    }

    /// Store `record`, claiming its domain name in the name index, and answer the verification
    /// the account now holds for that domain.
    ///
    /// The ONE insertion path, so a stored verification always has its domain claimed and the
    /// uniqueness of a domain cannot drift from what the store holds: a record whose domain
    /// another verification already claims is NOT stored, and the verification holding the
    /// claim is answered instead, so the two can never both be in the store with one index
    /// entry between them.
    pub fn insert_domain_verification(
        &mut self,
        record: DomainVerification,
    ) -> &DomainVerification {
        let key = domain_verification_key(&record.domain_name);
        let id = match self.name_index.get(&key) {
            Some(claimed) if self.domain_verifications.contains_key(claimed) => claimed.clone(),
            _ => {
                let id = record.id.clone();
                self.name_index.insert(key, id.clone());
                self.domain_verifications.insert(id.clone(), record);
                id
            }
        };
        self.domain_verifications
            .get(&id)
            .expect("the domain verification is stored under this id")
    }

    /// Drop one verification, answering the record that was removed (`None` when none is
    /// stored under `id`).
    ///
    /// The ONE removal path: the domain name it claimed leaves the name index, so a later
    /// start for that domain can verify it again, and no `clientToken` record outlives the
    /// resource it created. The claim is released only while it still names THIS record, so
    /// one verification's delete can never unclaim a domain another one holds.
    pub fn remove_domain_verification(&mut self, id: &str) -> Option<DomainVerification> {
        let removed = self.domain_verifications.remove(id)?;
        let key = domain_verification_key(&removed.domain_name);
        if self.name_index.get(&key) == Some(&removed.id) {
            self.name_index.remove(&key);
        }
        self.idempotency_tokens.forget_resource(&removed.id);
        Some(removed)
    }
}
