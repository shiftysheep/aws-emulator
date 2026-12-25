// SPDX-License-Identifier: CC0-1.0

//! Running discovery end to end over HTTP: `StartDiscovery` -> `ListDiscoveryStatuses` ->
//! `StopDiscovery`, driven through the same router the emulator serves with.
//!
//! The rules under test:
//!
//! 1. Every discovery run call concerns the account's discovery configuration — the
//!    singleton `PutDiscoveryConfiguration` writes — so while the account holds none each
//!    of them is refused with the modelled `ResourceNotFoundException` (404) carrying the
//!    missing-configuration sentence, and each of them answers once a put has created one.
//! 2. A `DiscoveryStatus` is "the state of API discovery for one discovery source"
//!    (`smithy_query(query="doc", shape="DiscoveryStatus")`), and the sources discovery
//!    reads from are the ones the configuration names
//!    (`smithy_query(query="doc", shape="PutDiscoveryConfigurationRequest",
//!    member="discoverySources")`), so the statuses reported are exactly one per
//!    configured source: `STOPPED` until a start reaches it, the non-terminal
//!    `PROVISIONING` from the start until that comes due, and `RUNNING` from then until a
//!    stop puts it back to `STOPPED`.
//! 3. `id` is "the identifier of the discovery configuration to start … today this is the
//!    configuration ARN" (`smithy_query(query="doc", shape="StartDiscoveryRequest",
//!    member="id")`), so a value outside `DiscoveryConfigurationArn`'s form is the
//!    modelled `BadRequestException` (400) and a well-formed ARN naming a configuration
//!    this account does not hold is the 404 — in both cases with nothing started.
//! 4. The listing is paginated and filterable: `maxResults` bounds one page "from 1 to
//!    100", `nextToken` resumes after it, and `discoverySource` selects one source's
//!    status.
//!
//! Every table spans the class rather than the one request a recording carried: the rows
//! differ in how many sources are configured and in which, in which call of the three is
//! made, in the form of the `id` supplied, and in the page size asked for — including
//! each published bound and one past it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_apiportal_apiportalcontrolservice::ops::types::{
    DISCOVERY_SOURCE_VALUES, DISCOVERY_STATUS_VALUE_VALUES,
};
use service_com_amazonaws_apiportal_apiportalcontrolservice::state::{
    DISCOVERY_PROVISIONING_MILLIS, DISCOVERY_STATUS_PROVISIONING, DISCOVERY_STATUS_RUNNING,
    DISCOVERY_STATUS_STOPPED,
};

use crate::product_harness::{encode, Answer, Emulator, ACCOUNT_ID, REGION};

/// The `ResourceNotFoundException` message for an account whose discovery configuration
/// was never written: fixed text, with no id to name because the resource is a singleton.
const NO_CONFIGURATION: &str = "No discovery configuration exists for account.";

/// `MaxResults`' modelled `@range`, from
/// `smithy_query(query="operation", operation="ListDiscoveryStatuses")`.
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 100;

/// How long a case waits for the transition the clock owes before giving up: far above
/// the emulator's own provisioning span ([`DISCOVERY_PROVISIONING_MILLIS`]), so a loaded
/// machine is not a failure.
fn settle_deadline() -> Instant {
    let span = u64::try_from(DISCOVERY_PROVISIONING_MILLIS).unwrap_or(3_000);
    Instant::now() + Duration::from_millis(span * 20)
}

/// The account's discovery configuration ARN, the `id` a run call names:
/// `^arn:aws[a-z\-]*:apiportal:[a-z0-9\-]*:[0-9]{12}:discoveryconfiguration$`
/// (`smithy_query(query="shape", shape="DiscoveryConfigurationArn")`).
fn configuration_arn() -> String {
    format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:discoveryconfiguration")
}

/// `PutDiscoveryConfiguration` naming `sources`.
async fn put_sources(emulator: &Emulator, sources: &[&str]) -> Answer {
    let request = if sources.is_empty() {
        json!({})
    } else {
        json!({ "discoverySources": sources })
    };
    emulator.call("PUT", "/discovery-configuration", &request).await
}

/// `DeleteDiscoveryConfiguration`.
async fn delete_configuration(emulator: &Emulator) -> Answer {
    emulator
        .call("DELETE", "/discovery-configuration", &Value::Null)
        .await
}

/// `StartDiscovery` with `id`, which the model binds as an `@httpQuery` member.
async fn start_discovery(emulator: &Emulator, id: &str) -> Answer {
    emulator
        .call(
            "POST",
            &format!("/discovery/start?id={}", encode(id)),
            &Value::Null,
        )
        .await
}

/// `StopDiscovery` with `id`.
async fn stop_discovery(emulator: &Emulator, id: &str) -> Answer {
    emulator
        .call(
            "POST",
            &format!("/discovery/stop?id={}", encode(id)),
            &Value::Null,
        )
        .await
}

/// `ListDiscoveryStatuses` with the query string `query` (already assembled, without `?`).
async fn list_statuses(emulator: &Emulator, query: &str) -> Answer {
    let uri = if query.is_empty() {
        "/discovery/statuses".to_string()
    } else {
        format!("/discovery/statuses?{query}")
    };
    emulator.call("GET", &uri, &Value::Null).await
}

/// The `(discoverySource, status)` pairs a listing reported, in the order it reported
/// them, asserting every one of them is a well-formed `DiscoveryStatus` of this account.
fn reported_statuses(case: &str, answer: &Answer) -> Vec<(String, String)> {
    let items = answer.body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: items must be a list, got {:?}", answer.body));
    items
        .iter()
        .map(|item| {
            let source = item["discoverySource"].as_str().unwrap_or_default();
            let status = item["status"].as_str().unwrap_or_default();
            assert_eq!(
                item["accountId"].as_str(),
                Some(ACCOUNT_ID),
                "case {case:?}: a status must name the account it applies to, got {item:?}"
            );
            assert!(
                DISCOVERY_SOURCE_VALUES.contains(&source),
                "case {case:?}: {source:?} is outside DiscoverySource's values"
            );
            assert!(
                DISCOVERY_STATUS_VALUE_VALUES.contains(&status),
                "case {case:?}: {status:?} is outside DiscoveryStatusValue's values"
            );
            assert!(
                item["failureReason"].is_null(),
                "case {case:?}: failureReason is reported only for a FAILED status, got \
                 {item:?}"
            );
            (source.to_string(), status.to_string())
        })
        .collect()
}

/// Assert the whole listing reports exactly `expected`, as `(source, status)` pairs
/// sorted by source.
async fn assert_statuses(emulator: &Emulator, case: &str, expected: &[(&str, &str)]) {
    let answer = list_statuses(emulator, "").await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: ListDiscoveryStatuses expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    let reported = reported_statuses(case, &answer);
    let want: Vec<(String, String)> = expected
        .iter()
        .map(|(source, status)| (source.to_string(), status.to_string()))
        .collect();
    assert_eq!(
        reported, want,
        "case {case:?}: the listing reported {reported:?}, expected {want:?}"
    );
    assert!(
        answer.body["nextToken"].is_null(),
        "case {case:?}: a listing that reported every status must carry no nextToken, got \
         {:?}",
        answer.body["nextToken"]
    );
}

/// Poll the listing until every source reports `RUNNING`, asserting that until then each
/// one reports the transient `PROVISIONING` and never a third state.
async fn wait_until_running(emulator: &Emulator, case: &str, sources: &[&str]) {
    let deadline = settle_deadline();
    loop {
        let answer = list_statuses(emulator, "").await;
        let reported = reported_statuses(case, &answer);
        let running = reported
            .iter()
            .all(|(_, status)| status == DISCOVERY_STATUS_RUNNING);
        assert_eq!(
            reported.len(),
            sources.len(),
            "case {case:?}: expected one status per configured source, got {reported:?}"
        );
        if running {
            return;
        }
        for (source, status) in &reported {
            assert!(
                status == DISCOVERY_STATUS_PROVISIONING || status == DISCOVERY_STATUS_RUNNING,
                "case {case:?}: before its provisioning comes due {source:?} must report \
                 {DISCOVERY_STATUS_PROVISIONING}, got {status:?}"
            );
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the provisioning must come due on its own, and the listing still \
             reports {reported:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Assert a refusal carries the status, the modelled code and the sentence it must.
fn assert_refusal(case: &str, answer: &Answer, status: u16, code: &str, message: &str) {
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected {status}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected {code}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.message(),
        message,
        "case {case:?}: expected {message:?}, got {:?}",
        answer.message()
    );
}

/// Every run call is refused while the account holds no discovery configuration — before
/// any put has created one and again after a delete has removed it — and that refusal is a
/// report of the store rather than a constant: each of the same calls answers in between.
#[tokio::test]
async fn run_calls_are_refused_while_the_account_holds_no_configuration() {
    let emulator = Emulator::new();
    let id = configuration_arn();

    // Twice over: a refused call persists nothing, so the second attempt finds exactly
    // what the first one did.
    for attempt in ["the default state", "the same calls repeated"] {
        for (call, answer) in [
            ("StartDiscovery", start_discovery(&emulator, &id).await),
            ("StopDiscovery", stop_discovery(&emulator, &id).await),
            ("ListDiscoveryStatuses", list_statuses(&emulator, "").await),
        ] {
            assert_refusal(
                &format!("{call} in {attempt}"),
                &answer,
                404,
                "ResourceNotFoundException",
                NO_CONFIGURATION,
            );
        }
    }

    let written = put_sources(&emulator, &[DISCOVERY_SOURCE_VALUES[0]]).await;
    assert_eq!(
        written.status, 200,
        "case \"the put that creates it\": expected 200, got {} with {:?}",
        written.status, written.body
    );

    for (call, answer) in [
        ("StartDiscovery", start_discovery(&emulator, &id).await),
        ("ListDiscoveryStatuses", list_statuses(&emulator, "").await),
        ("StopDiscovery", stop_discovery(&emulator, &id).await),
    ] {
        assert_eq!(
            answer.status, 200,
            "case {call:?} with a configuration: expected 200, got {} with {:?}",
            answer.status, answer.body
        );
    }

    // Removing the configuration puts the account back where it started, so the same
    // refusals are reachable from a state a caller created rather than only the default.
    let removed = delete_configuration(&emulator).await;
    assert_eq!(
        removed.status, 200,
        "case \"the delete of the configuration\": expected 200, got {} with {:?}",
        removed.status, removed.body
    );
    for (call, answer) in [
        ("StartDiscovery", start_discovery(&emulator, &id).await),
        ("StopDiscovery", stop_discovery(&emulator, &id).await),
        ("ListDiscoveryStatuses", list_statuses(&emulator, "").await),
    ] {
        assert_refusal(
            &format!("{call} after the delete"),
            &answer,
            404,
            "ResourceNotFoundException",
            NO_CONFIGURATION,
        );
    }
}

/// A start runs every source the configuration names and a stop halts every one of them,
/// whichever sources those are and however many.
#[tokio::test]
async fn a_start_runs_every_configured_source_and_a_stop_halts_them() {
    let [api_gateway, cloudfront, elb] = [
        DISCOVERY_SOURCE_VALUES[0],
        DISCOVERY_SOURCE_VALUES[1],
        DISCOVERY_SOURCE_VALUES[2],
    ];
    let rows: Vec<(&str, Vec<&str>)> = vec![
        ("one source", vec![api_gateway]),
        ("a different single source", vec![elb]),
        (
            "every source the model admits",
            DISCOVERY_SOURCE_VALUES.to_vec(),
        ),
        ("two of the three", vec![cloudfront, elb]),
        ("no sources at all", Vec::new()),
    ];

    for (case, sources) in rows {
        // One emulator per row: the row's subject is what a start does to the sources THIS
        // configuration names, not what a previous row left behind.
        let emulator = Emulator::new();
        let id = configuration_arn();
        let written = put_sources(&emulator, &sources).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: PutDiscoveryConfiguration expected 200, got {} with {:?}",
            written.status, written.body
        );

        // A configured source discovery has never been started for is stopped.
        let mut expected: Vec<&str> = sources.clone();
        expected.sort_unstable();
        let stopped: Vec<(&str, &str)> = expected
            .iter()
            .map(|source| (*source, DISCOVERY_STATUS_STOPPED))
            .collect();
        assert_statuses(&emulator, &format!("{case}, before any start"), &stopped).await;

        let started = start_discovery(&emulator, &id).await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: StartDiscovery expected 200, got {} with {:?}",
            started.status, started.body
        );

        // The start is owed a provisioning span, so the non-terminal state is observable
        // straight after it; the clock carries each source to RUNNING on its own.
        let provisioning: Vec<(&str, &str)> = expected
            .iter()
            .map(|source| (*source, DISCOVERY_STATUS_PROVISIONING))
            .collect();
        assert_statuses(
            &emulator,
            &format!("{case}, straight after the start"),
            &provisioning,
        )
        .await;
        wait_until_running(&emulator, &format!("{case}, after the start"), &expected).await;
        let running: Vec<(&str, &str)> = expected
            .iter()
            .map(|source| (*source, DISCOVERY_STATUS_RUNNING))
            .collect();
        assert_statuses(&emulator, &format!("{case}, running"), &running).await;

        // A repeated start neither restarts a running source nor moves it back to
        // provisioning: discovery is already under way for it.
        let again = start_discovery(&emulator, &id).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: a repeated StartDiscovery expected 200, got {} with {:?}",
            again.status, again.body
        );
        assert_statuses(&emulator, &format!("{case}, started again"), &running).await;

        let halted = stop_discovery(&emulator, &id).await;
        assert_eq!(
            halted.status, 200,
            "case {case:?}: StopDiscovery expected 200, got {} with {:?}",
            halted.status, halted.body
        );
        assert_statuses(&emulator, &format!("{case}, after the stop"), &stopped).await;
    }
}

/// A put replaces the sources discovery reads from, so it drops the state of a source it
/// no longer names, keeps the state of one it still does — a put is not a way to start or
/// stop discovery — and adds a newly named source as stopped.
#[tokio::test]
async fn a_put_keeps_the_run_state_of_each_source_it_keeps() {
    let [api_gateway, cloudfront, elb] = [
        DISCOVERY_SOURCE_VALUES[0],
        DISCOVERY_SOURCE_VALUES[1],
        DISCOVERY_SOURCE_VALUES[2],
    ];
    let emulator = Emulator::new();
    let id = configuration_arn();

    let written = put_sources(&emulator, &[api_gateway, elb]).await;
    assert_eq!(
        written.status, 200,
        "case \"the first put\": expected 200, got {} with {:?}",
        written.status, written.body
    );
    let started = start_discovery(&emulator, &id).await;
    assert_eq!(
        started.status, 200,
        "case \"the start\": expected 200, got {} with {:?}",
        started.status, started.body
    );
    wait_until_running(&emulator, "the start", &[api_gateway, elb]).await;

    let replaced = put_sources(&emulator, &[cloudfront, elb]).await;
    assert_eq!(
        replaced.status, 200,
        "case \"the put that replaces the sources\": expected 200, got {} with {:?}",
        replaced.status, replaced.body
    );
    assert_statuses(
        &emulator,
        "the put that replaces the sources",
        &[
            (cloudfront, DISCOVERY_STATUS_STOPPED),
            (elb, DISCOVERY_STATUS_RUNNING),
        ],
    )
    .await;
}

/// An `id` outside `DiscoveryConfigurationArn`'s form is refused as a bad request, one
/// naming a configuration this account does not hold as a missing resource — and neither
/// starts anything.
#[tokio::test]
async fn a_start_is_refused_for_an_id_that_names_no_configuration_of_this_account() {
    /// The `BadRequestException` sentence naming the field that failed validation.
    const ID_INVALID: &str = "The value of id is not valid: it must be the ARN of a discovery \
                              configuration";

    let emulator = Emulator::new();
    let source = DISCOVERY_SOURCE_VALUES[0];
    let written = put_sources(&emulator, &[source]).await;
    assert_eq!(
        written.status, 200,
        "case \"the put that creates the configuration\": expected 200, got {} with {:?}",
        written.status, written.body
    );

    let rows: Vec<(&str, String, u16, &str, &str)> = vec![
        (
            "a value that is no ARN at all",
            "discoveryconfiguration".to_string(),
            400,
            "BadRequestException",
            ID_INVALID,
        ),
        (
            "an ARN of another AWS service",
            format!("arn:aws:apigateway:{REGION}:{ACCOUNT_ID}:discoveryconfiguration"),
            400,
            "BadRequestException",
            ID_INVALID,
        ),
        (
            "an ARN of another resource of this service",
            format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:products/p000000001"),
            400,
            "BadRequestException",
            ID_INVALID,
        ),
        (
            "an ARN whose account segment is not an account id",
            format!("arn:aws:apiportal:{REGION}:not-an-account:discoveryconfiguration"),
            400,
            "BadRequestException",
            ID_INVALID,
        ),
        (
            "the configuration ARN of another account",
            format!("arn:aws:apiportal:{REGION}:123456789012:discoveryconfiguration"),
            404,
            "ResourceNotFoundException",
            NO_CONFIGURATION,
        ),
        (
            "the configuration ARN of another region",
            format!("arn:aws:apiportal:eu-west-1:{ACCOUNT_ID}:discoveryconfiguration"),
            404,
            "ResourceNotFoundException",
            NO_CONFIGURATION,
        ),
    ];

    for (case, id, status, code, message) in rows {
        for (call, answer) in [
            ("StartDiscovery", start_discovery(&emulator, &id).await),
            ("StopDiscovery", stop_discovery(&emulator, &id).await),
        ] {
            assert_refusal(
                &format!("{call} with {case}"),
                &answer,
                status,
                code,
                message,
            );
        }
        // Nothing was started by a refused call: the account's own configuration is
        // exactly as the put left it.
        assert_statuses(
            &emulator,
            &format!("the configuration after {case}"),
            &[(source, DISCOVERY_STATUS_STOPPED)],
        )
        .await;
    }
}

/// The listing selects one source's status when asked for it, and pages at the size
/// asked for: `maxResults` bounds one page "from 1 to 100", a value outside that range is
/// refused, and `nextToken` resumes after the status the previous page stopped on.
#[tokio::test]
async fn the_statuses_listing_filters_by_source_and_pages() {
    let emulator = Emulator::new();
    let written = put_sources(&emulator, DISCOVERY_SOURCE_VALUES).await;
    assert_eq!(
        written.status, 200,
        "case \"the put naming every source\": expected 200, got {} with {:?}",
        written.status, written.body
    );
    let mut sources: Vec<&str> = DISCOVERY_SOURCE_VALUES.to_vec();
    sources.sort_unstable();

    // One source's status, for each source the model admits.
    for source in DISCOVERY_SOURCE_VALUES {
        let case = format!("the listing filtered to {source}");
        let answer = list_statuses(&emulator, &format!("discoverySource={source}")).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            reported_statuses(&case, &answer),
            vec![(source.to_string(), DISCOVERY_STATUS_STOPPED.to_string())],
            "case {case:?}: expected only {source}'s status, got {:?}",
            answer.body["items"]
        );
    }

    // Every page size from the published minimum upward walks the same statuses in the
    // same order, one page at a time.
    for page_size in [MAX_RESULTS_MIN, 2, MAX_RESULTS_MAX] {
        let case = format!("paging at maxResults={page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        loop {
            let mut query = format!("maxResults={page_size}");
            if let Some(token) = &next_token {
                query.push_str(&format!("&nextToken={}", encode(token)));
            }
            let answer = list_statuses(&emulator, &query).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected 200, got {} with {:?}",
                answer.status, answer.body
            );
            let page = reported_statuses(&case, &answer);
            assert!(
                page.len() <= usize::try_from(page_size).unwrap_or(usize::MAX),
                "case {case:?}: a page reported {} statuses, more than the {page_size} asked \
                 for",
                page.len()
            );
            walked.extend(page.into_iter().map(|(source, _)| source));
            next_token = answer.next_token();
            if next_token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, sources,
            "case {case:?}: paging walked {walked:?}, expected {sources:?}"
        );
    }

    // One past each published bound of `maxResults`, and a token this service never
    // issued.
    for (case, query) in [
        ("one below the minimum page size", "maxResults=0".to_string()),
        (
            "one above the maximum page size",
            format!("maxResults={}", MAX_RESULTS_MAX + 1),
        ),
        (
            "a nextToken this service never issued",
            "nextToken=notatoken".to_string(),
        ),
    ] {
        let answer = list_statuses(&emulator, &query).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} with {:?}",
            answer.status, answer.body
        );
    }
}
