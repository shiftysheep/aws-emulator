// SPDX-License-Identifier: CC0-1.0

//! The refusal a call that REMOVES a bucket configuration addressed by an id answers an id that
//! is not one with.
//!
//! A bucket's analytics, metrics, S3 Inventory and S3 Intelligent-Tiering configurations are
//! each addressed by an id the caller states, and what may be an id is one rule for all four
//! ([`crate::state::configuration_id_fault`]): non-empty, spelled in the published character
//! class and inside the published length bound. WHICH half of that rule a DELETE answers against
//! the ID ITSELF is each family's own, which is recorded behaviour — and the halves are the same
//! two everywhere:
//!
//! * a call that states NO id addresses no configuration at all, and one whose id is longer than
//!   the published bound states a value no id may be ([`crate::state::MAX_CONFIGURATION_ID_CHARS`]
//!   is the bound AWS publishes on the id members themselves) — EVERY family refuses each against
//!   the id, [`crate::state::INVALID_CONFIGURATION_ID_CODE`] at HTTP 400, ahead of the lookup: a
//!   permanent fault of the request, not a resource a caller could create its way out of;
//! * an id spelled OUTSIDE the published character class ([`crate::state::CONFIGURATION_ID_PATTERN`])
//!   is refused against the id by the S3 Inventory and S3 Intelligent-Tiering deletes, which judge
//!   the whole of the id rule before they look anything up, and LOOKED UP by the analytics and
//!   metrics deletes, which answer it as the configuration that is not there — the answer a read
//!   of the same id gives ([`SpelledId`] is the two readings, one per family).
//!
//! One reading for every delete of an id-addressed configuration, so no family words the two
//! halves differently from the family beside it. Which refusal a PUT of such a configuration
//! answers is that family's own ([`crate::state::ConfigurationIdFault::code`]): a put states the
//! id a configuration would be RECORDED under, and S3 reports it against the rule that id broke.

/// What a family's DELETE answers an id spelled outside the published character class with — the
/// one half of the id rule the four families do not share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpelledId {
    /// The delete answers the ID ITSELF, as it does for every other value the rule does not
    /// admit: the S3 Inventory and S3 Intelligent-Tiering deletes, each recorded refusing such an
    /// id `InvalidConfigurationId`.
    RefusedAgainstTheId,
    /// The delete LOOKS IT UP like any other id and answers the configuration as the one that is
    /// not there: the analytics and metrics deletes, the analytics one recorded answering
    /// `NoSuchConfiguration` for an id carrying a space.
    LookedUp,
}

/// The refusal a delete addressing the configuration `id` earns, or `None` when `id` is one the
/// lookup can be made with — `spelled` being what the calling family answers an id outside the
/// published character class with ([`SpelledId`]).
///
/// One constructor for the four deletes, so the status, the code and the sentence a caller
/// branches on cannot differ by which configuration family the request was about.
pub fn removal_refusal<E>(id: &str, spelled: SpelledId) -> Option<crate::scaffolded::Scaffolded<E>> {
    match crate::state::configuration_id_fault(id)? {
        crate::state::ConfigurationIdFault::OutsidePattern
            if spelled == SpelledId::LookedUp =>
        {
            None
        }
        crate::state::ConfigurationIdFault::OutsidePattern
        | crate::state::ConfigurationIdFault::Unstated
        | crate::state::ConfigurationIdFault::TooLong => {
            Some(crate::scaffolded::Scaffolded::unmodeled(
                crate::state::INVALID_CONFIGURATION_ID_CODE,
                crate::state::INVALID_CONFIGURATION_ID_STATUS,
                crate::state::INVALID_CONFIGURATION_ID_MESSAGE,
            ))
        }
    }
}
