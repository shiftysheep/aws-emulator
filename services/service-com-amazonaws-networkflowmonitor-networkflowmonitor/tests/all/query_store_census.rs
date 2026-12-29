// SPDX-License-Identifier: CC0-1.0

//! WHAT this service's one query store holds, driven end to end over every query
//! family the model binds.
//!
//! THE RULE: a started query of ANY of this service's query families is a record of
//! the one query store, held under the `queryId` its own plane minted and resolved by
//! that family together with the owner and the id — so a `queryId` minted by one
//! family resolves to no query of another, and the single ceiling the store is bounded
//! by counts the records of every family together, whichever plane started them.
//!
//! The rows span the whole query interface rather than one plane: all four URI
//! families the model binds a query lifecycle over
//! (`smithy_query(query="operation",operation="StartQueryMonitorTopContributors,StartQueryWorkloadInsightsTopContributors,StartQueryWorkloadInsightsTopContributorsData,StartQueryPerformanceMonitor")`),
//! both kinds of value a `queryId` is on them (an internally-generated identifier and
//! the performance-monitor plane's opaque handle), both kinds of owner a query hangs
//! off (a `monitorName` and a `scopeId`), and — for the ceiling — a store filled by
//! one family and read by the others, in both directions.
//!
//! The absence a cross-family read reports is worded by
//! [`crate::error_message_rules::no_such_query`] and the quota refusal's limit comes
//! from the store's own constant, so this crate spells each of them once.

use serde_json::{json, Value};
use service_com_amazonaws_networkflowmonitor_networkflowmonitor as nfm_service;

use crate::error_message_rules::no_such_query;
use crate::harness::{await_condition, recent_window, targets, Answer, Emulator, ACCOUNT_ID, REGION};

/// Every value `MonitorMetric` declares
/// (`smithy_query(query="shape",shape="MonitorMetric")`) — the metric enum of the
/// MONITOR top-contributors family alone.
const MONITOR_METRICS: [&str; 4] = [
    "ROUND_TRIP_TIME",
    "TIMEOUTS",
    "RETRANSMISSIONS",
    "DATA_TRANSFERRED",
];

/// Every value `WorkloadInsightsMetric` declares
/// (`smithy_query(query="shape",shape="WorkloadInsightsMetric")`) — the metric enum
/// of the two SCOPE-owned families.
const WORKLOAD_INSIGHTS_METRICS: [&str; 3] = ["TIMEOUTS", "RETRANSMISSIONS", "DATA_TRANSFERRED"];

/// Values `DestinationCategory` declares
/// (`smithy_query(query="shape",shape="DestinationCategory")`), so the starts a table
/// makes are not all one destination.
const DESTINATION_CATEGORIES: [&str; 4] = [
    "INTER_AZ",
    "INTER_REGION",
    "INTER_VPC",
    "AMAZON_DYNAMODB",
];

/// The one value `PerformanceMonitorQueryType` declares
/// (`smithy_query(query="shape",shape="PerformanceMonitorQueryType")`).
const QUERY_TYPE: &str = "TOP_PATHS";

/// The one value `PerformanceMonitorTargetType` declares
/// (`smithy_query(query="shape",shape="PerformanceMonitorTarget")`).
const TARGET_TYPE: &str = "AWS::EC2::VPC";

/// Which query lifecycle a row drives. Each has its own `StartQuery*`,
/// `GetQueryStatus*`, `GetQueryResults*` and `StopQuery*` over its own URI family, and
/// every table here runs over all FOUR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    /// `POST /monitors/{monitorName}/topContributorsQueries`.
    MonitorTopContributors,
    /// `POST /workloadInsights/{scopeId}/topContributorsQueries`.
    WorkloadInsightsTopContributors,
    /// `POST /workloadInsights/{scopeId}/topContributorsDataQueries`.
    WorkloadInsightsTopContributorsData,
    /// `POST /performance-monitors/{monitorName}/queries`.
    PerformanceMonitor,
}

/// Every family, so no table here is about the one plane an issue happened to record.
const FAMILIES: [Family; 4] = [
    Family::MonitorTopContributors,
    Family::WorkloadInsightsTopContributors,
    Family::WorkloadInsightsTopContributorsData,
    Family::PerformanceMonitor,
];

/// The three top-contributors families alone: the fillers of the case that loads the
/// store from the OTHER plane than the one it is then read by.
const TOP_CONTRIBUTORS_FAMILIES: [Family; 3] = [
    Family::MonitorTopContributors,
    Family::WorkloadInsightsTopContributors,
    Family::WorkloadInsightsTopContributorsData,
];

/// The performance-monitor family alone.
const PERFORMANCE_FAMILY: [Family; 1] = [Family::PerformanceMonitor];

/// One emulator holding a parent of every kind a query hangs off: a scope, a monitor
/// and a performance monitor.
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

        let monitor_name = "query-store-census-monitor".to_string();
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

        let performance_monitor_name = "query-store-census-performance-monitor".to_string();
        let performance = emulator
            .create_performance_monitor(json!({
                "monitorName": performance_monitor_name,
                // `identifier` is an ARN of 20..128 characters, as the member's own
                // `@length` asks.
                "targets": [{
                    "type": TARGET_TYPE,
                    "identifier": format!("arn:aws:ec2:{REGION}:123456789012:vpc/vpc-00000000000000002"),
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
            scope_id: scope.text("scopeId"),
            performance_monitor_name,
        }
    }

    /// The collection `family`'s `StartQuery*` posts to, under the live owner of the
    /// kind that family's URI names.
    fn collection(&self, family: Family) -> String {
        match family {
            Family::MonitorTopContributors => {
                format!("/monitors/{}/topContributorsQueries", self.monitor_name)
            }
            Family::WorkloadInsightsTopContributors => {
                format!("/workloadInsights/{}/topContributorsQueries", self.scope_id)
            }
            Family::WorkloadInsightsTopContributorsData => format!(
                "/workloadInsights/{}/topContributorsDataQueries",
                self.scope_id
            ),
            Family::PerformanceMonitor => {
                format!(
                    "/performance-monitors/{}/queries",
                    self.performance_monitor_name
                )
            }
        }
    }

    /// Where `family`'s `GetQueryResults*` reads the query `query_id` back from.
    fn results_uri(&self, family: Family, query_id: &str) -> String {
        format!("{}/{query_id}/results", self.collection(family))
    }

    /// The `index`-th start of `family`: the members THAT family's own input shape
    /// declares, varied by the index so the rows differ in metric, destination and
    /// limit rather than repeating one request.
    fn start_body(&self, family: Family, index: usize) -> Value {
        let (start, end) = recent_window();
        let mut body = json!({ "startTime": start, "endTime": end });
        match family {
            Family::PerformanceMonitor => {
                body["queryType"] = json!(QUERY_TYPE);
                body["limit"] = json!(index % 500 + 1);
            }
            Family::MonitorTopContributors => {
                body["metricName"] = json!(MONITOR_METRICS[index % MONITOR_METRICS.len()]);
                body["destinationCategory"] =
                    json!(DESTINATION_CATEGORIES[index % DESTINATION_CATEGORIES.len()]);
                body["limit"] = json!(index % 500 + 1);
            }
            Family::WorkloadInsightsTopContributors => {
                body["metricName"] =
                    json!(WORKLOAD_INSIGHTS_METRICS[index % WORKLOAD_INSIGHTS_METRICS.len()]);
                body["destinationCategory"] =
                    json!(DESTINATION_CATEGORIES[index % DESTINATION_CATEGORIES.len()]);
                body["limit"] = json!(index % 500 + 1);
            }
            // `limit` is not a member of the data family's input shape, so this row
            // carries only what the model declares for it.
            Family::WorkloadInsightsTopContributorsData => {
                body["metricName"] =
                    json!(WORKLOAD_INSIGHTS_METRICS[index % WORKLOAD_INSIGHTS_METRICS.len()]);
                body["destinationCategory"] =
                    json!(DESTINATION_CATEGORIES[index % DESTINATION_CATEGORIES.len()]);
            }
        }
        body
    }

    async fn start(&self, family: Family, index: usize) -> Answer {
        let body = self.start_body(family, index);
        self.emulator
            .call("POST", &self.collection(family), Some(body))
            .await
    }

    /// `family`'s own results read of `query_id` — the read that answers from the
    /// record the store holds, so it is what says whether this family resolves the id.
    async fn results(&self, family: Family, query_id: &str) -> Answer {
        self.emulator
            .call("GET", &self.results_uri(family, query_id), None)
            .await
    }
}

/// The absence every results reader of this service reports for a `queryId` resolving
/// to no query of its own family: the modelled 404, worded for the id that was asked
/// for.
fn assert_reports_absence(case: &str, answer: &Answer, query_id: &str) {
    assert_eq!(
        answer.status, 404,
        "case {case:?}: expected HTTP 404 for an id this family holds no query under, got {} \
         with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    let expected = no_such_query(query_id);
    assert_eq!(
        answer.sentence(),
        expected,
        "case {case:?}: expected the message {expected:?}, got {:?}",
        answer.sentence()
    );
}

/// The modelled query-quota refusal, whole: what a start answers once every slot of
/// the ONE query store is held.
fn assert_quota_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 402,
        "case {case:?}: expected HTTP 402 once every query slot is held, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.class(),
        "ServiceQuotaExceededException",
        "case {case:?}: expected ServiceQuotaExceededException, got {:?} with body {}",
        answer.class(),
        answer.body
    );
    let expected = format!(
        "Maximum limit of [{}] for resource [query] exceeded for account [{ACCOUNT_ID}].",
        nfm_service::state::MAX_QUERIES
    );
    assert_eq!(
        answer.sentence(),
        expected,
        "case {case:?}: expected the message {expected:?}, got {:?}",
        answer.sentence()
    );
}

/// THE RULE, over every family: a start of each is a record of the one store, under an
/// id unique across the whole store, and that record is reachable through its OWN
/// family's read and through no other family's.
#[tokio::test]
async fn every_query_family_is_a_record_of_the_one_store_resolved_by_its_own_family() {
    let plane = Plane::new().await;

    let mut minted: Vec<(Family, String)> = Vec::new();
    for (index, family) in FAMILIES.into_iter().enumerate() {
        let started = plane.start(family, index).await;
        assert_eq!(
            started.status, 200,
            "case {family:?}: the start must be served, got {} with body {}",
            started.status, started.body
        );
        let query_id = started.text("queryId");
        assert!(
            !query_id.is_empty(),
            "case {family:?}: a served start must answer a queryId, got body {}",
            started.body
        );
        assert!(
            minted.iter().all(|(_, other)| *other != query_id),
            "case {family:?}: one store means one id space, got {query_id:?} twice"
        );
        minted.push((family, query_id));
    }
    assert_eq!(
        minted.len(),
        FAMILIES.len(),
        "every family of this service's query interface must have minted a record, got \
         {minted:?}"
    );

    for (family, query_id) in &minted {
        // Its own plane resolves it: the results are served once the clock has made
        // them due, which is a page answered from the record the store holds.
        let case = format!("{family:?} reading its own query {query_id:?}");
        let served = await_condition(
            || plane.results(*family, query_id),
            |read| read.status == 200,
            &case,
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the minted id must resolve on its own family's read, got {} with \
             body {}",
            served.status, served.body
        );

        // No other plane does, though every one of them is reading the SAME map: the
        // family is part of the key, so the id names a query of its own lifecycle only.
        for other in FAMILIES.into_iter().filter(|other| other != family) {
            let case = format!("{other:?} reading {family:?}'s query {query_id:?}");
            assert_reports_absence(&case, &plane.results(other, query_id).await, query_id);
        }
    }
}

/// The same store seen through its BOUND: the ceiling counts the records of every
/// family together, so a store filled by one plane leaves no slot for any other —
/// asserted in both directions, so neither side is the privileged one.
#[tokio::test]
async fn one_ceiling_bounds_the_records_of_every_query_family_together() {
    let cases: [(&str, &[Family]); 2] = [
        (
            "a store filled by the performance-monitor family alone",
            &PERFORMANCE_FAMILY,
        ),
        (
            "a store filled by the three top-contributors families",
            &TOP_CONTRIBUTORS_FAMILIES,
        ),
    ];

    for (case, fillers) in cases {
        let plane = Plane::new().await;
        for index in 0..nfm_service::state::MAX_QUERIES {
            let family = fillers[index % fillers.len()];
            let started = plane.start(family, index).await;
            assert_eq!(
                started.status, 200,
                "case {case:?}: start {index} of {family:?} must be served, got {} with body {}",
                started.status, started.body
            );
        }

        // Every family's next start is refused now, the ones that filled nothing
        // included: there is one store and one ceiling over it.
        for family in FAMILIES {
            let refused = plane.start(family, nfm_service::state::MAX_QUERIES).await;
            assert_quota_refused(&format!("{case}, then a start of {family:?}"), &refused);
        }
    }
}
