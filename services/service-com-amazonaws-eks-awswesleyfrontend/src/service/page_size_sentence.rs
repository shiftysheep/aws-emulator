// SPDX-License-Identifier: CC0-1.0

//! The refusal the reads that state a page-size contract of their OWN answer a page size
//! outside the range each ACCEPTS with, answered BEFORE the operation it was sent to runs.
//!
//! RULE: Amazon EKS words a page-size refusal per OPERATION, and bounds the page size per
//! operation too — the reads of this API's access entries and access policies and of its
//! EKS Pod Identity associations accept the modelled one to a hundred and state it as
//! `maxResults must be a number between <min> and <max>.`, the listings of the account's
//! clusters and of the resources inside one state `maxResults needs to be between <min> and
//! <max>` for the same defect, the cluster-version calendar accepts a page size of zero as
//! well (answering the whole calendar) and states `MaxResults must be between 0 to 100` for
//! one above the maximum, and the EKS Anywhere subscription listing states the ONE bound the
//! value broke together with the page size the request asked for — so both which range and
//! which sentence a request is held to are facts about the operation it was sent to, not
//! about the member ([`super::parameter_contract::page_size_contract`] owns that division,
//! and [`crate::state`] the sentences themselves).
//!
//! WHERE it is answered: the per-service message seam the validating walk calls
//! ([`crate::service::EmulatedService::override_refusal`]) is handed the violations and no
//! operation identity, so it can state only one of the sentences; the listings whose
//! refusal also carries other members of the payload are worded in the per-operation layer
//! beside this one ([`super::precedence`]). These reads need neither — nothing of the
//! refusal but the sentence changes — so the page size is read off the REQUEST LINE through
//! the shared reader every pre-dispatch layer of this tree reads a query-bound member with
//! ([`::service_common::bound_query_parameter`]), exactly as the sibling layer reads the page
//! token ([`super::page_token_ceiling`]), and no input is deserialized to see it. Reading it
//! there is also what lets the value-bearing sentence name the page size the caller asked
//! for, which the violations the walk raises describe only as the bound it broke.
//!
//! It is answered BEFORE the page token's own ceiling and before the cluster the request is
//! addressed to: `maxResults` travels in the query string (`@httpQuery`), so it is part of
//! the request's own addressing, which this API judges first (see [`super::precedence`] for
//! the order).
//!
//! A value that is no `maxResults` at all is NOT claimed: the member is modelled as an
//! integer, so text the framework's own deserializer cannot read as one keeps the framework's
//! refusal of it rather than being told a range it never named a value in.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{ErasedServiceDefinition, Refused};

/// The error code this service states a refused request parameter in.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// The member a paginated request carries its page size in, as every operation of this API
/// that takes one spells it (`ListAccessEntries$maxResults`, `ListAccessPolicies$maxResults`,
/// …).
const MAX_RESULTS_MEMBER: &str = "maxResults";

/// The page size this request binds to [`MAX_RESULTS_MEMBER`] in its query string, as the
/// modelled integer it is — `None` when it binds none there and when what it binds is not a
/// value the framework's deserializer would read as that integer.
fn bound_page_size(req: &RtRequest) -> Option<i32> {
    let query = ::service_common::request_query(req.uri())?;
    ::service_common::bound_query_parameter(query, MAX_RESULTS_MEMBER)?
        .parse::<i32>()
        .ok()
}

/// The sentence the operation `key` names states for the page size this request asks for, or
/// `None` when that operation states none of its own, when the request binds no page size,
/// and when the page size is inside the range that operation ACCEPTS.
fn refusal_message(key: &str, req: &RtRequest) -> Option<String> {
    let (accepted, wording) = super::parameter_contract::page_size_contract(key)?;
    let asked = i64::from(bound_page_size(req)?);
    (!accepted.contains(&asked)).then(|| wording.sentence(asked))
}

/// The refusal such a request earns, rendered in this service's own envelope, or `None`
/// when this layer has no answer for it.
///
/// It is rendered through the same call the framework's refusal tail makes
/// (`ErasedServiceDefinition::refusal_response` with this service's chosen code and
/// message), so a page size refused here and one the validating walk refuses are
/// indistinguishable on the wire.
pub fn refusal_response(
    definition: &dyn ErasedServiceDefinition,
    key: &str,
    req: &RtRequest,
) -> Option<RtResponse> {
    let message = refusal_message(key, req)?;
    Some(definition.refusal_response(
        ProtocolError::Invalid(Vec::new()),
        Some(Refused {
            code: INVALID_PARAMETER_EXCEPTION.to_string(),
            message,
        }),
        req,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::aws_smithy_types::body::SdkBody;

    use crate::state::{MAX_LIST_MAX_RESULTS, MIN_LIST_MAX_RESULTS};

    /// A `GET <uri>` with no body.
    fn request(uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method("GET").expect("the method must be valid");
        req.set_uri(uri).expect("the uri must be valid");
        req
    }

    /// One row: the case, the operation the request was sent to, the uri it carries, and
    /// the sentence this layer answers it with (`None` for a request it does not claim).
    type Row = (&'static str, &'static str, String, Option<String>);

    /// RULE: only a page size outside the range the served operation ACCEPTS, on one of the
    /// reads that state a contract of their own, is claimed — and the sentence it earns is
    /// that operation's, rendered for the page size it was asked about.
    ///
    /// The rows span what the rule generalises over: which operation took the page size (one
    /// of each wording this API states, and two that state none of their own), which end of
    /// that operation's own range the value lay outside and how far outside it lay, and the
    /// page sizes that are no refusal at all (each accepted bound, no page size, and one that
    /// is no integer).
    #[test]
    fn only_the_reads_that_state_their_own_sentence_are_claimed() {
        let over = MAX_LIST_MAX_RESULTS + 1;
        let under = MIN_LIST_MAX_RESULTS - 1;
        // (case, the operation, the uri, the sentence this layer answers it with)
        let rows: Vec<Row> = vec![
            (
                "an access-entry read one past the maximum",
                "ListAccessEntries",
                format!("/clusters/a/access-entries?maxResults={over}"),
                Some(crate::state::max_results_number_range_message()),
            ),
            (
                "an access-policy read one below the minimum",
                "ListAccessPolicies",
                format!("/access-policies?maxResults={under}"),
                Some(crate::state::max_results_number_range_message()),
            ),
            (
                "a pod identity read at a negative page size",
                "ListPodIdentityAssociations",
                format!("/clusters/a/pod-identity-associations?maxResults={}", -over),
                Some(crate::state::max_results_number_range_message()),
            ),
            (
                "an associated-policy read past the maximum, after another member",
                "ListAssociatedAccessPolicies",
                format!("/clusters/a/access-entries/p/access-policies?nextToken=t&maxResults={over}"),
                Some(crate::state::max_results_number_range_message()),
            ),
            (
                "the EKS Anywhere subscription listing one past the maximum",
                "ListEksAnywhereSubscriptions",
                format!("/eks-anywhere-subscriptions?maxResults={over}"),
                Some(crate::state::max_results_above_maximum_message(over)),
            ),
            (
                "the EKS Anywhere subscription listing far past the maximum",
                "ListEksAnywhereSubscriptions",
                format!("/eks-anywhere-subscriptions?maxResults={}", 10 * over),
                Some(crate::state::max_results_above_maximum_message(10 * over)),
            ),
            (
                "the EKS Anywhere subscription listing one below the minimum",
                "ListEksAnywhereSubscriptions",
                format!("/eks-anywhere-subscriptions?maxResults={under}"),
                Some(crate::state::max_results_below_minimum_message(under)),
            ),
            (
                "the EKS Anywhere subscription listing at the maximum it accepts",
                "ListEksAnywhereSubscriptions",
                format!("/eks-anywhere-subscriptions?maxResults={MAX_LIST_MAX_RESULTS}"),
                None,
            ),
            (
                "the same read at the published maximum",
                "ListAccessEntries",
                format!("/clusters/a/access-entries?maxResults={MAX_LIST_MAX_RESULTS}"),
                None,
            ),
            (
                "the same read at the published minimum",
                "ListAccessEntries",
                format!("/clusters/a/access-entries?maxResults={MIN_LIST_MAX_RESULTS}"),
                None,
            ),
            (
                "the same read binding no page size at all",
                "ListAccessEntries",
                "/clusters/a/access-entries".to_string(),
                None,
            ),
            (
                "the same read binding a page size that is no integer",
                "ListAccessEntries",
                "/clusters/a/access-entries?maxResults=many".to_string(),
                None,
            ),
            (
                "the cluster-version calendar past its maximum",
                "DescribeClusterVersions",
                format!("/cluster-versions?maxResults={over}"),
                Some(crate::state::cluster_versions_max_results_message()),
            ),
            (
                // The low end that calendar ACCEPTS, which is below the modelled minimum:
                // it asks for no page limit rather than for a page of no rows.
                "the cluster-version calendar at the page size that asks for no limit",
                "DescribeClusterVersions",
                format!(
                    "/cluster-versions?maxResults={}",
                    crate::state::MIN_CLUSTER_VERSIONS_MAX_RESULTS
                ),
                None,
            ),
            (
                "the cluster-version calendar below the range it accepts",
                "DescribeClusterVersions",
                format!(
                    "/cluster-versions?maxResults={}",
                    crate::state::MIN_CLUSTER_VERSIONS_MAX_RESULTS - 1
                ),
                Some(crate::state::cluster_versions_max_results_message()),
            ),
            (
                "a listing that states the general sentence, past the same maximum",
                "ListNodegroups",
                format!("/clusters/a/node-groups?maxResults={over}"),
                None,
            ),
            (
                "an operation that pages nothing",
                "DescribeAddonVersions",
                format!("/addons/supported-versions?maxResults={over}"),
                None,
            ),
        ];

        for (case, operation, uri, expected) in rows {
            let answered = refusal_message(operation, &request(&uri));
            assert_eq!(
                answered, expected,
                "case {case:?} ({operation}): expected {expected:?}, got {answered:?}"
            );
        }
    }
}
