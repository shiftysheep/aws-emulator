// SPDX-License-Identifier: CC0-1.0

//! What `ListThreats` REPORTS, end to end over the wire: the threats the store holds under
//! ONE threat model job of ONE agent space, paged.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against a
//! handler that answers a canned body: a summary must come back out of the shared store,
//! under the records `CreateThreat` persisted there.
//!
//! The rules this suite owns:
//!
//! * a listing reports every threat the named job of the named agent space holds and nothing
//!   else, each summary carrying the members `ThreatSummary` declares, read off the stored
//!   record — so a summary agrees, member for member, with what the batch read of that
//!   threat id reports;
//! * a page holds at most `maxResults` summaries and `nextToken` resumes exactly where the
//!   page ended, so paging reaches every threat once whatever the page size, and listing
//!   changes nothing a later caller sees;
//! * an agent space or a threat model job the account does not hold has no threats to list,
//!   and a page request the service cannot act on is refused rather than served.
//!
//! Each case asserts its rule over a TABLE of inputs: the rows differ along how many threats
//! the listed job holds, which optional members those threats carry, the page size asked for
//! (one, several, the exact count, past the count, absent, past the service's ceiling),
//! which job and which agent space is listed, and which unusable page request is sent.

use std::collections::BTreeSet;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Map, Value};
use service_com_amazonaws_securityagent_securityagent::state::{
    AGENT_SPACE_NOT_FOUND, MAX_PAGE_SIZE, THREAT_ACTOR_CUSTOMER, THREAT_MODEL_JOB_NOT_FOUND,
    THREAT_STATUS_OPEN,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, call, emulator, member, ok, Answer};

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role a threat model created in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreats";

/// The members a summary may carry: the eleven `ThreatSummary` declares
/// (source: `smithy_query(query="shape",shape="ThreatSummary",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`),
/// plus the threat's `numericId`, which the recorded wire of a listing carries beside them
/// and the model declares nowhere (`tests/all/threat_identity_projection.rs` owns that rule).
const SUMMARY_MEMBERS: [&str; 12] = [
    "threatId",
    "threatJobId",
    "title",
    "statement",
    "severity",
    "status",
    "stride",
    "createdBy",
    "updatedBy",
    "createdAt",
    "updatedAt",
    "numericId",
];

/// `CreateAgentSpace` listing [`LISTED_ROLE`], as the id of the record it minted.
async fn create_agent_space(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({"name": name, "awsResources": {"iamRoles": [LISTED_ROLE]}}),
        case,
    )
    .await;
    member(&created, "agentSpaceId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateAgentSpace returned no agentSpaceId"))
}

/// A threat model in `agent_space_id`, started, as the id of the JOB the start minted: the
/// job the threats of this suite are created under.
///
/// The configuration names material the analysis READS, since a threat model that names
/// none is refused rather than stored (`tests/all/threat_model_analysable_inputs.rs` owns
/// that rule).
async fn start_job(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    title: &str,
    case: &str,
) -> String {
    let model = ok(
        router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": agent_space_id,
            "title": title,
            "serviceRole": LISTED_ROLE,
            "scopeDocs": [{"s3Location": "s3://sec-agent/scope.md"}],
        }),
        case,
    )
    .await;
    let threat_model_id = member(&model, "threatModelId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateThreatModel returned no threatModelId"));
    let started = ok(
        router,
        "StartThreatModelJob",
        &json!({"agentSpaceId": agent_space_id, "threatModelId": threat_model_id}),
        case,
    )
    .await;
    member(&started, "threatModelJobId")
        .unwrap_or_else(|| panic!("case {case:?}: the start returned no threatModelJobId"))
}

/// One threat created under `threat_job_id`, carrying the members of `extras`, as the id the
/// create minted.
async fn create_threat(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_job_id: &str,
    extras: &Value,
    case: &str,
) -> String {
    let mut body = Map::new();
    body.insert("agentSpaceId".to_string(), json!(agent_space_id));
    body.insert("threatJobId".to_string(), json!(threat_job_id));
    for (name, value) in extras
        .as_object()
        .expect("the extra members are a JSON object")
    {
        body.insert(name.clone(), value.clone());
    }
    let created = ok(router, "CreateThreat", &Value::Object(body), case).await;
    member(&created, "threatId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateThreat returned no threatId"))
}

/// The member sets a threat of this suite is created with: everything `ThreatSummary` can
/// report, only what the create requires, and lists the caller sent empty — so a summary is
/// exercised over a present, an absent and an empty value of each optional member.
fn threat_shapes() -> Vec<Value> {
    vec![
        json!({
            "title": "Unauthenticated admin route",
            "statement": "An anonymous caller reaches the admin route and changes a tenant",
            "severity": "CRITICAL",
            "stride": ["SPOOFING", "ELEVATION_OF_PRIVILEGE"],
            "impactedAssets": ["tenant-config"],
            "recommendation": "Require an authenticated session on every admin route",
        }),
        json!({}),
        json!({
            "title": "Empty lists",
            "severity": "LOW",
            "stride": [],
            "impactedGoal": [],
        }),
        json!({
            "statement": "A queue consumer trusts an unsigned message",
            "severity": "MEDIUM",
            "stride": ["TAMPERING"],
        }),
    ]
}

/// One `ListThreats` call, as the whole answer the emulator gave.
async fn list_page(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_job_id: &str,
    page_size: Option<i32>,
    token: Option<&str>,
) -> Answer {
    let mut request = json!({
        "agentSpaceId": agent_space_id,
        "threatJobId": threat_job_id,
    });
    if let Some(size) = page_size {
        request["maxResults"] = json!(size);
    }
    if let Some(token) = token {
        request["nextToken"] = json!(token);
    }
    call(router, "ListThreats", &request).await
}

/// The summaries one 200 page reported, as the JSON objects they are.
///
/// Also the place the SHAPE of the answer is checked: `threats` is present on every answer —
/// even an empty one — and each entry is an object.
fn page_summaries(payload: &Value, case: &str) -> Vec<Map<String, Value>> {
    array(payload, "threats", case)
        .iter()
        .map(|entry| {
            entry
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?}: a summary is not an object: {entry}"))
                .clone()
        })
        .collect()
}

/// The `threatId` a summary carries.
fn summary_id(summary: &Map<String, Value>, case: &str) -> String {
    summary
        .get("threatId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: a summary carries no threatId: {summary:?}"))
        .to_string()
}

/// Every summary the job's listing reports, walked page by page with `page_size`: the cursor
/// is followed until the answer carries none.
///
/// Each page is required to hold at most `page_size` summaries, which is what makes the walk
/// terminate.
async fn walk(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_job_id: &str,
    page_size: Option<i32>,
    case: &str,
) -> Vec<Map<String, Value>> {
    let mut collected = Vec::new();
    let mut token: Option<String> = None;
    // A page always carries at least one record when one remains, so a job holding the
    // threats this suite writes needs at most that many pages; one more than the page ceiling
    // bounds the walk whatever the page size.
    for _ in 0..=MAX_PAGE_SIZE {
        let answer = list_page(
            router,
            agent_space_id,
            threat_job_id,
            page_size,
            token.as_deref(),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected ListThreats to answer 200, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let summaries = page_summaries(&answer.body, case);
        if let Some(size) = page_size {
            assert!(
                summaries.len() <= size.max(0) as usize,
                "case {case:?}: expected at most {size} summaries on a page, got {}",
                summaries.len()
            );
        }
        collected.extend(summaries);
        token = member(&answer.body, "nextToken");
        if token.is_none() {
            return collected;
        }
    }
    panic!("case {case:?}: paging ListThreats did not terminate")
}

/// The one stored threat `threat_id` names, as `BatchGetThreats` reports it.
async fn read_threat(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_id: &str,
    case: &str,
) -> Value {
    let payload = ok(
        router,
        "BatchGetThreats",
        &json!({"agentSpaceId": agent_space_id, "threatIds": [threat_id]}),
        case,
    )
    .await;
    array(&payload, "threats", case)
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the threat {threat_id} must read back"))
}

/// `record` narrowed to the members [`SUMMARY_MEMBERS`] names: the stored threat as a
/// summary of it has to report it.
fn narrowed(record: &Value, case: &str) -> Map<String, Value> {
    record
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: the stored threat is not an object: {record}"))
        .iter()
        .filter(|(name, _)| SUMMARY_MEMBERS.contains(&name.as_str()))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// RULE: a `@timestampFormat("date-time")` member travels as an RFC 3339 instant STRING on
/// this service's restJson1 wire, never as an epoch number, so the value a summary carries
/// parses as one.
fn assert_instant(summary: &Map<String, Value>, name: &str, case: &str) {
    let value = summary
        .get(name)
        .unwrap_or_else(|| panic!("case {case:?}: a summary carries no {name}: {summary:?}"));
    let text = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: expected {name} as an RFC 3339 date-time string, got {value}")
    });
    DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {name} {text:?} is not an RFC 3339 date-time: {error}")
    });
}

/// RULE: a listing reports every threat the named job of the named agent space holds and
/// nothing else, each summary projected from the stored record — so what it reports for a
/// threat id is what the batch read of that id reports, member for member.
#[tokio::test]
async fn a_listing_reports_the_threats_of_the_named_job_from_the_stored_records() {
    // The rows differ along how many threats the listed job holds, and (through
    // `threat_shapes`) along which optional members each of them carries; a neighbouring job
    // of the same space and a job of another space each always hold two threats of their own.
    for held in [0_usize, 1, 2, 5] {
        let case = format!("{held} threats held");
        let router = emulator();
        let listed_space = create_agent_space(&router, "listed-space", &case).await;
        let other_space = create_agent_space(&router, "other-space", &case).await;
        let listed_job = start_job(&router, &listed_space, "listed", &case).await;
        let sibling_job = start_job(&router, &listed_space, "sibling", &case).await;
        let far_job = start_job(&router, &other_space, "far", &case).await;

        let shapes = threat_shapes();
        let mut written = Vec::new();
        for index in 0..held {
            written.push(
                create_threat(
                    &router,
                    &listed_space,
                    &listed_job,
                    &shapes[index % shapes.len()],
                    &case,
                )
                .await,
            );
        }
        let mut elsewhere = Vec::new();
        for shape in shapes.iter().take(2) {
            elsewhere
                .push(create_threat(&router, &listed_space, &sibling_job, shape, &case).await);
            elsewhere.push(create_threat(&router, &other_space, &far_job, shape, &case).await);
        }

        let summaries = walk(&router, &listed_space, &listed_job, None, &case).await;
        let reported: Vec<String> = summaries
            .iter()
            .map(|summary| summary_id(summary, &case))
            .collect();
        assert_eq!(
            reported.iter().collect::<BTreeSet<_>>(),
            written.iter().collect::<BTreeSet<_>>(),
            "case {case:?}: expected the listing to report exactly the threats the job holds, \
             got {reported:?}"
        );
        for id in &elsewhere {
            assert!(
                !reported.contains(id),
                "case {case:?}: the listing reported {id:?}, a threat of another job: \
                 {reported:?}"
            );
        }

        // Every summary is the stored record, narrowed to the members the summary shape
        // declares — so it carries those and no others, with the values the batch read of
        // that threat reports.
        for threat_id in &written {
            let record = read_threat(&router, &listed_space, threat_id, &case).await;
            let expected = narrowed(&record, &case);
            let actual = summaries
                .iter()
                .find(|summary| summary_id(summary, &case) == *threat_id)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the listing reported no summary for {threat_id:?}")
                });
            assert_eq!(
                *actual, expected,
                "case {case:?}: expected the summary of {threat_id:?} to be the stored record \
                 narrowed to {SUMMARY_MEMBERS:?}, got {actual:?}"
            );
            assert_eq!(
                actual.get("threatJobId").and_then(Value::as_str),
                Some(listed_job.as_str()),
                "case {case:?}: expected the summary to name the job that holds it, got \
                 {actual:?}"
            );
            assert_eq!(
                actual.get("status").and_then(Value::as_str),
                Some(THREAT_STATUS_OPEN),
                "case {case:?}: expected a threat nobody resolved to be listed as open, got \
                 {actual:?}"
            );
            for actor in ["createdBy", "updatedBy"] {
                assert_eq!(
                    actual.get(actor).and_then(Value::as_str),
                    Some(THREAT_ACTOR_CUSTOMER),
                    "case {case:?}: expected {actor} to be the customer that wrote the threat, \
                     got {actual:?}"
                );
            }
            for instant in ["createdAt", "updatedAt"] {
                assert_instant(actual, instant, &case);
            }
        }
    }
}

/// RULE: a page holds at most `maxResults` summaries and `nextToken` resumes exactly where
/// the page ended, so paging any way reaches every threat of the job exactly once, in one
/// order, and no listing changes what a later caller sees.
#[tokio::test]
async fn paging_reaches_every_threat_of_the_job_exactly_once() {
    let case = "paging";
    let router = emulator();
    let space = create_agent_space(&router, "paged-space", case).await;
    let job = start_job(&router, &space, "paged", case).await;
    let shapes = threat_shapes();
    for shape in &shapes {
        create_threat(&router, &space, &job, shape, case).await;
    }
    let held = shapes.len();

    let whole = walk(&router, &space, &job, None, case).await;
    assert_eq!(
        whole.len(),
        held,
        "case {case:?}: expected {held} summaries in all, got {}",
        whole.len()
    );

    // One page per call, several, the exact count, past the count, absent, and past the
    // service's own ceiling (clamped rather than refused).
    for page_size in [
        Some(1),
        Some(2),
        Some(3),
        Some(held as i32),
        Some(held as i32 + 1),
        Some(MAX_PAGE_SIZE),
        Some(MAX_PAGE_SIZE + 1),
        None,
    ] {
        let paged = walk(&router, &space, &job, page_size, case).await;
        let ids: Vec<String> = paged
            .iter()
            .map(|summary| summary_id(summary, case))
            .collect();
        let expected: Vec<String> = whole
            .iter()
            .map(|summary| summary_id(summary, case))
            .collect();
        assert_eq!(
            ids, expected,
            "case {case:?}: expected paging with maxResults {page_size:?} to report the same \
             threats in the same order, got {ids:?}"
        );
    }

    // Listing is REPORTING: a page read and abandoned mid-cursor leaves the store reporting
    // exactly the threats it did before, in the same order.
    let first = list_page(&router, &space, &job, Some(1), None).await;
    assert_eq!(
        first.status, 200,
        "case {case:?}: expected a first page, got {} with {}",
        first.status, first.body
    );
    assert!(
        member(&first.body, "nextToken").is_some(),
        "case {case:?}: expected a nextToken while {held} threats remain, got {}",
        first.body
    );
    let after = walk(&router, &space, &job, None, case).await;
    assert_eq!(
        after, whole,
        "case {case:?}: expected the listing to be unchanged by reading it, got {after:?}"
    );
}

/// RULE: a listing of an agent space or of a threat model job the account does not hold is
/// refused with the service's own `ResourceNotFoundException` rather than answered with an
/// empty page, and a page request the service cannot act on is refused naming the member at
/// fault.
#[tokio::test]
async fn a_page_request_the_service_cannot_serve_is_refused() {
    let router = emulator();
    let space = create_agent_space(&router, "refusal-space", "setup").await;
    let other_space = create_agent_space(&router, "other-space", "setup").await;
    let job = start_job(&router, &space, "refused", "setup").await;
    let sibling_job = start_job(&router, &space, "refused-sibling", "setup").await;
    let far_job = start_job(&router, &other_space, "refused-far", "setup").await;
    let shapes = threat_shapes();
    for shape in shapes.iter().take(2) {
        create_threat(&router, &space, &job, shape, "setup").await;
        create_threat(&router, &space, &sibling_job, shape, "setup").await;
        create_threat(&router, &other_space, &far_job, shape, "setup").await;
    }

    // A cursor this listing minted FOR ANOTHER job of the same space, and one it minted for a
    // job of ANOTHER space: resume points in walks whose threats are not in this one.
    let sibling_token = member(
        &list_page(&router, &space, &sibling_job, Some(1), None)
            .await
            .body,
        "nextToken",
    )
    .expect("a one-threat page of a job holding two threats carries a cursor");
    let far_token = member(
        &list_page(&router, &other_space, &far_job, Some(1), None)
            .await
            .body,
        "nextToken",
    )
    .expect("a one-threat page of a job holding two threats carries a cursor");

    // A cursor ANOTHER listing of this service minted: `ListThreatModels` pages the threat
    // models themselves, a key space of its own.
    let models_page = ok(
        &router,
        "ListThreatModels",
        &json!({"agentSpaceId": space, "maxResults": 1}),
        "setup",
    )
    .await;
    let threat_model_token = member(&models_page, "nextToken")
        .expect("ListThreatModels pages the two threat models of the space one at a time");

    // Each row: the request, and the error code and the member path (when the refusal names
    // one) the service answers it with.
    let rows: Vec<(String, Value, &str, Option<&str>)> = vec![
        (
            "an agentSpaceId that resolves to no agent space".to_string(),
            json!({
                "agentSpaceId": "as-00000000-0000-4000-8000-000000000000",
                "threatJobId": job,
            }),
            "ResourceNotFoundException",
            None,
        ),
        (
            "a threatJobId that resolves to no threat model job".to_string(),
            json!({
                "agentSpaceId": space,
                "threatJobId": "tmj-00000000-0000-4000-8000-000000000000",
            }),
            "ResourceNotFoundException",
            None,
        ),
        (
            "a threat model job of another agent space".to_string(),
            json!({"agentSpaceId": space, "threatJobId": far_job}),
            "ResourceNotFoundException",
            None,
        ),
        (
            "an empty agentSpaceId".to_string(),
            json!({"agentSpaceId": "", "threatJobId": job}),
            "ValidationException",
            Some("agentSpaceId"),
        ),
        (
            "an empty threatJobId".to_string(),
            json!({"agentSpaceId": space, "threatJobId": ""}),
            "ValidationException",
            Some("threatJobId"),
        ),
        (
            "a zero maxResults".to_string(),
            json!({"agentSpaceId": space, "threatJobId": job, "maxResults": 0}),
            "ValidationException",
            Some("maxResults"),
        ),
        (
            "a negative maxResults".to_string(),
            json!({"agentSpaceId": space, "threatJobId": job, "maxResults": -1}),
            "ValidationException",
            Some("maxResults"),
        ),
        (
            "a nextToken nothing minted".to_string(),
            json!({"agentSpaceId": space, "threatJobId": job, "nextToken": "not-a-cursor"}),
            "ValidationException",
            Some("nextToken"),
        ),
        (
            "an empty nextToken".to_string(),
            json!({"agentSpaceId": space, "threatJobId": job, "nextToken": ""}),
            "ValidationException",
            Some("nextToken"),
        ),
        (
            "a nextToken another listing of this service minted".to_string(),
            json!({
                "agentSpaceId": space,
                "threatJobId": job,
                "nextToken": threat_model_token,
            }),
            "ValidationException",
            Some("nextToken"),
        ),
        (
            "a nextToken this listing minted for another job".to_string(),
            json!({"agentSpaceId": space, "threatJobId": job, "nextToken": sibling_token}),
            "ValidationException",
            Some("nextToken"),
        ),
        (
            "a nextToken this listing minted for another agent space".to_string(),
            json!({"agentSpaceId": space, "threatJobId": job, "nextToken": far_token}),
            "ValidationException",
            Some("nextToken"),
        ),
    ];

    for (case, request, error_code, path) in rows {
        let answer = call(&router, "ListThreats", &request).await;
        let expected_status = if error_code == "ResourceNotFoundException" {
            404
        } else {
            400
        };
        assert_eq!(
            answer.status, expected_status,
            "case {case:?}: expected {error_code} to answer {expected_status}, got {} ({}) with \
             {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, error_code,
            "case {case:?}: expected the {error_code} shape, got {} with {}",
            answer.error_code, answer.body
        );
        assert!(
            answer.body.get("threats").is_none(),
            "case {case:?}: a refusal reported threats: {}",
            answer.body
        );
        match path {
            // A member refusal names the member it is about, so a client can point at it.
            Some(path) => {
                let fields = array(&answer.body, "fieldList", &case);
                let named: Vec<String> = fields
                    .iter()
                    .filter_map(|field| member(field, "path"))
                    .collect();
                assert_eq!(
                    named,
                    vec![path.to_string()],
                    "case {case:?}: expected the refusal to name {path:?}, got {}",
                    answer.body
                );
            }
            // The sentence a refusal states is the service's own for the class of resource it
            // could not resolve, shared by every operation that resolves one.
            None => {
                let expected = if request
                    .get("agentSpaceId")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id == space)
                {
                    THREAT_MODEL_JOB_NOT_FOUND
                } else {
                    AGENT_SPACE_NOT_FOUND
                };
                assert_eq!(
                    member(&answer.body, "message").as_deref(),
                    Some(expected),
                    "case {case:?}: expected the service's sentence for the resource it cannot \
                     resolve, got {}",
                    answer.body
                );
            }
        }
    }
}

/// RULE: a job that holds no threat is reported as an EMPTY list rather than as an absent
/// member or a refusal, and it carries no cursor — so a client iterates the answer
/// unconditionally and the walk terminates on the first page.
#[tokio::test]
async fn a_job_holding_no_threat_is_reported_as_an_empty_list() {
    let case = "empty job";
    let router = emulator();
    let space = create_agent_space(&router, "empty-space", case).await;
    let job = start_job(&router, &space, "empty", case).await;

    // The rows differ along the page size asked for: absent, one, and past the service's
    // ceiling — an empty job answers the same page for every one of them.
    for page_size in [None, Some(1), Some(MAX_PAGE_SIZE + 1)] {
        let answer = list_page(&router, &space, &job, page_size, None).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected maxResults {page_size:?} to answer 200, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        assert!(
            page_summaries(&answer.body, case).is_empty(),
            "case {case:?}: expected no summaries from a job holding no threat, got {}",
            answer.body
        );
        assert!(
            member(&answer.body, "nextToken").is_none(),
            "case {case:?}: expected no cursor when no threat remains, got {}",
            answer.body
        );
    }
}
