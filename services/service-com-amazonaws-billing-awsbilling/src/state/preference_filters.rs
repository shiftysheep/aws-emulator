// SPDX-License-Identifier: CC0-1.0

//! Which `BillingFeature` a read of the account's billing preferences may narrow
//! with `filters` at all, and what one value of that filter selects for the
//! feature whose preferences belong to a single credit.
//!
//! The model scopes the filter per FEATURE from both sides. The read says
//! "Filters to narrow results. Specify exactly one filter when supplied. The
//! supported filter name is `PREFERENCE_KEY`, which accepts 1 to 10 values to
//! match preference keys", and the one per-feature sentence it adds is "For
//! `BENEFIT_LEVEL_SHARING`, this filter is required"
//! (`GetBillingPreferencesRequest$filters`). Which keys a feature HAS comes from
//! the write: "For `CREDIT_PREFERENCE_OPTIONS`, all keys must reference the same
//! `creditId`" and "For `BENEFIT_LEVEL_SHARING`, all keys must reference the same
//! Reserved Instance or Savings Plan" name the two features whose keys belong to
//! an individual resource, while "For `RI_SHARING` and `CREDIT_SHARING` … send
//! exactly one of these group keys … `GetBillingPreferences` returns the group
//! key that is in effect" describes ONE setting per feature
//! (`smithy_query(query="doc", shape="UpdateBillingPreferencesRequest",
//! member="billingPreferencesPerKey")`).
//!
//! So `filters` selects among the keys of a feature whose preferences belong to a
//! resource — the credit feature and the benefit feature — and every other
//! feature's preferences are the account's own settings, reported whole. A
//! request that sends filter input for one of those is REFUSED rather than
//! answered with a page the filter never narrowed, which a caller cannot tell
//! from a narrowed one.
//!
//! For the credit feature each value IDENTIFIES the credit whose keys it selects
//! and nothing else: the form is `credit/{creditId}`
//! ([`CREDIT_FILTER_VALUE_FORM`]), the prefix every key of that credit is scoped
//! under, so a value outside it selects nothing the feature could hold and is
//! refused ([`filter_value_off_form`]) — the same relation the benefit feature's
//! filter value has to its keys. The id has to be able to NAME a credit, so one
//! denoting a number no credit id can be is refused too
//! ([`invalid_credit_id`]); whether a credit is actually STORED under it is not
//! asked, because a filter naming an entry the store has not got selects nothing,
//! which is the empty page every other filter of this read answers with.

use super::{
    canonical_credit_id, credit_key_parts, is_benefit_scoped_feature, is_credit_id,
    is_issuable_credit_id, ValidationException, ValidationExceptionField, CREDIT_KEY_PREFIX,
    CREDIT_PREFERENCE_OPTIONS_FEATURE, VALIDATION_REASON_FIELD,
};

/// The request member that carries the filter, as a refusal names it.
const FILTERS_MEMBER: &str = "filters";

/// The whole sentence a read refuses filter input it cannot apply with. Fixed
/// for this error class: it names neither the feature that was asked for nor the
/// values the filter carried.
const FILTER_NOT_ALLOWED_MESSAGE: &str = "Filter input not allowed";

/// Why that refusal was taken, as its `reason` reports it: the request's filter
/// is not a field whose VALUE failed a constraint — the feature it was sent
/// against takes no filter at all.
const FILTERING_UNSUPPORTED_REASON: &str = "Filtering unsupported for this feature";

/// What the `fieldList` entry beside it says about the member it names.
const FILTER_UNSUPPORTED_FIELD_MESSAGE: &str = "unsupported";

/// The fixed first half of the sentence refusing a credit identifier that can
/// name no credit; the identifier the request carried completes it.
const INVALID_CREDIT_ID_PREFIX: &str = "Invalid credit ID: ";

/// The form a value of the credit feature's filter takes: the prefix every key
/// of one credit is scoped under, with that credit's id
/// (`credit/{creditId}/{option}` is the key form the write documents, so
/// `credit/{creditId}` is the credit those keys belong to).
pub const CREDIT_FILTER_VALUE_FORM: &str = "credit/{creditId}";

/// The fixed first half of the sentence refusing a filter value outside that
/// form; the form itself completes it.
const FILTER_VALUE_FORM_PREFIX: &str = "PREFERENCE_KEY filter must match pattern: ";

/// Whether a read of `feature` may narrow its answer with `filters` at all.
///
/// True exactly for the features whose preference keys belong to an individual
/// resource — the credit feature, whose keys reference one `creditId`, and the
/// benefit feature, whose keys reference one Reserved Instance or Savings Plan.
/// Every other feature's preferences are the account's own settings, so there is
/// nothing for a filter to select among (see this module's own documentation).
pub fn feature_supports_filters(feature: &str) -> bool {
    feature == CREDIT_PREFERENCE_OPTIONS_FEATURE || is_benefit_scoped_feature(feature)
}

/// The modelled `ValidationException` payload (HTTP 400) refusing filter input
/// sent against a feature that takes none.
///
/// The `reason` reports the refusal's CLASS rather than naming a member whose
/// value failed: the filter is well-formed, and what the request got wrong is the
/// feature it sent one against. The `fieldList` entry names the member that
/// carried it, so a client iterating it still learns which member to drop.
pub fn filtering_unsupported() -> ValidationException {
    ValidationException {
        message: FILTER_NOT_ALLOWED_MESSAGE.to_string(),
        reason: FILTERING_UNSUPPORTED_REASON.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: FILTERS_MEMBER.to_string(),
            message: FILTER_UNSUPPORTED_FIELD_MESSAGE.to_string(),
        }]),
    }
}

/// The modelled `ValidationException` payload (HTTP 400) refusing a filter value
/// of the credit feature that is outside the form a value of it takes.
///
/// The sentence states the FORM a value has to match rather than the value that
/// did not: what a caller has to change is the shape of what it sent, and the
/// form is the same for every value. Like [`invalid_credit_id`] it carries no
/// `fieldList`.
pub fn filter_value_off_form() -> ValidationException {
    ValidationException {
        message: format!("{FILTER_VALUE_FORM_PREFIX}{CREDIT_FILTER_VALUE_FORM}"),
        reason: VALIDATION_REASON_FIELD.to_string(),
        field_list: None,
    }
}

/// The modelled `ValidationException` payload (HTTP 400) refusing a credit
/// identifier that can name no credit at all.
///
/// The sentence's only variable part is the identifier, stated as the request
/// spelled it so the caller can see which of its values was rejected; it carries
/// no `fieldList`, because what the refusal reports is the identifier rather than
/// a constraint one member's value broke.
pub fn invalid_credit_id(credit_id: &str) -> ValidationException {
    ValidationException {
        message: format!("{INVALID_CREDIT_ID_PREFIX}{credit_id}"),
        reason: VALIDATION_REASON_FIELD.to_string(),
        field_list: None,
    }
}

/// The credit a value of the credit feature's filter selects, in its canonical
/// spelling, or the modelled refusal of a value that selects no credit.
///
/// Two things are asked of a value, both about the value alone:
///
/// * its FORM — it has to be [`CREDIT_FILTER_VALUE_FORM`], the prefix every key
///   of one credit is scoped under, since that is what identifies the credit
///   whose keys the read reports;
/// * the id it carries has to be one a credit ID can BE
///   ([`is_issuable_credit_id`]): the same id travels as a `Long` elsewhere in
///   this service, so a value whose digits denote a larger number names no
///   credit however the ledger grows.
///
/// Whether a credit is STORED under the id is deliberately not asked: a filter
/// value naming an entry the store has not got selects nothing, which this read
/// answers with an empty page, as it does for every other filter.
pub fn selected_credit(value: &str) -> Result<&str, ValidationException> {
    let credit_id = credit_identifier(value).ok_or_else(filter_value_off_form)?;
    if !is_issuable_credit_id(credit_id) {
        return Err(invalid_credit_id(credit_id));
    }
    Ok(canonical_credit_id(credit_id))
}

/// The credit a value IDENTIFIES, for a value in the
/// [`CREDIT_FILTER_VALUE_FORM`] every key of that credit is scoped under; `None`
/// for a value outside that form.
///
/// Exactly two segments, the first of them the key prefix: a value with more
/// names something INSIDE the credit rather than the credit, and the id segment
/// has to be able to name one, so only a modelled `CreditId` ([`is_credit_id`])
/// is read as one.
pub fn credit_identifier(value: &str) -> Option<&str> {
    let mut segments = value.split('/');
    let prefix = segments.next()?;
    let credit_id = segments.next()?;
    if prefix != CREDIT_KEY_PREFIX || !is_credit_id(credit_id) || segments.next().is_some() {
        return None;
    }
    Some(credit_id)
}

/// Whether `key` is a preference key of the credit whose canonical id is
/// `credit_id`.
///
/// A key of a credit is `credit/{creditId}/{option}` ([`credit_key_parts`]), and
/// the id segment denotes a NUMBER, so a key naming that credit in any spelling
/// is one of its keys — the same reading the write of such a key makes.
pub fn key_of_credit(credit_id: &str, key: &str) -> bool {
    credit_key_parts(key)
        .is_some_and(|(named, _)| canonical_credit_id(named) == credit_id)
}
