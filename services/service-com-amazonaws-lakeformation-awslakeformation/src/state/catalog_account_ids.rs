// SPDX-License-Identifier: CC0-1.0

//! The ACCOUNT a Data Catalog identifier of a RESOURCE has to name.
//!
//! RULE: a Lake Formation resource sits in a Data Catalog, and a Data Catalog is identified by
//! the account that holds it — "The identifier for the Data Catalog. By default, the account
//! ID." (`smithy_query(query="shape",shape="CatalogIdString")`) — so a `Resource` whose
//! catalog identifier is not written as an account id names no Data Catalog: it is invalid
//! input, and the sentence it draws is the service's own fixed wording for it
//! ([`CATALOG_ID_IS_NOT_AN_ACCOUNT_ID`]).
//!
//! WHY the service's own rule rather than the model's: `CatalogIdString` is
//! `@length(min: 1, max: 255)` with
//! `@pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\t]*$`, which admits any text
//! of that size — the twelve digits of an account id among them — so no constraint the model
//! CAN express tells an account id from a value that merely looks like a name. A resource
//! accepted under a catalog identifier that is not an account id would be held, listed and
//! reported under a Data Catalog no account has.
//!
//! WHERE IT IS APPLIED: every catalog identifier of the `Resource` a request names — the same
//! members the size rule weighs ([`super::catalog_id_size`]), i.e. each kind's own `CatalogId`,
//! a data cells filter's `TableCatalogId` and a catalog resource's `Id` — so a grant, a revoke,
//! a permission listing and an access analysis are all held to it
//! ([`super::validate_resource_identifiers`], reached from [`super::validate_resource`]). The
//! `CatalogId` an operation takes of its OWN is not held to it: that member addresses the
//! catalog the call is served from, which is a different reading
//! ([`super::requested_catalog_id`]).
//!
//! ORDER: the SIZE the service admits for an identifier is weighed FIRST, so a value past it
//! draws the sentence naming that limit and only an identifier the service reads at all is
//! asked whether it names an account — which is the order the recorded service answers the two
//! in.
//!
//! A member the request LEFT OUT states no identifier and takes the account-id default the
//! model documents for it, so there is nothing to hold to this rule.

use super::*;

/// What a resource whose Data Catalog identifier is not an account id is refused with.
///
/// Wholly fixed text — no member name, no value and no account is interpolated — which is how
/// the service words this refusal, ungrammatical "must a valid" and all.
pub const CATALOG_ID_IS_NOT_AN_ACCOUNT_ID: &str =
    "CatalogId of the resource must a valid AWS account id.";

/// `Ok(())` when every Data Catalog identifier the `Resource` a request names STATES is an
/// account id, else the refusal above.
///
/// One sentence for all of them: the service's wording names "the resource" rather than the
/// member that carried the value, so a resource carrying several identifiers draws the same
/// sentence whichever of them is not an account id.
pub fn validate_resource_catalog_accounts(resource: &Resource) -> Result<(), String> {
    let stated_not_an_account = super::catalog_id_size::resource_catalog_identifiers(resource)
        .into_iter()
        .filter_map(|(_member, value)| value)
        .any(|stated| !is_account_id(stated));
    if stated_not_an_account {
        return Err(CATALOG_ID_IS_NOT_AN_ACCOUNT_ID.to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        CatalogResource, DataCellsFilterResource, DatabaseResource, LFTagPolicyResource,
    };

    /// A database resource in the Data Catalog `catalog_id` names.
    fn database_in(catalog_id: Option<&str>) -> Resource {
        Resource {
            database: Some(DatabaseResource {
                catalog_id: catalog_id.map(str::to_string),
                name: "warehouse".to_string(),
            }),
            ..Resource::default()
        }
    }

    /// An identifier is admitted exactly when it is written as an account id; the rows differ
    /// along the ways a value can fail to be one.
    #[test]
    fn a_resource_catalog_identifier_has_to_be_an_account_id() {
        let account = ::engine::emulator_account_id().to_string();
        let cases: Vec<(&str, Option<String>, bool)> = vec![
            ("the caller's own account", Some(account.clone()), true),
            (
                "another account's twelve digits",
                Some("210987654321".to_string()),
                true,
            ),
            ("no identifier at all", None, true),
            ("a catalog name", Some("analytics".to_string()), false),
            (
                "a catalog name written under an account",
                Some(format!("{account}:analytics")),
                false,
            ),
            ("eleven digits", Some("12345678901".to_string()), false),
            ("thirteen digits", Some("1234567890123".to_string()), false),
            (
                "twelve characters that are not all digits",
                Some("12345678901a".to_string()),
                false,
            ),
        ];
        for (case, stated, admitted) in cases {
            let answered = validate_resource_catalog_accounts(&database_in(stated.as_deref()));
            assert_eq!(
                answered.is_ok(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {answered:?}"
            );
            if !admitted {
                assert_eq!(
                    answered.unwrap_err(),
                    CATALOG_ID_IS_NOT_AN_ACCOUNT_ID,
                    "case {case:?}: expected the service's own wording"
                );
            }
        }
    }

    /// Every member of a resource that names a Data Catalog is held to the rule, whichever
    /// kind of resource carries it.
    #[test]
    fn every_catalog_identifier_of_a_resource_is_held_to_the_rule() {
        let named = "analytics".to_string();
        let cases: Vec<(&str, Resource)> = vec![
            ("a database", database_in(Some(&named))),
            (
                "the catalog itself",
                Resource {
                    catalog: Some(CatalogResource {
                        id: Some(named.clone()),
                    }),
                    ..Resource::default()
                },
            ),
            (
                "a data cells filter",
                Resource {
                    data_cells_filter: Some(DataCellsFilterResource {
                        table_catalog_id: Some(named.clone()),
                        database_name: Some("warehouse".to_string()),
                        table_name: Some("shipments".to_string()),
                        name: Some("rows".to_string()),
                    }),
                    ..Resource::default()
                },
            ),
            (
                "an LF-Tag policy",
                Resource {
                    lf_tag_policy: Some(LFTagPolicyResource {
                        catalog_id: Some(named.clone()),
                        resource_type: "DATABASE".to_string(),
                        expression: None,
                        expression_name: None,
                    }),
                    ..Resource::default()
                },
            ),
        ];
        for (case, resource) in cases {
            let answered = validate_resource_catalog_accounts(&resource);
            assert_eq!(
                answered,
                Err(CATALOG_ID_IS_NOT_AN_ACCOUNT_ID.to_string()),
                "case {case:?}: expected the refusal for an identifier that is not an account id"
            );
        }
    }
}
