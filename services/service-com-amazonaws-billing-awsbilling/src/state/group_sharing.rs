// SPDX-License-Identifier: CC0-1.0

//! The ONE group key an account-group sharing feature is configured by: which
//! features have one, which keys the model enumerates as theirs, and the values
//! such a key takes.
//!
//! The model closes the group-key space of those features from both sides. The
//! write says "For `RI_SHARING` and `CREDIT_SHARING`, you can share benefits by
//! account group. Each rule in a Cost Category is one group. Send exactly one of
//! these group keys with the value `ENABLED`: `open-sharing` - Share across the
//! whole consolidated billing family, with no groups.
//! `costcategory-prioritized/{costCategoryArn}` - Share within each group first,
//! then with the rest of the family. `costcategory-restricted/{costCategoryArn}`
//! - An account in a group shares only with accounts in the same group", and,
//! for `RI_SHARING` alone, "To use a Cost Category that supports the
//! `billing:benefitgroupsharing` resource type, use the
//! `benefitgroup-prioritized/` or `benefitgroup-restricted/` prefix instead".
//! The read says "`GetBillingPreferences` returns the group key that is in
//! effect". Both from `smithy_query(query="doc",
//! shape="UpdateBillingPreferencesRequest", member="billingPreferencesPerKey")`.
//!
//! So these keys are mutually exclusive MODES of one setting — share across the
//! whole family, share inside each group first, or share only inside a group —
//! and at most one of them is ever in effect. A request naming two of them names
//! two contradictory modes at once and is refused; enabling one takes every
//! other one of them out of effect, which is what lets the read report THE group
//! key that is in effect rather than several.
//!
//! Every other key of such a feature is a key the model leaves to the caller
//! (`PreferenceKey`, "Format depends on the feature"), so the rule is scoped to
//! the enumerated keys and touches none of those.

/// `RI_SHARING`, the account-group sharing feature whose group keys may also
/// name a Cost Category of the benefit-group kind (`BILLING_FEATURE_VALUES` in
/// `ops::types`).
pub const RI_SHARING_FEATURE: &str = "RI_SHARING";

/// `CREDIT_SHARING`, the other feature whose sharing is configured by a group
/// key.
pub const CREDIT_SHARING_FEATURE: &str = "CREDIT_SHARING";

/// `ENABLED`, the `PreferenceValue` a group key is sent with to put its mode in
/// effect (`PREFERENCE_VALUE_VALUES` in `ops::types`).
pub const PREFERENCE_ENABLED: &str = "ENABLED";

/// `DISABLED`, the other `PreferenceValue` — the value a group key carries once
/// another mode has superseded it.
pub const PREFERENCE_DISABLED: &str = "DISABLED";

/// Separates the fixed prefix of a group-key form from the value it carries.
const KEY_SEGMENT_SEPARATOR: char = '/';

/// The group keys the model enumerates for every account-group sharing feature,
/// each spelled as the documented FORM: a whole key that carries nothing, or the
/// prefix the Cost Category ARN of the groups follows.
const SHARED_GROUP_KEY_FORMS: &[&str] = &[
    "open-sharing",
    "costcategory-prioritized/{costCategoryArn}",
    "costcategory-restricted/{costCategoryArn}",
];

/// The group keys of [`RI_SHARING_FEATURE`]: those three, plus the two prefixes
/// the model documents for it alone, which name a Cost Category of the other
/// resource type ("use the `benefitgroup-prioritized/` or
/// `benefitgroup-restricted/` prefix instead").
const RI_SHARING_GROUP_KEY_FORMS: &[&str] = &[
    "open-sharing",
    "costcategory-prioritized/{costCategoryArn}",
    "costcategory-restricted/{costCategoryArn}",
    "benefitgroup-prioritized/{costCategoryArn}",
    "benefitgroup-restricted/{costCategoryArn}",
];

/// The group-key forms `feature` has, in the order the model lists them; EMPTY
/// for a feature whose sharing is not configured by a group key, which is every
/// feature the quoted sentences do not name.
pub fn group_key_forms(feature: &str) -> &'static [&'static str] {
    match feature {
        RI_SHARING_FEATURE => RI_SHARING_GROUP_KEY_FORMS,
        CREDIT_SHARING_FEATURE => SHARED_GROUP_KEY_FORMS,
        _ => &[],
    }
}

/// The group-key forms of `feature`, as a refusal lists them.
pub fn group_key_forms_listed(feature: &str) -> String {
    group_key_forms(feature).join(", ")
}

/// The documented form `key` is a group key of `feature` under; `None` for a key
/// that is none of them — a key the model leaves to the caller, or a group key
/// of another feature.
///
/// A form either IS the whole key (`open-sharing`, which carries nothing) or is
/// a prefix the key continues past, so what matches is read off the documented
/// form itself rather than from a second table that could drift from it. What
/// follows such a prefix is a Cost Category ARN, which carries separators of its
/// own, so it is the whole rest of the key and only has to carry something:
/// whether a Cost Category of that ARN exists and supports the resource type the
/// feature needs is not this module's question.
pub fn group_key_form(feature: &str, key: &str) -> Option<&'static str> {
    group_key_forms(feature)
        .iter()
        .copied()
        .find(|form| match form_prefix(form) {
            Some(prefix) => key
                .strip_prefix(prefix)
                .is_some_and(|value| !value.is_empty()),
            None => key == *form,
        })
}

/// The fixed prefix of a group-key form that carries a value — everything up to
/// and including the separator before that value; `None` for a form that is a
/// whole key.
fn form_prefix(form: &str) -> Option<&str> {
    let separator = form.find(KEY_SEGMENT_SEPARATOR)?;
    form.get(..=separator)
}
