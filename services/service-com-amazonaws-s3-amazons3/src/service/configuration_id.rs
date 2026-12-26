// SPDX-License-Identifier: CC0-1.0

//! The refusal a call that REMOVES a bucket configuration addressed by an id answers an id that
//! is not one with.
//!
//! A bucket's analytics, metrics, S3 Inventory and S3 Intelligent-Tiering configurations are
//! each addressed by an id the caller states, and what may be an id is one rule for all four
//! ([`crate::state::configuration_id_fault`]): non-empty, spelled in the published character
//! class and inside the published length bound. Which half of that rule a DELETE answers against
//! the ID ITSELF is recorded behaviour, and it is the half a request can be judged by without
//! looking anything up:
//!
//! * a call that states NO id addresses no configuration at all, and one whose id is longer than
//!   the published bound states a value no id may be ([`crate::state::MAX_CONFIGURATION_ID_CHARS`]
//!   is the bound AWS publishes on the id members themselves) — each is refused against the id,
//!   [`crate::state::INVALID_CONFIGURATION_ID_CODE`] at HTTP 400, ahead of the lookup: a
//!   permanent fault of the request, not a resource a caller could create its way out of;
//! * an id INSIDE that bound, however it is spelled, is looked up like any other — a bucket
//!   carrying no configuration under it answers the not-there refusal its family publishes
//!   ([`crate::state::NO_SUCH_CONFIGURATION_CODE`] at 404), which is also what a read of the same
//!   id answers.
//!
//! One reading for every delete of an id-addressed configuration, so the four families cannot
//! drift apart on it. Which refusal a PUT of such a configuration answers is that family's own
//! ([`crate::state::ConfigurationIdFault::code`]): a put states the id a configuration would be
//! RECORDED under, and S3 reports it against the rule that id broke.

/// The refusal a delete addressing the configuration `id` earns, or `None` when `id` is one the
/// lookup can be made with.
///
/// One constructor for the four deletes, so the status, the code and the sentence a caller
/// branches on cannot differ by which configuration family the request was about.
pub fn removal_refusal<E>(id: &str) -> Option<crate::scaffolded::Scaffolded<E>> {
    match crate::state::configuration_id_fault(id)? {
        crate::state::ConfigurationIdFault::OutsidePattern => None,
        crate::state::ConfigurationIdFault::Unstated | crate::state::ConfigurationIdFault::TooLong => {
            Some(crate::scaffolded::Scaffolded::unmodeled(
                crate::state::INVALID_CONFIGURATION_ID_CODE,
                crate::state::INVALID_CONFIGURATION_ID_STATUS,
                crate::state::INVALID_CONFIGURATION_ID_MESSAGE,
            ))
        }
    }
}
