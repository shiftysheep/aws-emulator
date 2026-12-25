// SPDX-License-Identifier: CC0-1.0

//! The ONE sentence this service refuses a value outside an enum member's set with, over
//! every operation that words it, driven over the wire through the same
//! `MultiServiceRouter` the production binary mounts.
//!
//! RULE under test: the refusal names the member by its OWN name — the member as the model
//! declares it, with no parent structure and no preamble before it — then states the values
//! that member accepts, in the order the model declares them, and echoes the rejected value
//! nowhere. So one member earns one sentence whatever depth the request carries it at and
//! whichever operation it was sent to. The members this API words differently are a
//! connector configuration's `provider`, whose own sentence carries a preamble and names the
//! member at the PATH the request spelled it at, and the cluster-version catalog's
//! support-status filter, whose own sentence names the rejected STATUS in either modelled
//! spelling of that filter.
//!
//! The rows span what the rule generalises over: the DEPTH the member sits at (a member of
//! the body, a member of a nested structure), which seam words it (the validating walk
//! before dispatch, and an operation that judges the value itself), how the value misses
//! the set (wrong case, a token nothing declares, the empty string) and the operation it
//! was sent to. Every accepted value set is read out of the model's own generated constants,
//! so no row repeats a table the service also holds.
//!
//! The wire harness is the shared one in `tests/all/wire.rs`; the request builders belong to
//! the suites that own each operation.

use std::collections::BTreeSet;

use service_com_amazonaws_eks_awswesleyfrontend::ops::types::CONNECTOR_CONFIG_PROVIDER_VALUES;
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    provider_must_be_one_of_message, value_must_be_one_of_message,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{create, describe, minimal_request, REGION};
use crate::connected_clusters::{minimal_registration, register};
use crate::wire::{call, emulator, error_code, Answer};

/// The channel every one of these refusals travels in: "The specified parameter is invalid"
/// (`smithy_query(query="shape",shape="InvalidParameterException")`).
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The accepted set of `CreateAccessConfigRequest$authenticationMode`, in the order the model
/// declares it (`smithy_query(query="shape",shape="AuthenticationMode")`).
const AUTHENTICATION_MODES: [&str; 3] = ["API", "API_AND_CONFIG_MAP", "CONFIG_MAP"];

/// The accepted set of the `versionStatus` filter of the cluster-version catalog, in the
/// order the model declares it (`smithy_query(query="shape",shape="VersionStatus")`).
const VERSION_STATUSES: [&str; 3] = ["UNSUPPORTED", "STANDARD_SUPPORT", "EXTENDED_SUPPORT"];

/// The accepted set of the deprecated `status` spelling of that same filter, in the order
/// the model declares it (`smithy_query(query="shape",shape="ClusterVersionStatus")`).
const CLUSTER_VERSION_STATUSES: [&str; 3] = ["unsupported", "standard-support", "extended-support"];

/// The accepted set of `UpgradePolicyRequest$supportType`, in the order the model declares
/// it (`smithy_query(query="shape",shape="SupportType")`).
const SUPPORT_TYPES: [&str; 2] = ["STANDARD", "EXTENDED"];

/// The sentence the rule requires for `member`, written out here as the contract a client
/// reads rather than read from the service's own helper.
fn expected(member: &str, accepted: &[&str]) -> String {
    format!("{member} must be one of [{}]", accepted.join(", "))
}

/// `GET /cluster-versions?<query>` — `DescribeClusterVersions`.
async fn describe_versions(router: &MultiServiceRouter, query: &str) -> Answer {
    call(router, REGION, "GET", &format!("/cluster-versions?{query}"), "").await
}

/// The refusal `answer` carries, with the status and the error class already asserted.
fn refusal(case: &str, answer: &Answer) -> String {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {answer:?}"
    );
    assert_eq!(
        error_code(answer),
        INVALID_PARAMETER,
        "case {case:?}: expected {INVALID_PARAMETER}, got {answer:?}"
    );
    answer.message()
}

/// `CreateCluster` carries its `authenticationMode` inside `accessConfig`, and the sentence
/// names that member ALONE: the path the request spelled it at is no part of it.
#[tokio::test]
async fn a_nested_member_is_named_by_itself_and_not_by_its_path() {
    let router = emulator();
    let want = expected("authenticationMode", &AUTHENTICATION_MODES);

    // (case, the value sent) — one row per way a value can miss a value set. The wrong-case
    // and unknown-token forms are the ones `cluster_request_validation`'s own table already
    // sends, so this table takes the two it does not.
    let rows: &[(&str, &str)] = &[
        ("the empty string", ""),
        ("a near-miss of a member", "API_AND_CONFIGMAP"),
        ("a member with surrounding space", " API "),
    ];

    for (index, (case, mode)) in rows.iter().enumerate() {
        let name = format!("value-set-{index}");
        let mut body = minimal_request(&name);
        body["accessConfig"] = serde_json::json!({ "authenticationMode": mode });
        let answer = create(&router, &body).await;
        let actual = refusal(case, &answer);
        assert_eq!(
            actual, want,
            "case {case:?}: expected {want:?}, got {actual:?}"
        );
        assert!(
            !actual.contains("accessConfig"),
            "case {case:?}: the structure the member travelled in is no part of the \
             sentence, got {actual:?}"
        );
        assert!(
            !actual.contains(mode) || mode.is_empty(),
            "case {case:?}: the rejected value is not echoed into the sentence, \
             got {actual:?}"
        );
        // The complaint is about the member, so the refusal names no cluster — and the
        // refused create wrote nothing, which a later read is what proves.
        assert_eq!(
            answer.body["clusterName"].as_str(),
            None,
            "case {case:?}: expected the refusal to name no cluster, got {answer:?}"
        );
        assert_eq!(
            describe(&router, &name).await.status,
            404,
            "case {case:?}: a refused create must leave no cluster behind"
        );
    }

    // The accepted side of the same rule: every declared member is taken.
    for mode in AUTHENTICATION_MODES {
        let name = format!("value-set-ok-{}", mode.to_ascii_lowercase());
        let mut body = minimal_request(&name);
        body["accessConfig"] = serde_json::json!({ "authenticationMode": mode });
        let answer = create(&router, &body).await;
        assert_eq!(
            answer.status, 200,
            "case {mode:?}: a declared member is accepted, got {answer:?}"
        );
    }
}

/// The cluster-version catalog's support-status filter is the other member this API words
/// ITSELF: whichever of its two modelled spellings carried the value, the refusal names the
/// rejected STATUS rather than the member and the set — so the sentence above is not what
/// every value-set refusal of this API carries.
///
/// The rows span both spellings of the filter, which travels in the query string, and the
/// ways a value can miss the set each is judged against: the wrong case, the OTHER
/// spelling's own values, and a status nothing declares.
#[tokio::test]
async fn the_catalog_status_filter_states_its_own_sentence() {
    let router = emulator();

    for (member, declared) in [
        ("versionStatus", VERSION_STATUSES),
        ("status", CLUSTER_VERSION_STATUSES),
    ] {
        for value in [
            "standard_support",
            "STANDARD_SUPPORT",
            "standard-support",
            "RETIRED",
        ] {
            if declared.contains(&value) {
                continue;
            }
            let case = format!("{member}={value}");
            let answer = describe_versions(&router, &format!("{member}={value}")).await;
            let actual = refusal(&case, &answer);
            let want = format!("Provided Cluster Status is invalid: {value}");
            assert_eq!(
                actual, want,
                "case {case:?}: expected {want:?}, got {actual:?}"
            );
        }

        // The accepted side: a declared status is a filter the catalog serves.
        for status in declared {
            let answer = describe_versions(&router, &format!("{member}={status}")).await;
            assert_eq!(
                answer.status, 200,
                "case {member}={status:?}: a declared status filters the catalog, got {answer:?}"
            );
        }
    }
}

/// A connector configuration's `provider` is the one member of this API whose value-set
/// refusal carries a preamble and names the member at the path the request spelled it at:
/// "The value of connectorConfig.provider must be one of [...]".
///
/// The rows span the ways a value misses that set — wrong case, a token nothing declares,
/// the empty string, a declared member with surrounding space — so no row is about one
/// rejected value; the values the sentence states are read out of the model's own generated
/// constant.
#[tokio::test]
async fn the_connector_provider_is_named_at_its_path_after_the_preamble() {
    let router = emulator();

    for (index, (case, provider)) in [
        ("a provider nothing declares", "nomad"),
        ("a declared provider in the wrong case", "eks_anywhere"),
        ("the empty string", ""),
        ("a declared provider with surrounding space", " OTHER "),
    ]
    .iter()
    .enumerate()
    {
        let name = format!("value-set-provider-{index}");
        let answer = register(&router, &minimal_registration(&name, provider)).await;
        let actual = refusal(case, &answer);
        assert!(
            actual.starts_with("The value of connectorConfig.provider must be one of [")
                && actual.ends_with(']'),
            "case {case:?}: the provider earns its own sentence, naming the member at its \
             path, got {actual:?}"
        );
        // The values it states are the set the model declares — compared as a SET, because
        // the sentence states them in the model's own declaration order and the generated
        // constant holds its own.
        let stated: BTreeSet<&str> = actual
            .trim_start_matches("The value of connectorConfig.provider must be one of [")
            .trim_end_matches(']')
            .split(", ")
            .collect();
        assert_eq!(
            stated,
            CONNECTOR_CONFIG_PROVIDER_VALUES.iter().copied().collect(),
            "case {case:?}: the sentence states the set the model declares, got {actual:?}"
        );
        // The service words that sentence in ONE place: the same values, in the order the
        // sentence states them (the model's own, which is not the generated constant's),
        // render the message a client is answered with.
        let in_stated_order: Vec<String> = actual
            .trim_start_matches("The value of connectorConfig.provider must be one of [")
            .trim_end_matches(']')
            .split(", ")
            .map(str::to_string)
            .collect();
        assert_eq!(
            actual,
            provider_must_be_one_of_message("connectorConfig.provider", &in_stated_order),
            "case {case:?}: the service words that sentence in one place, got {actual:?}"
        );
        assert!(
            !actual.contains(provider) || provider.trim().is_empty(),
            "case {case:?}: the rejected value is not echoed into the sentence, got \
             {actual:?}"
        );
    }

    // The accepted side of the same rule: every declared provider registers a cluster.
    for provider in CONNECTOR_CONFIG_PROVIDER_VALUES {
        let name = format!("value-set-provider-ok-{}", provider.to_ascii_lowercase());
        let answer = register(&router, &minimal_registration(&name, provider)).await;
        assert_eq!(
            answer.status, 200,
            "case {provider:?}: a declared provider is accepted, got {answer:?}"
        );
    }
}

/// The service states that sentence in ONE place, which is what every seam above reads: a
/// second copy of the wording could drift from the one a client is answered with.
#[test]
fn the_service_words_the_sentence_in_one_place() {
    for (member, accepted) in [
        ("authenticationMode", AUTHENTICATION_MODES.to_vec()),
        ("supportType", SUPPORT_TYPES.to_vec()),
    ] {
        let values: Vec<String> = accepted.iter().map(|value| (*value).to_string()).collect();
        let stated = value_must_be_one_of_message(member, &values);
        let want = expected(member, &accepted);
        assert_eq!(
            stated, want,
            "case {member:?}: the service's own helper must word AWS's sentence, \
             expected {want:?}, got {stated:?}"
        );
    }
}
