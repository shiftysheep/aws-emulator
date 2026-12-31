// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListRecommendations`
//! (POST `/backlog/agent-space/{agentSpaceId}/recommendations/list`).
//!
//! Every case drives the service through the same router the emulator serves, so the
//! routes, status codes, protocol envelope and state are all exercised.
//!
//! The rules under test:
//!
//! * The listing reports exactly the recommendations stored in the named agent space,
//!   each rendered from the stored record at the revision it is at — the revision a
//!   read naming no version resolves — and reporting them changes nothing a later
//!   caller sees.
//! * `taskId`, `goalId`, `status` and `priority` each narrow the listing to the
//!   recommendations whose own value is the one named, and narrow it together when
//!   several are named; a value no stored recommendation carries selects none.
//! * A page is bounded by `limit` and resumed by an opaque `nextToken` that names the
//!   position the page stopped after, exclusively; the last page carries no token, and
//!   walking the pages yields the whole listing once.
//! * A `nextToken` this service did not issue names no position in the listing and is
//!   refused as invalid (400 `ValidationException`).
//! * A recommendation is reachable only through the agent space that holds it, so a
//!   listing addressed to a space the caller cannot reach fails closed (403).
//!
//! Each table spans its class rather than one row: the seeded recommendations differ in
//! status and priority (every value each enum declares), in which optional members they
//! carry, in which task and goal they belong to, and in how many revisions they have;
//! the page sizes cover both published bounds of `limit`, sizes that do and do not
//! divide the listing, and one past either bound.
//!
//! Nothing in this service's modelled surface CREATES a recommendation — the model
//! declares only Get, List and Update — so the rows are seeded into the same shared
//! store the handler reads through, which is what makes the 200 path a read of
//! persisted state rather than a value the request carried.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_devopsagent_devopsagent::state::{
    service_state, RecommendationRecord, RecommendationRevision, INVALID_PAGINATION_TOKEN_MESSAGE,
};

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which is
/// how the router resolves which service claims a request. Signature verification is
/// switched off for these tests, so the signature is a placeholder.
const AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// The region the credential scope above names, which is the region every ARN these
/// requests report is minted in.
const REGION: &str = "us-west-2";

/// The published bounds of `ListRecommendationsRequest$limit` (`@range(min: 1,
/// max: 100)`), from
/// `smithy_query(query="operation", operation="ListRecommendations")`.
const LIMIT_MIN: i64 = 1;
const LIMIT_MAX: i64 = 100;

/// The published bound of `ListRecommendationsRequest$nextToken` (`NextToken`,
/// `@length(min: 1, max: 2048)`), from
/// `smithy_query(query="operation", operation="ListRecommendations")`.
const NEXT_TOKEN_MAX_LEN: usize = 2048;

/// The values `RecommendationStatus` declares — `smithy_query(query="shape",
/// shape="RecommendationStatus")`.
const STATUS_VALUES: [&str; 6] = [
    "PROPOSED",
    "ACCEPTED",
    "REJECTED",
    "CLOSED",
    "COMPLETED",
    "UPDATE_IN_PROGRESS",
];

/// The values `RecommendationPriority` declares — `smithy_query(query="shape",
/// shape="RecommendationPriority")`.
const PRIORITY_VALUES: [&str; 3] = ["HIGH", "MEDIUM", "LOW"];

/// One emulator: a single shared engine behind the production router, handed back so a
/// test can seed the SAME store the handlers read through.
fn new_router() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(engine.clone()),
    );
    (router, engine)
}

/// Send one request and return its status and parsed body (`Value::Null` for an empty
/// body).
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|b| Bytes::from(serde_json::to_vec(b).expect("serialize request body")))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "aidevops.us-west-2.amazonaws.com")
        .header("authorization", AUTHORIZATION);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("build request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code (`__type`) of an error response.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` of an error response.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// Create an agent space and return its minted id.
async fn create_space(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(router, "POST", "/v1/agentspaces", Some(json!({"name": name}))).await;
    assert_eq!(status, 201, "case {name:?}: expected 201, got {status}");
    body["agentSpace"]["agentSpaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: no agentSpaceId in {body}"))
        .to_string()
}

/// The ARN a recommendation of `agent_space_id` reports its agent space by: the
/// resource type the model's `AgentSpaceArn` states (its pattern ends
/// `:agentspace/[a-z0-9-]+$`, from
/// `smithy_query(query="shape", shape="AgentSpaceArn")`).
fn agent_space_arn(agent_space_id: &str) -> String {
    format!(
        "arn:aws:aidevops:{REGION}:{}:agentspace/{agent_space_id}",
        engine::emulator_account_id()
    )
}

/// `POST .../recommendations/list` in `space`, with `request` as the body.
async fn list_recommendations(
    router: &MultiServiceRouter,
    space: &str,
    request: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/backlog/agent-space/{space}/recommendations/list"),
        Some(request),
    )
    .await
}

/// `GET .../recommendations/{recommendation_id}`: the read a listed row is compared
/// against, so the listing and the single read agree about one stored record.
async fn get_recommendation(
    router: &MultiServiceRouter,
    space: &str,
    recommendation_id: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/backlog/agent-space/{space}/recommendations/{recommendation_id}"),
        None,
    )
    .await
}

/// The `recommendations` of a successful listing.
fn listed(case: &str, body: &Value) -> Vec<Value> {
    body["recommendations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: recommendations must be a list, got {body}"))
        .clone()
}

/// The `recommendationId`s of a listing, in the order they were reported.
fn listed_ids(case: &str, body: &Value) -> Vec<String> {
    listed(case, body)
        .iter()
        .map(|reported| {
            reported["recommendationId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no recommendationId in {reported}"))
                .to_string()
        })
        .collect()
}

/// A fixed instant, so a seeded record carries no value that varies between runs.
fn instant(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

/// One revision of a seeded recommendation: the half a later revision can change.
struct SeedRevision {
    version: i64,
    status: &'static str,
    priority: &'static str,
    spec: Option<&'static str>,
    additional_context: Option<&'static str>,
    rank_position: Option<i32>,
}

/// One seeded recommendation: what it is, and the revisions it has.
struct Seed {
    case: &'static str,
    recommendation_id: &'static str,
    task_id: &'static str,
    goal_id: Option<&'static str>,
    goal_version: Option<i64>,
    revisions: Vec<SeedRevision>,
}

impl Seed {
    /// The record this seed persists.
    ///
    /// Each revision enters the record through `record_revision`, the one path a
    /// revision enters one by, so a seed is held to the same retention bound a writer
    /// of this plane would be.
    fn record(&self, agent_space_id: &str) -> RecommendationRecord {
        let mut record = RecommendationRecord {
            recommendation_id: self.recommendation_id.to_string(),
            agent_space_id: agent_space_id.to_string(),
            task_id: self.task_id.to_string(),
            goal_id: self.goal_id.map(str::to_string),
            goal_version: self.goal_version,
            created_at: instant(500),
            revisions: BTreeMap::new(),
        };
        for revision in &self.revisions {
            let version = revision.version;
            record.record_revision(
                version,
                RecommendationRevision {
                    title: format!("{} at v{version}", self.case),
                    summary: format!("summary of {} at v{version}", self.case),
                    spec: revision.spec.map(str::to_string),
                    status: revision.status.to_string(),
                    priority: revision.priority.to_string(),
                    additional_context: revision.additional_context.map(str::to_string),
                    rank_position: revision.rank_position,
                    ranked_at: revision
                        .rank_position
                        .map(|position| instant(2_000 + u64::try_from(position).unwrap_or(0))),
                    updated_at: instant(1_000 + u64::try_from(version).unwrap_or(0)),
                },
            );
        }
        record
    }

    /// The revision a listing reports this seed at: the highest version it holds, which
    /// is the one a read naming no version resolves.
    fn latest(&self) -> &SeedRevision {
        self.revisions
            .iter()
            .max_by_key(|revision| revision.version)
            .unwrap_or_else(|| panic!("case {}: a seed carries at least one revision", self.case))
    }

    /// The members a listing must report for this seed, in `space`. Only the members a
    /// row carries appear, so a comparison over them also pins which optional members a
    /// row does NOT report.
    fn expected(&self, space: &str) -> Value {
        let latest = self.latest();
        let version = latest.version;
        let mut content = json!({"summary": format!("summary of {} at v{version}", self.case)});
        if let Some(spec) = latest.spec {
            content["spec"] = json!(spec);
        }
        let mut expected = json!({
            "agentSpaceArn": agent_space_arn(space),
            "recommendationId": self.recommendation_id,
            "taskId": self.task_id,
            "title": format!("{} at v{version}", self.case),
            "content": content,
            "status": latest.status,
            "priority": latest.priority,
            "version": version,
        });
        if let Some(goal_id) = self.goal_id {
            expected["goalId"] = json!(goal_id);
        }
        if let Some(goal_version) = self.goal_version {
            expected["goalVersion"] = json!(goal_version);
        }
        if let Some(context) = latest.additional_context {
            expected["additionalContext"] = json!(context);
        }
        if let Some(position) = latest.rank_position {
            expected["rankPosition"] = json!(position);
        }
        expected
    }
}

/// The members one request narrows the listing on, each `None` when the request does
/// not name it.
#[derive(Clone, Copy, Debug, Default)]
struct Filter {
    task_id: Option<&'static str>,
    goal_id: Option<&'static str>,
    status: Option<&'static str>,
    priority: Option<&'static str>,
}

impl Filter {
    /// This filter as the request body that names it.
    fn request(&self) -> Value {
        let mut request = json!({});
        for (member, value) in [
            ("taskId", self.task_id),
            ("goalId", self.goal_id),
            ("status", self.status),
            ("priority", self.priority),
        ] {
            if let Some(value) = value {
                request[member] = json!(value);
            }
        }
        request
    }

    /// Whether `seed` is inside every member this filter names, read at the revision a
    /// listing reports the recommendation at.
    fn selects(&self, seed: &Seed) -> bool {
        let latest = seed.latest();
        self.task_id.is_none_or(|task_id| seed.task_id == task_id)
            && self
                .goal_id
                .is_none_or(|goal_id| seed.goal_id == Some(goal_id))
            && self.status.is_none_or(|status| latest.status == status)
            && self
                .priority
                .is_none_or(|priority| latest.priority == priority)
    }
}

/// One revision row, written compactly.
fn revision(
    version: i64,
    status: &'static str,
    priority: &'static str,
    spec: Option<&'static str>,
    additional_context: Option<&'static str>,
    rank_position: Option<i32>,
) -> SeedRevision {
    SeedRevision {
        version,
        status,
        priority,
        spec,
        additional_context,
        rank_position,
    }
}

/// The seeded recommendations: rows differing in status and priority (covering every
/// value each enum declares, between the latest revisions and the superseded ones), in
/// which optional members they carry, in which task and goal they belong to, and in how
/// many revisions they have.
fn seeds() -> Vec<Seed> {
    vec![
        Seed {
            case: "every optional member, three contiguous revisions",
            recommendation_id: "rec-0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0",
            task_id: "task-rollout-guardrails",
            goal_id: Some("goal-00000000-0000-0000-0000-000000000001"),
            goal_version: Some(7),
            revisions: vec![
                revision(
                    1,
                    "PROPOSED",
                    "HIGH",
                    Some("step one"),
                    Some("from the oncall review"),
                    Some(1),
                ),
                revision(2, "REJECTED", "LOW", None, None, None),
                revision(
                    3,
                    "COMPLETED",
                    "MEDIUM",
                    Some("step one, revised"),
                    Some("closed out"),
                    Some(2),
                ),
            ],
        },
        Seed {
            case: "same task as the row above, no goal at all",
            recommendation_id: "rec-11111111-2222-3333-4444-555555555555",
            task_id: "task-rollout-guardrails",
            goal_id: None,
            goal_version: None,
            revisions: vec![revision(1, "PROPOSED", "LOW", None, None, None)],
        },
        Seed {
            case: "accepted, identifier in upper-case hexadecimal",
            recommendation_id: "rec-ABCDEF01-2345-6789-abcd-EF0123456789",
            task_id: "task-capacity-review",
            goal_id: Some("goal-00000000-0000-0000-0000-000000000001"),
            goal_version: Some(1),
            revisions: vec![
                revision(4, "PROPOSED", "MEDIUM", None, None, None),
                revision(9, "ACCEPTED", "HIGH", Some("scale out"), None, Some(3)),
            ],
        },
        Seed {
            case: "closed, a goal of its own, no spec",
            recommendation_id: "rec-ffffffff-ffff-ffff-ffff-ffffffffffff",
            task_id: "task-cost-report",
            goal_id: Some("goal-abcdef01-2345-6789-abcd-ef0123456789"),
            goal_version: Some(42),
            revisions: vec![revision(
                2,
                "CLOSED",
                "LOW",
                None,
                Some("superseded by the quarterly plan"),
                None,
            )],
        },
        Seed {
            case: "being updated, ranked first",
            recommendation_id: "rec-9a8b7c6d-5e4f-3a2b-1c0d-9e8f7a6b5c4d",
            task_id: "task-capacity-review",
            goal_id: None,
            goal_version: None,
            revisions: vec![revision(
                1,
                "UPDATE_IN_PROGRESS",
                "HIGH",
                Some("await the next ranking"),
                None,
                Some(1),
            )],
        },
        Seed {
            case: "rejected, lowest priority, no optional member at all",
            recommendation_id: "rec-00000000-0000-0000-0000-000000000002",
            task_id: "task-noise-reduction",
            goal_id: None,
            goal_version: None,
            revisions: vec![revision(5, "REJECTED", "LOW", None, None, None)],
        },
    ]
}

/// Persist `seed` in `agent_space_id`, through the same store the handlers read.
fn seed_into(engine: &Arc<engine::InMemoryEngine>, agent_space_id: &str, seed: &Seed) {
    let state = service_state(&**engine).expect("the service store is reachable");
    let mut store = state.lock();
    let space = store
        .agent_spaces
        .get_mut(agent_space_id)
        .unwrap_or_else(|| panic!("agent space {agent_space_id} was created"));
    space.recommendations.insert(
        seed.recommendation_id.to_string(),
        seed.record(agent_space_id),
    );
}

/// The fixture every listing case shares: one agent space holding every seeded row,
/// beside a second space holding one recommendation of its own that must never be
/// listed with them.
async fn fixture(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) -> (String, String) {
    let space = create_space(router, name).await;
    let other = create_space(router, &format!("{name}-other")).await;
    for seed in seeds() {
        seed_into(engine, &space, &seed);
    }
    seed_into(engine, &other, &seeds()[0]);
    (space, other)
}

/// Every recommendation of the fixture space, in the order the listing reports them: by
/// identifier.
fn expected_order() -> Vec<String> {
    let mut ids: Vec<String> = seeds()
        .iter()
        .map(|seed| seed.recommendation_id.to_string())
        .collect();
    ids.sort();
    ids
}

/// A listing reports exactly the recommendations stored in the named space, each
/// rendered from the stored record at the revision it is at, and reporting them changes
/// nothing a later caller sees.
#[tokio::test]
async fn the_listing_reports_the_stored_recommendations_at_their_latest_revision() {
    let (router, engine) = new_router();
    let (space, other) = fixture(&router, &engine, "recommendation-listing").await;
    let expected = expected_order();

    let (status, body) = list_recommendations(&router, &space, json!({})).await;
    assert_eq!(
        status, 200,
        "case whole listing: expected 200, got {status} with {body}"
    );
    assert_eq!(
        listed_ids("whole listing", &body),
        expected,
        "case whole listing: expected every stored recommendation in order, got {body}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "case whole listing: a listing that fits one page carries no token, got {body}"
    );

    for seed in seeds() {
        let case = seed.case;
        let reported = listed(case, &body)
            .into_iter()
            .find(|row| row["recommendationId"].as_str() == Some(seed.recommendation_id))
            .unwrap_or_else(|| panic!("case {case:?}: the listing must report this recommendation"));
        for (member, value) in seed
            .expected(&space)
            .as_object()
            .expect("an object of members")
        {
            assert_eq!(
                &reported[member], value,
                "case {case:?}: expected {member} {value}, got {reported}"
            );
        }
        // An optional member a row does not carry is reported by nobody else's value.
        assert_eq!(
            reported["goalId"].is_null(),
            seed.goal_id.is_none(),
            "case {case:?}: goalId is reported exactly for a recommendation that has one, got {reported}"
        );
        assert_eq!(
            reported["rankedAt"].is_null(),
            seed.latest().rank_position.is_none(),
            "case {case:?}: rankedAt is reported exactly for a ranked revision, got {reported}"
        );
        for member in ["createdAt", "updatedAt"] {
            assert!(
                reported[member].is_string() || reported[member].is_number(),
                "case {case:?}: expected a {member} timestamp, got {reported}"
            );
        }

        // The listing and the single read agree about one stored record: both report
        // the revision the recommendation is at.
        let (status, read) = get_recommendation(&router, &space, seed.recommendation_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetRecommendation, got {status} with {read}"
        );
        assert_eq!(
            read["recommendation"], reported,
            "case {case:?}: the listing and the read must report the same recommendation"
        );
    }

    // Reporting a listing changes nothing a later caller sees.
    let (_, again) = list_recommendations(&router, &space, json!({})).await;
    assert_eq!(
        again, body,
        "case repeated listing: two listings of one space must agree"
    );

    // A recommendation is reachable only through the space that holds it, so the twin
    // space reports its own row under its own ARN and nothing of the first space's.
    let (status, elsewhere) = list_recommendations(&router, &other, json!({})).await;
    assert_eq!(
        status, 200,
        "case other space: expected 200, got {status} with {elsewhere}"
    );
    assert_eq!(
        listed_ids("other space", &elsewhere),
        vec![seeds()[0].recommendation_id.to_string()],
        "case other space: expected only its own recommendation, got {elsewhere}"
    );
    assert_eq!(
        elsewhere["recommendations"][0]["agentSpaceArn"].as_str(),
        Some(agent_space_arn(&other).as_str()),
        "case other space: expected its own ARN, got {elsewhere}"
    );
}

/// `taskId`, `goalId`, `status` and `priority` each narrow the listing to the
/// recommendations whose own value is the one named, and narrow it together when
/// several are named.
#[tokio::test]
async fn each_filter_selects_the_recommendations_whose_own_value_it_names() {
    let (router, engine) = new_router();
    let (space, _) = fixture(&router, &engine, "recommendation-listing-filters").await;

    // What the fixture stores, in the order a listing reports it.
    let mut stored = seeds();
    stored.sort_by(|a, b| a.recommendation_id.cmp(b.recommendation_id));

    // Every value of each filter the fixture stores, each value of both enums, and
    // pairings across them — including pairings no stored recommendation satisfies,
    // which select none rather than failing. A task and a goal no row names are rows of
    // their own.
    let mut filters: Vec<Filter> = vec![Filter::default()];
    for task_id in [
        "task-rollout-guardrails",
        "task-capacity-review",
        "task-cost-report",
        "task-noise-reduction",
        "task-nothing-stored-under",
    ] {
        filters.push(Filter {
            task_id: Some(task_id),
            ..Filter::default()
        });
    }
    for goal_id in [
        "goal-00000000-0000-0000-0000-000000000001",
        "goal-abcdef01-2345-6789-abcd-ef0123456789",
        "goal-00000000-0000-0000-0000-00000000dead",
    ] {
        filters.push(Filter {
            goal_id: Some(goal_id),
            ..Filter::default()
        });
    }
    for status in STATUS_VALUES {
        filters.push(Filter {
            status: Some(status),
            ..Filter::default()
        });
        for priority in PRIORITY_VALUES {
            filters.push(Filter {
                status: Some(status),
                priority: Some(priority),
                ..Filter::default()
            });
        }
    }
    for priority in PRIORITY_VALUES {
        filters.push(Filter {
            priority: Some(priority),
            ..Filter::default()
        });
        filters.push(Filter {
            task_id: Some("task-rollout-guardrails"),
            status: Some("PROPOSED"),
            priority: Some(priority),
            ..Filter::default()
        });
    }
    filters.push(Filter {
        task_id: Some("task-capacity-review"),
        goal_id: Some("goal-00000000-0000-0000-0000-000000000001"),
        status: Some("ACCEPTED"),
        priority: Some("HIGH"),
    });

    for filter in filters {
        let case = format!("{filter:?}");
        let want: Vec<String> = stored
            .iter()
            .filter(|seed| filter.selects(seed))
            .map(|seed| seed.recommendation_id.to_string())
            .collect();

        let request = filter.request();
        let (code, body) = list_recommendations(&router, &space, request.clone()).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected 200, got {code} with {body}"
        );
        assert_eq!(
            listed_ids(&case, &body),
            want,
            "case {case:?}: expected exactly the recommendations the filter names, got {body}"
        );

        // The filter holds across pages too: one recommendation at a time still yields
        // exactly the recommendations the filter names.
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        for page in 0..=stored.len() {
            let mut paged = request.clone();
            paged["limit"] = json!(LIMIT_MIN);
            if let Some(token) = token.as_deref() {
                paged["nextToken"] = json!(token);
            }
            let (code, body) = list_recommendations(&router, &space, paged).await;
            assert_eq!(
                code, 200,
                "case {case:?} page {page}: expected 200, got {code} with {body}"
            );
            walked.extend(listed_ids(&case, &body));
            match body.get("nextToken").and_then(Value::as_str) {
                None => {
                    token = None;
                    break;
                }
                Some(next) => token = Some(next.to_string()),
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}: the filtered walk must reach a page carrying no token"
        );
        assert_eq!(
            walked, want,
            "case {case:?}: the filtered pages must yield exactly the recommendations the filter names"
        );
    }

    // A value outside either enum is no status or priority this service stores, and a
    // task or goal identifier outside the modelled pattern names no resource, so each
    // is refused rather than served an empty listing.
    for (member, value) in [
        ("status", "RETIRED"),
        ("status", "proposed"),
        ("priority", "CRITICAL"),
        ("priority", "high"),
        ("taskId", "task/rollout"),
        ("goalId", "goal id"),
    ] {
        let case = format!("{member}={value}");
        let (code, body) = list_recommendations(&router, &space, json!({member: value})).await;
        assert_eq!(
            code, 400,
            "case {case:?}: expected 400, got {code} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
    }
}

/// `limit` bounds a page, the token resumes exclusively after it, and walking the pages
/// yields the whole listing once.
#[tokio::test]
async fn the_listing_is_paged_by_limit_and_resumed_by_its_token() {
    let (router, engine) = new_router();
    let (space, _) = fixture(&router, &engine, "recommendation-listing-pages").await;
    let expected = expected_order();

    // The rows differ along the page size: the published minimum, sizes that divide the
    // listing and sizes that do not, exactly the stored count, one more than it, and the
    // published maximum.
    for page_size in [
        LIMIT_MIN,
        2,
        4,
        expected.len() as i64,
        expected.len() as i64 + 1,
        LIMIT_MAX,
    ] {
        let case = format!("limit={page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // Every page serves at least one recommendation, so the walk cannot run longer
        // than the listing itself; a page past that is the bug this bound catches.
        for page in 0..=expected.len() {
            let mut request = json!({"limit": page_size});
            if let Some(token) = token.as_deref() {
                request["nextToken"] = json!(token);
            }
            let (status, body) = list_recommendations(&router, &space, request).await;
            assert_eq!(
                status, 200,
                "case {case:?} page {page}: expected 200, got {status} with {body}"
            );
            let ids = listed_ids(&case, &body);
            assert!(
                ids.len() <= page_size as usize,
                "case {case:?} page {page}: expected at most {page_size} recommendations, got {}",
                ids.len()
            );
            walked.extend(ids.iter().cloned());
            match body.get("nextToken").and_then(Value::as_str) {
                None => {
                    token = None;
                    break;
                }
                Some(next) => {
                    let last = ids.last().unwrap_or_else(|| {
                        panic!("case {case:?} page {page}: a token with no recommendation")
                    });
                    assert_ne!(
                        next,
                        last.as_str(),
                        "case {case:?} page {page}: the token must be opaque, not the identifier it stopped after"
                    );
                    token = Some(next.to_string());
                }
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}: the walk must reach a page carrying no token, got {token:?}"
        );
        assert_eq!(
            walked, expected,
            "case {case:?}: the pages must yield the whole listing once, in order"
        );
        assert_eq!(
            walked.iter().collect::<BTreeSet<_>>().len(),
            walked.len(),
            "case {case:?}: no recommendation may be served twice"
        );
    }

    // A request naming no page size is served the default page, which is larger than
    // this listing — so it carries the whole of it and no token.
    let (status, body) = list_recommendations(&router, &space, json!({})).await;
    assert_eq!(
        status, 200,
        "case no limit: expected 200, got {status} with {body}"
    );
    assert_eq!(
        listed_ids("no limit", &body),
        expected,
        "case no limit: expected the whole listing, got {body}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "case no limit: the whole listing carries no token, got {body}"
    );

    // One past either published bound of `limit` is outside the modelled range, so the
    // request is refused instead of served.
    for out_of_range in [LIMIT_MIN - 1, LIMIT_MAX + 1] {
        let case = format!("limit={out_of_range}");
        let (status, body) =
            list_recommendations(&router, &space, json!({"limit": out_of_range})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
    }
}

/// A `nextToken` this service did not issue names no position in the listing, and a
/// listing addressed to an agent space the caller cannot reach fails closed.
#[tokio::test]
async fn a_token_it_did_not_issue_is_refused_and_an_unreachable_space_fails_closed() {
    let (router, engine) = new_router();
    let (space, _) = fixture(&router, &engine, "recommendation-listing-refusals").await;
    let expected = expected_order();
    let stored_id = expected
        .first()
        .cloned()
        .expect("the fixture stores at least one recommendation");

    // A token this service DID issue over this listing resumes it, which is what the
    // malformed rows below are measured against.
    let (status, page) = list_recommendations(&router, &space, json!({"limit": LIMIT_MIN})).await;
    assert_eq!(
        status, 200,
        "case issued token: expected 200, got {status} with {page}"
    );
    let issued = page["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case issued token: expected a token, got {page}"))
        .to_string();
    let (status, resumed) = list_recommendations(&router, &space, json!({"nextToken": issued})).await;
    assert_eq!(
        status, 200,
        "case issued token: expected 200, got {status} with {resumed}"
    );
    assert_eq!(
        listed_ids("issued token", &resumed),
        expected[1..].to_vec(),
        "case issued token: the cursor is exclusive, so the page resumes after the row it names, got {resumed}"
    );
    assert!(
        !listed_ids("issued token", &resumed).contains(&stored_id),
        "case issued token: the cursor is exclusive, so the recommendation it names is not served again"
    );

    // Each row satisfies the modelled length of `nextToken`, so the boundary validator
    // passes it and the handler is what refuses it: a bare word, the cursor with no
    // version marker, the cursor hex-encoded without one, the marker with nothing after
    // it, a marker followed by non-hexadecimal text, an unknown marker, a cursor that is
    // not a recommendation identifier, a cursor that is no identifier at all, and a
    // token sitting exactly on the published length bound.
    let longest = format!("v1:{}", "a".repeat(NEXT_TOKEN_MAX_LEN - "v1:".len()));
    let malformed = [
        "not-a-token".to_string(),
        stored_id.clone(),
        hex::encode(stored_id.as_bytes()),
        "v1:".to_string(),
        "v1:zzzz".to_string(),
        format!("v2:{}", hex::encode(stored_id.as_bytes())),
        format!("v1:{}", hex::encode(b"rec-not-a-uuid")),
        format!("v1:{}", hex::encode(b"goal-00000000-0000-0000-0000-000000000001")),
        format!("v1:{}", hex::encode(b"0")),
        longest,
    ];
    for case in malformed {
        let (status, body) = list_recommendations(&router, &space, json!({"nextToken": case})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            INVALID_PAGINATION_TOKEN_MESSAGE,
            "case {case:?}: unexpected refusal message"
        );
        assert!(
            body.get("fieldList").is_none(),
            "case {case:?}: a token that violates no modelled constraint reports no fieldList, got {body}"
        );
    }

    // One character past the published length bound is outside the modelled constraint,
    // so the boundary validator refuses it before the handler sees it — still a 400, by
    // the modelled constraint rather than by the token's form.
    let too_long = "a".repeat(NEXT_TOKEN_MAX_LEN + 1);
    let (status, body) = list_recommendations(&router, &space, json!({"nextToken": too_long})).await;
    assert_eq!(
        status, 400,
        "case token past its length bound: expected 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case token past its length bound: expected ValidationException, got {body}"
    );

    // A recommendation lives inside the agent space that holds it, so a listing
    // addressed to a space the caller cannot reach fails closed and names no identifier
    // at all — whether that space never existed or was deleted while holding
    // recommendations of its own, while a twin space goes on serving its own listing.
    let deleted = create_space(&router, "recommendation-listing-deleted").await;
    seed_into(&engine, &deleted, &seeds()[0]);
    let (status, body) = call(
        &router,
        "DELETE",
        &format!("/v1/agentspaces/{deleted}"),
        None,
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "case deleting a space: expected a success, got {status} with {body}"
    );
    for absent in [
        "00000000-0000-0000-0000-000000000000".to_string(),
        format!("{space}-gone"),
        deleted.clone(),
    ] {
        let (status, body) = list_recommendations(&router, &absent, json!({})).await;
        assert_eq!(
            status, 403,
            "case absent space {absent:?}: expected 403, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "AccessDeniedException",
            "case absent space {absent:?}: expected AccessDeniedException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            "Access denied",
            "case absent space {absent:?}: unexpected refusal message"
        );
    }

    // Refusing a listing stores nothing: the space still holds exactly its
    // recommendations.
    let (status, after) = list_recommendations(&router, &space, json!({})).await;
    assert_eq!(
        status, 200,
        "case after refusals: expected 200, got {status} with {after}"
    );
    assert_eq!(
        listed_ids("after refusals", &after),
        expected,
        "case after refusals: a refused listing must change nothing, got {after}"
    );
}
