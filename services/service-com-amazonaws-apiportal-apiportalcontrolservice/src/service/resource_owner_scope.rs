// SPDX-License-Identifier: CC0-1.0

//! The RESOURCE-OWNER SCOPE a read of this control plane may name, and the one answer a
//! request naming a scope its caller is not entitled to earns.
//!
//! # The rule
//!
//! A read of a product or of one of its pages may be addressed at the account that OWNS the
//! resource rather than at the caller's own: the member carrying that account is bound to the
//! query string under [`RESOURCE_OWNER_ACCOUNT_ID`] ("To read a product shared with you by
//! another account, supply `resourceOwnerAccountId`",
//! `smithy_query(query="operation", operation="GetProduct")`). WHO may read an account's
//! resources is decided by the layer in front of the service, before anything behind it reads
//! what the call says: a request naming an owner account the caller is not entitled to read is
//! refused there as a caller the door will not act for — HTTP 401 with the door's own fixed
//! sentence (`::service_common::front_door::UNAUTHORIZED_*`) — rather than answered about the
//! member's own form or about the resource it named.
//!
//! So the scope is authorized AHEAD of member-level validation: a value that is not an account
//! this caller may read earns that refusal whether or not it is twelve digits, and a value that
//! IS this caller's account is held to every requirement the model declares on it, exactly as
//! before.
//!
//! This emulator presents one account ([`crate::state::is_emulator_account`]), so the caller is
//! entitled to that account's resources and to no others; no request of this endpoint can be
//! signed for a second account, and nothing here reads a credential.
//!
//! # Why a seam in front of the request walk
//!
//! The constraint walk that refuses a malformed account id is model-driven and runs inside the
//! framework's own deserialize -> validate -> handle -> serialize sequence
//! (`vendor/smithy-server-runtime/src/operation.rs`), before any handler is reached, so no
//! handler can answer ahead of it. The layer that can is the one in FRONT of that sequence,
//! which this service already has for every modelled operation
//! ([`super::submitted_values::StatedRefusal`]): it reads the request line, which carries the
//! scope, and answers the door's refusal there.
//!
//! The status, the wire code, the member the sentence travels under and the sentence itself are
//! the shared front door's ([`::service_common::front_door`]) and not this crate's, so this
//! endpoint cannot word that verdict differently from another endpoint reached through the same
//! door. This module only says WHICH requests of THIS service name a scope, and which scope its
//! caller is entitled to.

use ::aws_smithy_schema::Schema;

/// The query parameter a read carries the owning account in, as the model binds it
/// (`@httpQuery("resourceOwnerAccountId")` on every operation that declares the member:
/// `smithy_query(query="operation", operation="GetProduct,GetProductPage,GetProductApiPage,ListProductPages,ListProductApiPages")`).
const RESOURCE_OWNER_ACCOUNT_ID: &str = "resourceOwnerAccountId";

/// Whether `input_schema` binds the resource-owner scope to the query string.
///
/// Read off the operation's OWN generated schema rather than from a list of operation names, so
/// an operation that binds the member is covered by the model declaring it and a request
/// carrying that parameter on an operation whose input does not declare it is not a scope at all
/// — the protocol ignores it, and so does this.
#[must_use]
pub(super) fn binds_the_scope(input_schema: &Schema) -> bool {
    input_schema
        .members()
        .iter()
        .filter_map(|member| member.http_query())
        .any(|query| query.value() == RESOURCE_OWNER_ACCOUNT_ID)
}

/// Whether `uri` names a resource-owner scope this caller is not entitled to read.
///
/// The value is read off the REQUEST LINE the way the protocol's own deserializer binds a
/// query member (`::service_common::bound_query_parameter`), so this layer and the
/// deserializer cannot disagree about what the request bound — including a parameter written
/// with no value, which binds the empty account id and is no account this caller may read
/// either.
#[must_use]
pub(super) fn names_another_accounts_scope(uri: &str) -> bool {
    let Some(query) = ::service_common::request_query(uri) else {
        return false;
    };
    ::service_common::bound_query_parameter(query, RESOURCE_OWNER_ACCOUNT_ID)
        .is_some_and(|account_id| !crate::state::is_emulator_account(&account_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a request naming the caller's own account names a scope it is entitled to, and a
    /// request naming any other value — of any form, at any position in the query, on any route
    /// — names one it is not; a request that binds the member at all names no scope.
    #[test]
    fn only_the_callers_own_account_is_a_scope_it_may_read() {
        let own = ::engine::emulator_account_id();
        let cases: Vec<(&str, String, bool)> = vec![
            ("a read naming no owner at all", "/products/p000000001".to_string(), false),
            (
                "a read naming no owner but carrying other parameters",
                "/products/p000000001/productpages?maxResults=10".to_string(),
                false,
            ),
            (
                "a read naming the caller's own account",
                format!("/products/p000000001?resourceOwnerAccountId={own}"),
                false,
            ),
            (
                "a read naming the caller's own account beside another parameter",
                format!("/products/p000000001/apipages?maxResults=1&resourceOwnerAccountId={own}"),
                false,
            ),
            (
                "a read naming another twelve-digit account",
                "/products/p000000001?resourceOwnerAccountId=123456789012".to_string(),
                true,
            ),
            (
                "a read naming an account of too few digits",
                "/products/p000000001?resourceOwnerAccountId=12345678901".to_string(),
                true,
            ),
            (
                "a read naming an account of too many digits",
                "/products/p000000001?resourceOwnerAccountId=1234567890123".to_string(),
                true,
            ),
            (
                "a read naming an account that is not digits at all",
                "/products/p000000001?resourceOwnerAccountId=not-an-account".to_string(),
                true,
            ),
            (
                "a read binding the member with no value",
                "/products/p000000001?resourceOwnerAccountId=".to_string(),
                true,
            ),
            (
                "a read naming another account after another parameter",
                "/products/p000000001/productpages?maxResults=10&resourceOwnerAccountId=123456789012"
                    .to_string(),
                true,
            ),
        ];

        for (case, uri, expected) in &cases {
            let actual = names_another_accounts_scope(uri);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected names_another_accounts_scope == {expected}, got {actual}"
            );
        }
    }

    /// RULE: the operations whose input the model gives the scope member are exactly the ones
    /// this layer authorizes; every other operation of this service binds no such member.
    #[test]
    fn the_scope_is_read_off_the_operations_whose_model_declares_it() {
        let declaring: Vec<(&str, &'static Schema)> = vec![
            ("GetProduct", crate::ops::types::GET_PRODUCT_INPUT_SCHEMA),
            (
                "GetProductPage",
                crate::ops::types::GET_PRODUCT_PAGE_INPUT_SCHEMA,
            ),
            (
                "GetProductApiPage",
                crate::ops::types::GET_PRODUCT_API_PAGE_INPUT_SCHEMA,
            ),
            (
                "ListProductPages",
                crate::ops::types::LIST_PRODUCT_PAGES_INPUT_SCHEMA,
            ),
            (
                "ListProductApiPages",
                crate::ops::types::LIST_PRODUCT_API_PAGES_INPUT_SCHEMA,
            ),
        ];
        for (case, schema) in declaring {
            assert!(
                binds_the_scope(schema),
                "case {case:?}: the model declares resourceOwnerAccountId on this input"
            );
        }

        let declaring_none: Vec<(&str, &'static Schema)> = vec![
            ("ListProducts", crate::ops::types::LIST_PRODUCTS_INPUT_SCHEMA),
            (
                "GetProductSharingPolicy",
                crate::ops::types::GET_PRODUCT_SHARING_POLICY_INPUT_SCHEMA,
            ),
            ("GetManagedApi", crate::ops::types::GET_MANAGED_API_INPUT_SCHEMA),
            (
                "UntagResource",
                crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
            ),
        ];
        for (case, schema) in declaring_none {
            assert!(
                !binds_the_scope(schema),
                "case {case:?}: the model declares no resourceOwnerAccountId on this input"
            );
        }
    }
}
