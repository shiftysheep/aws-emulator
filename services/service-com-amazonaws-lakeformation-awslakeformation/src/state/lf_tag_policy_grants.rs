// SPDX-License-Identifier: CC0-1.0

//! Whether the LF-Tag expression an LF-Tag policy names is one a permission can be granted on.
//!
//! RULE: a permission on an LF-Tag policy is a permission on the LF-TAG EXPRESSION that policy
//! carries ("A list of LF-tag conditions that apply to the resource's LF-tag policy" —
//! `smithy_query(query="shape",shape="LFTagPolicyResource")`), so the grant has a resource only
//! where the Data Catalog holds every LF-Tag the expression names: a key the catalog holds no
//! tag under, and a value a tag it does hold does not take, each name an LF-Tag that is not
//! there. A grant naming one is refused with the service's `AccessDeniedException` and the one
//! sentence it words a resource that is not there or not the caller's to grant on
//! ([`LF_TAG_EXPRESSION_NOT_GRANTABLE`]), with nothing recorded — never answered as a grant
//! that was applied.
//!
//! WHERE IT IS APPLIED: the single site that writes a grant into this store
//! ([`super::record_grants`]), so `GrantPermissions` and each entry of
//! `BatchGrantPermissions` are held to it alike — the batch reports the entry in its
//! `Failures` with this error class and this sentence and answers 200, while the single call
//! answers the modelled error itself.
//!
//! WHAT IS NOT CLAIMED, for the reason [`super::missing_grant_entity`] gives — a refusal has to
//! be grounded in what a store SAYS:
//!
//! * a Data Catalog this emulator holds none of (an id naming another account's estate) says
//!   nothing about the LF-Tags in it, so no grant on one is refused. Glue's own
//!   [`glue_state::is_known_catalog`] is that predicate, the same one the Data Catalog
//!   entities are resolved through;
//! * an LF-Tag policy that names a stored expression by `ExpressionName` rather than carrying
//!   one: this emulator keeps no store of named LF-Tag expressions (`CreateLFTagExpression` is
//!   not implemented), so nothing is known about what such a name holds.

use super::*;

/// What a grant on an LF-Tag policy the Data Catalog cannot resolve is refused with.
///
/// Wholly fixed text: the service names neither the tag nor the policy, because the one
/// sentence covers both halves of what it will not say apart — a resource that is not there and
/// a resource the caller may not grant on.
pub const LF_TAG_EXPRESSION_NOT_GRANTABLE: &str =
    "Resource does not exist or requester is not authorized to access requested permissions.";

/// Why a grant on `resource` cannot be applied, or `None` when nothing about its LF-Tag policy
/// says it cannot.
///
/// `resource` is the resource as the service HOLDS it ([`super::normalize_resource`]), so its
/// catalog identifier is already resolved; `store` is this service's own, which is where the
/// LF-Tags of the account's Data Catalog live.
pub fn ungrantable_lf_tag_expression(
    store: &ComAmazonawsLakeformationAwslakeformationState,
    resource: &Resource,
) -> Option<GrantRefusal> {
    let policy = resource.lf_tag_policy.as_ref()?;
    let catalog_id = resolve_catalog_id(policy.catalog_id.as_deref());
    // Another account's Data Catalog answers nothing about the LF-Tags it holds.
    if !glue_state::is_known_catalog(&catalog_id) {
        return None;
    }
    let holds_every_tag = policy
        .expression
        .as_deref()
        .unwrap_or_default()
        .iter()
        .all(|named| match store.lf_tag_values(&catalog_id, &named.tag_key) {
            // The tag the key names, which holds the values it may take: the expression may
            // only name values that tag takes.
            Some(values) => named
                .tag_values
                .iter()
                .all(|value| values.iter().any(|held| held == value)),
            // The catalog holds no tag under that key at all.
            None => false,
        });
    (!holds_every_tag)
        .then(|| GrantRefusal::access_denied(LF_TAG_EXPRESSION_NOT_GRANTABLE.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{LFTag, LFTagPolicyResource};

    /// The LF-Tag policy resource whose expression names `expression`, in the catalog
    /// `catalog_id`.
    fn policy_on(catalog_id: &str, expression: &[(&str, &[&str])]) -> Resource {
        Resource {
            lf_tag_policy: Some(LFTagPolicyResource {
                catalog_id: Some(catalog_id.to_string()),
                resource_type: "DATABASE".to_string(),
                expression: Some(
                    expression
                        .iter()
                        .map(|(key, values)| LFTag {
                            tag_key: (*key).to_string(),
                            tag_values: values.iter().map(|value| (*value).to_string()).collect(),
                        })
                        .collect(),
                ),
                expression_name: None,
            }),
            ..Resource::default()
        }
    }

    /// A store whose account catalog holds the LF-tag `env` with two values.
    fn store_holding_env() -> ComAmazonawsLakeformationAwslakeformationState {
        let mut store = ComAmazonawsLakeformationAwslakeformationState::default();
        store.lf_tags.entry(account()).or_default().insert(
            "env".to_string(),
            LfTag {
                catalog_id: account(),
                tag_key: "env".to_string(),
                tag_values: vec!["dev".to_string(), "prod".to_string()],
            },
        );
        store
    }

    /// The Data Catalog this emulator holds.
    fn account() -> String {
        ::engine::emulator_account_id().to_string()
    }

    /// The expression is resolved against the LF-Tags the catalog holds: every key and every
    /// value it names has to be one of them.
    #[test]
    fn an_expression_naming_an_lf_tag_the_catalog_does_not_hold_cannot_be_granted_on() {
        let store = store_holding_env();
        let account = account();
        let cases: Vec<(&str, Resource, bool)> = vec![
            (
                "a key and a value the catalog holds",
                policy_on(&account, &[("env", &["prod"])]),
                true,
            ),
            (
                "every value the tag takes",
                policy_on(&account, &[("env", &["dev", "prod"])]),
                true,
            ),
            (
                "a key the catalog holds no tag under",
                policy_on(&account, &[("team", &["eng"])]),
                false,
            ),
            (
                "a value the tag does not take",
                policy_on(&account, &[("env", &["staging"])]),
                false,
            ),
            (
                "one condition of two naming a tag that is not there",
                policy_on(&account, &[("env", &["prod"]), ("team", &["eng"])]),
                false,
            ),
            (
                "a Data Catalog this emulator holds none of",
                policy_on("210987654321", &[("team", &["eng"])]),
                true,
            ),
        ];
        for (case, resource, grantable) in cases {
            let answered = ungrantable_lf_tag_expression(&store, &resource);
            assert_eq!(
                answered.is_none(),
                grantable,
                "case {case:?}: expected grantable={grantable}, got {answered:?}"
            );
            if let Some(refusal) = answered {
                assert_eq!(
                    (refusal.error_code(), refusal.message()),
                    ("AccessDeniedException", LF_TAG_EXPRESSION_NOT_GRANTABLE),
                    "case {case:?}: expected the service's own class and wording"
                );
            }
        }
    }

    /// A resource that is not an LF-Tag policy names no LF-Tag expression, so this rule says
    /// nothing about it.
    #[test]
    fn a_resource_that_is_no_lf_tag_policy_is_not_held_to_the_rule() {
        let store = store_holding_env();
        let database = Resource {
            database: Some(crate::ops::types::DatabaseResource {
                catalog_id: Some(account()),
                name: "warehouse".to_string(),
            }),
            ..Resource::default()
        };
        assert!(
            ungrantable_lf_tag_expression(&store, &database).is_none(),
            "a database resource carries no LF-Tag expression to resolve"
        );
    }
}
