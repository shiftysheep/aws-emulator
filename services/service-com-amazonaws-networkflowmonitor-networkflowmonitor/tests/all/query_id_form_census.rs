// SPDX-License-Identifier: CC0-1.0

//! WHICH operations of this service examine the FORM of the `queryId` they are given,
//! asserted operation by operation.
//!
//! THE RULE: an operation refuses a `queryId` on its form alone exactly when it has
//! NOTHING ELSE to answer about an id — an EMPTY output shape and no modelled absence.
//! Every other operation taking a `{queryId}` label decides on what the id RESOLVES to,
//! whatever its form: one carrying a `@required` `status` and no modelled absence
//! reports the terminal status of work nobody is running, and one declaring
//! `ResourceNotFoundException` reports that absence.
//!
//! Over this service's twelve `{queryId}`-addressed operations
//! (`smithy_query(query="operation",operation="StopQueryMonitorTopContributors,GetQueryStatusMonitorTopContributors,GetQueryResultsMonitorTopContributors,GetQueryStatusPerformanceMonitor")`
//! and their siblings) that partitions them three ways, which is what the table below
//! IS: the three top-contributors `StopQuery*` have the empty output and refuse a
//! malformed value with the modelled `ValidationException` (400) naming it; the three
//! `GetQueryStatus*TopContributors` have the `@required` `status` and serve it; the
//! three `GetQueryResults*TopContributors` and the three performance-monitor query
//! operations declare the 404 and report it. The partition itself — the whole answer on
//! each side and the COUNT of operations on each — is what is asserted here and nowhere
//! else, so neither adding the form check to an operation AWS serves nor dropping it
//! from one of the three that make it can pass. (That the served status is not a
//! constant is `query_lifecycle.rs`' subject; the second test below only shows that a
//! served malformed id and a minted one are answered from the same resolution.)
//!
//! The rows span the ways a `queryId`'s form can fail — its alphabet, its punctuation,
//! its group count and a group's length — and, on the serving side, the hex case of a
//! well-formed value, so no row is about one spelling.
//!
//! The refusal's wording comes from [`crate::stop_query_identifier_form::not_a_uuid`] and
//! the absence's from [`crate::error_message_rules::no_such_query`], so this crate spells
//! each sentence once; the fixture here is its own because the census spans all FOUR query
//! planes — the performance-monitor parent included — and dispatches every row through one
//! `{owner}`/`{queryId}` URI rather than through a per-family helper.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::{await_condition, recent_window, targets, Answer, Emulator, REGION};
// The two wordings a `queryId` that is refused or reported absent reads are the sibling
// suites', so this crate spells each of them once.
use crate::error_message_rules::no_such_query;
use crate::stop_query_identifier_form::not_a_uuid;

/// The terminal status a top-contributors status read reports for a `queryId` it holds
/// no query under (`smithy_query(query="shape",shape="QueryStatus")`: QUEUED | RUNNING
/// | SUCCEEDED | FAILED | CANCELED).
const SUCCEEDED: &str = "SUCCEEDED";

/// Which parent an operation's URI hangs its query off, and so which live identifier a
/// row addresses it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    /// A `monitorName` of the monitor top-contributors plane.
    Monitor,
    /// A `scopeId` of the two workload-insights planes.
    Scope,
    /// A `monitorName` of the performance-monitor plane.
    PerformanceMonitor,
}

/// What an operation answers a `queryId` that resolves to no query of its plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Answered {
    /// Its output shape is EMPTY and it models no absence, so the FORM is the one thing
    /// left to examine: a malformed value is the modelled 400 naming it, a well-formed
    /// one is served with the empty 200.
    RefusedOnForm,
    /// Its `status` is `@required` and it models no absence: 200 with the terminal
    /// status of work nobody is running, whatever the value's form.
    ReportedStatus,
    /// It declares `ResourceNotFoundException`: 404 naming the id, whatever its form.
    ReportedAbsence,
}

/// One `{queryId}`-addressed operation: how it is dispatched, and which side of the
/// census it is on.
#[derive(Clone, Copy, Debug)]
struct Operation {
    /// The operation's Smithy name, so a failure names the operation itself.
    name: &'static str,
    /// Its `@http` method.
    method: &'static str,
    /// Its `@http` URI, with `{owner}` for the parent label and `{queryId}` for the
    /// query label.
    uri: &'static str,
    /// The parent that label names.
    owner: Owner,
    /// What it answers an id it cannot resolve.
    answered: Answered,
}

/// THE CENSUS: every operation of this service addressed by a `{queryId}`, with the
/// answer each gives an id that resolves to no query.
const CENSUS: &[Operation] = &[
    Operation {
        name: "StopQueryMonitorTopContributors",
        method: "DELETE",
        uri: "/monitors/{owner}/topContributorsQueries/{queryId}",
        owner: Owner::Monitor,
        answered: Answered::RefusedOnForm,
    },
    Operation {
        name: "StopQueryWorkloadInsightsTopContributors",
        method: "DELETE",
        uri: "/workloadInsights/{owner}/topContributorsQueries/{queryId}",
        owner: Owner::Scope,
        answered: Answered::RefusedOnForm,
    },
    Operation {
        name: "StopQueryWorkloadInsightsTopContributorsData",
        method: "DELETE",
        uri: "/workloadInsights/{owner}/topContributorsDataQueries/{queryId}",
        owner: Owner::Scope,
        answered: Answered::RefusedOnForm,
    },
    Operation {
        name: "GetQueryStatusMonitorTopContributors",
        method: "GET",
        uri: "/monitors/{owner}/topContributorsQueries/{queryId}/status",
        owner: Owner::Monitor,
        answered: Answered::ReportedStatus,
    },
    Operation {
        name: "GetQueryStatusWorkloadInsightsTopContributors",
        method: "GET",
        uri: "/workloadInsights/{owner}/topContributorsQueries/{queryId}/status",
        owner: Owner::Scope,
        answered: Answered::ReportedStatus,
    },
    Operation {
        name: "GetQueryStatusWorkloadInsightsTopContributorsData",
        method: "GET",
        uri: "/workloadInsights/{owner}/topContributorsDataQueries/{queryId}/status",
        owner: Owner::Scope,
        answered: Answered::ReportedStatus,
    },
    Operation {
        name: "GetQueryResultsMonitorTopContributors",
        method: "GET",
        uri: "/monitors/{owner}/topContributorsQueries/{queryId}/results",
        owner: Owner::Monitor,
        answered: Answered::ReportedAbsence,
    },
    Operation {
        name: "GetQueryResultsWorkloadInsightsTopContributors",
        method: "GET",
        uri: "/workloadInsights/{owner}/topContributorsQueries/{queryId}/results",
        owner: Owner::Scope,
        answered: Answered::ReportedAbsence,
    },
    Operation {
        name: "GetQueryResultsWorkloadInsightsTopContributorsData",
        method: "GET",
        uri: "/workloadInsights/{owner}/topContributorsDataQueries/{queryId}/results",
        owner: Owner::Scope,
        answered: Answered::ReportedAbsence,
    },
    Operation {
        name: "GetQueryStatusPerformanceMonitor",
        method: "GET",
        uri: "/performance-monitors/{owner}/queries/{queryId}/status",
        owner: Owner::PerformanceMonitor,
        answered: Answered::ReportedAbsence,
    },
    Operation {
        name: "GetQueryResultsPerformanceMonitor",
        method: "GET",
        uri: "/performance-monitors/{owner}/queries/{queryId}/results",
        owner: Owner::PerformanceMonitor,
        answered: Answered::ReportedAbsence,
    },
    Operation {
        name: "StopQueryPerformanceMonitor",
        method: "DELETE",
        uri: "/performance-monitors/{owner}/queries/{queryId}",
        owner: Owner::PerformanceMonitor,
        answered: Answered::ReportedAbsence,
    },
];

/// `queryId` values that are NOT of the UUID form this service's internally-generated
/// identifiers take, one per way the form can fail: the alphabet, the punctuation, the
/// number of groups and the length of a group.
const MALFORMED_IDS: &[(&str, &str)] = &[
    ("a value of no particular form", "not-a-query-id"),
    ("a single character", "0"),
    (
        "the hex of a well-formed id without its hyphens",
        "00000000000040009000ffffffffffff",
    ),
    ("a value one group short", "00000000-0000-4000-9000"),
    (
        "a group carrying a character hex has not",
        "0000000g-0000-4000-9000-ffffffffffff",
    ),
    (
        "a last group one digit too long",
        "00000000-0000-4000-9000-ffffffffffff0",
    ),
];

/// `queryId` values that ARE of that form and that no start here minted, so the two
/// sides of each row differ in the form and in nothing else.
const WELL_FORMED_IDS: &[(&str, &str)] = &[
    (
        "an id of the form this service mints that no start minted",
        "00000000-0000-4000-9000-ffffffffffff",
    ),
    (
        "a well-formed id written in upper-case hex",
        "1AB289AB-C68B-44F5-96C1-B5538628093D",
    ),
];

/// An emulator holding every parent the census's three planes hang their queries off.
struct Plane {
    emulator: Emulator,
    monitor_name: String,
    scope_id: String,
    performance_monitor_name: String,
}

impl Plane {
    async fn new() -> Self {
        let emulator = Emulator::new();
        let scope = emulator
            .create_scope(json!({ "targets": targets(&[("123456789012", REGION)]) }))
            .await;
        assert_eq!(
            scope.status, 200,
            "the parent scope must be created, got {} with body {}",
            scope.status, scope.body
        );
        let scope_id = scope.text("scopeId");

        let monitor_name = "query-id-census-monitor".to_string();
        let monitor = emulator
            .create_monitor(json!({
                "monitorName": monitor_name,
                "scopeArn": scope.text("scopeArn"),
                "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-0123456789abcdef0" }],
            }))
            .await;
        assert_eq!(
            monitor.status, 200,
            "the parent monitor must be created, got {} with body {}",
            monitor.status, monitor.body
        );

        let performance_monitor_name = "query-id-census-performance-monitor".to_string();
        let performance = emulator
            .create_performance_monitor(json!({
                "monitorName": performance_monitor_name,
                // `identifier` is an ARN of 20..128 characters, as the member's own
                // `@length` asks.
                "targets": [{
                    "type": "AWS::EC2::VPC",
                    "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-00000000000000001"),
                }],
            }))
            .await;
        assert_eq!(
            performance.status, 201,
            "the parent performance monitor must be created, got {} with body {}",
            performance.status, performance.body
        );

        Self {
            emulator,
            monitor_name,
            scope_id,
            performance_monitor_name,
        }
    }

    /// The parent of `owner`'s kind that this store holds, so every row below is about
    /// the `queryId` and not about an owner nothing resolves.
    fn live_owner(&self, owner: Owner) -> &str {
        match owner {
            Owner::Monitor => &self.monitor_name,
            Owner::Scope => &self.scope_id,
            Owner::PerformanceMonitor => &self.performance_monitor_name,
        }
    }

    async fn call(&self, operation: Operation, query_id: &str) -> Answer {
        let uri = operation
            .uri
            .replace("{owner}", self.live_owner(operation.owner))
            .replace("{queryId}", query_id);
        self.emulator.call(operation.method, &uri, None).await
    }

    /// `StartQueryMonitorTopContributors` under the live monitor, answering the minted
    /// `queryId`. The window is inside the look-back a `startTime` is bounded by, so the
    /// start is accepted whenever this suite runs.
    async fn start_monitor_query(&self) -> String {
        let (start, end) = recent_window();
        let started = self
            .emulator
            .call(
                "POST",
                &format!("/monitors/{}/topContributorsQueries", self.monitor_name),
                Some(json!({
                    "startTime": start,
                    "endTime": end,
                    // A metric of this family's own enum
                    // (`smithy_query(query="shape",shape="MonitorMetric")`), with the
                    // one `DestinationCategory` every top-contributors start carries.
                    "metricName": "ROUND_TRIP_TIME",
                    "destinationCategory": "UNCLASSIFIED",
                })),
            )
            .await;
        assert_eq!(
            started.status, 200,
            "the query to read back must be started, got {} with body {}",
            started.status, started.body
        );
        started.text("queryId")
    }
}

/// The refusal side: 400, `ValidationException`, the sentence naming the rejected value.
fn assert_refused_on_form(case: &str, answer: &Answer, query_id: &str) {
    let expected = not_a_uuid(query_id);
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    assert_eq!(
        answer.sentence(),
        expected,
        "case {case:?}: expected the message {expected:?}, got {:?}",
        answer.sentence()
    );
}

/// The absence side: 404, `ResourceNotFoundException`, the sentence naming the id.
fn assert_reported_absence(case: &str, answer: &Answer, query_id: &str) {
    let expected = no_such_query(query_id);
    assert_eq!(
        answer.status, 404,
        "case {case:?}: expected HTTP 404, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    assert_eq!(
        answer.sentence(),
        expected,
        "case {case:?}: expected the message {expected:?}, got {:?}",
        answer.sentence()
    );
}

/// The status side: 200 and the terminal status of work nobody is running.
fn assert_reported_status(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: an operation with a @required status must serve the call, got {} with \
         body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "",
        "case {case:?}: a served call names no error class, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    assert_eq!(
        answer.text("status"),
        SUCCEEDED,
        "case {case:?}: expected the terminal {SUCCEEDED} for work nobody is running, got {:?} \
         with body {}",
        answer.text("status"),
        answer.body
    );
}

/// The served side of the form check: the empty 200 of an operation whose output shape
/// declares no members.
fn assert_empty_success(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200, got {} with body {}",
        answer.status, answer.body
    );
    assert!(
        answer.body == Value::Null || answer.body == json!({}),
        "case {case:?}: the modelled output is empty, got body {}",
        answer.body
    );
}

/// What `answer` must be for `operation` given an id of the stated FORM that resolves to
/// no query.
fn assert_census_row(
    case: &str,
    operation: Operation,
    answer: &Answer,
    query_id: &str,
    well_formed: bool,
) {
    match (operation.answered, well_formed) {
        (Answered::RefusedOnForm, false) => assert_refused_on_form(case, answer, query_id),
        (Answered::RefusedOnForm, true) => assert_empty_success(case, answer),
        (Answered::ReportedStatus, _) => assert_reported_status(case, answer),
        (Answered::ReportedAbsence, _) => assert_reported_absence(case, answer, query_id),
    }
}

/// THE RULE, over every `{queryId}`-addressed operation and both forms of an id that
/// resolves to nothing: each answers its own side of the census, the three operations
/// that have nothing else to answer are the only ones the FORM decides anything for, and
/// for every other one the malformed and the well-formed id are answered alike.
#[tokio::test]
async fn only_the_operations_with_nothing_else_to_answer_examine_the_query_id_form() {
    let plane = Plane::new().await;

    let mut form_decides: BTreeSet<&'static str> = BTreeSet::new();
    let mut form_decides_nothing: BTreeSet<&'static str> = BTreeSet::new();

    for operation in CENSUS.iter().copied() {
        for (id_case, query_id) in MALFORMED_IDS {
            let case = format!("{}: {id_case} ({query_id:?})", operation.name);
            let answer = plane.call(operation, query_id).await;
            assert_census_row(&case, operation, &answer, query_id, false);
        }

        for (id_case, query_id) in WELL_FORMED_IDS {
            let case = format!("{}: {id_case} ({query_id:?})", operation.name);
            let answer = plane.call(operation, query_id).await;
            assert_census_row(&case, operation, &answer, query_id, true);
        }

        // The boundary, stated as a comparison of the two forms on one operation: the
        // class of answer changes with the form only where the form is the one thing
        // left to examine.
        let malformed = plane.call(operation, MALFORMED_IDS[0].1).await;
        let well_formed = plane.call(operation, WELL_FORMED_IDS[0].1).await;
        if (malformed.status, malformed.class()) == (well_formed.status, well_formed.class()) {
            form_decides_nothing.insert(operation.name);
        } else {
            form_decides.insert(operation.name);
        }
    }

    assert_eq!(
        form_decides.into_iter().collect::<Vec<&str>>(),
        vec![
            "StopQueryMonitorTopContributors",
            "StopQueryWorkloadInsightsTopContributors",
            "StopQueryWorkloadInsightsTopContributorsData",
        ],
        "exactly the three operations with an empty output shape and no modelled absence \
         examine the form of a queryId"
    );
    assert_eq!(
        form_decides_nothing.len(),
        CENSUS.len() - 3,
        "every other {}-operation census row must answer alike whatever the form, got \
         {form_decides_nothing:?}",
        CENSUS.len()
    );
}

/// The complement that keeps the served answers above from being read as constants: the
/// ids of the table resolve to NO query, and an id a start DID mint resolves to one — so
/// on the same two operations the minted id is answered from the record (its results are
/// served, its stop is served) where every id of the table is answered as naming nothing.
#[tokio::test]
async fn a_served_query_id_is_answered_from_what_it_resolves_to() {
    let plane = Plane::new().await;
    let minted = plane.start_monitor_query().await;

    let operation = |name: &str| {
        CENSUS
            .iter()
            .copied()
            .find(|operation| operation.name == name)
            .expect("the census names every operation this suite drives")
    };
    let status_reader = operation("GetQueryStatusMonitorTopContributors");
    let results_reader = operation("GetQueryResultsMonitorTopContributors");
    let stop = operation("StopQueryMonitorTopContributors");

    // Look again, through the one poll this crate waits on a change the clock owes with,
    // until the minted query's results are served. The wait is on the RESULTS read and not
    // on the status one: by the census above the status reader answers `SUCCEEDED` for
    // every id, resolved or not, so it would hold on the first look whatever the record
    // says, while the page is served only once the query this id resolves to has finished.
    await_condition(
        || plane.call(results_reader, &minted),
        |read| read.status == 200,
        "the minted query's results being served",
    )
    .await;

    for (id_case, query_id) in MALFORMED_IDS.iter().chain(WELL_FORMED_IDS) {
        assert_ne!(
            *query_id, minted,
            "case {id_case:?}: the unresolvable-id table must not name a real query"
        );
        // The same status as the minted query — reported because nothing resolves, which
        // the reader that MODELS the absence makes plain for the very same id.
        let status = plane.call(status_reader, query_id).await;
        assert_reported_status(&format!("resolving nothing: {id_case}"), &status);
        assert_reported_absence(
            &format!("resolving nothing: {id_case}"),
            &plane.call(results_reader, query_id).await,
            query_id,
        );
    }

    // The minted id resolves, so the operation that reports an absence for every id of
    // the table serves its page for this one.
    let results = plane.call(results_reader, &minted).await;
    assert_eq!(
        results.status, 200,
        "case {minted:?}: the minted query's results must be served, got {} with body {}",
        results.status, results.body
    );
    assert!(
        results.member("topContributors").is_array(),
        "case {minted:?}: expected the topContributors member as a list, got body {}",
        results.body
    );

    // And the stop whose form check refused every malformed id above serves this one, so
    // that refusal was about the form and nothing else.
    assert_empty_success(
        &format!("stopping {minted:?}"),
        &plane.call(stop, &minted).await,
    );
}
