// SPDX-License-Identifier: CC0-1.0

//! What `CreateThreat` STORES and `BatchGetThreats` reads back, end to end over the wire:
//! the lifecycle of a threat written under a threat model job.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against
//! a handler that answers a canned body: a value must come back out of the shared store
//! through a read before a case counts.
//!
//! The rules this suite owns:
//!
//! * a create mints an opaque identity of the threat CLASS and persists the members the
//!   caller supplied under the job they named, with the status a threat nobody has resolved
//!   carries and the actor that wrote it, so the batch read of that id reports that same
//!   record member for member;
//! * a threat is reachable only through the agent space whose job holds it, each requested
//!   id is answered once in the order it was asked for, and an id the store does not hold is
//!   reported in `notFound` rather than as a failure;
//! * a create the service cannot accept is refused with the service's own error and stores
//!   nothing: an id that resolves to no agent space or no job of it, an id that never could,
//!   a value outside a modelled enum, and a job already holding its quota of threats.
//!
//! Each case asserts its rule over a TABLE of inputs: the rows differ along which optional
//! members the create carries, the severity and the STRIDE categories it names, how many
//! entries its lists hold, how many ids a read asks for, how many resolve and how often each
//! is repeated, and which member of the create is at fault.

use std::collections::BTreeSet;
use std::sync::Arc;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Map, Value};
use service_com_amazonaws_securityagent_securityagent::ops::types::{
    STRIDE_CATEGORY_VALUES, THREAT_SEVERITY_VALUES,
};
use service_com_amazonaws_securityagent_securityagent::state::{
    service_state, ThreatRecord, AGENT_SPACE_NOT_FOUND, MAX_THREATS_PER_THREAT_MODEL_JOB,
    MAX_THREAT_LIST_ENTRIES, THREAT_ACTOR_CUSTOMER, THREAT_ID_PREFIX, THREAT_JOB_NOT_FOUND,
    THREAT_STATUS_OPEN,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, assert_uuid_body, call, emulator, emulator_on, member, ok, strings};

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role a threat model created in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModel";

/// The members of a threat that are COLLECTIONS, each reported present — as an empty array
/// when the record holds no entry of it — so a client iterates them unconditionally
/// (`smithy_query(query="shape",shape="Threat",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`).
const COLLECTION_MEMBERS: [&str; 4] = ["stride", "impactedGoal", "impactedAssets", "evidence"];

/// One row of the batch-read table: the case, the ids it asks for, the ids that must
/// resolve and the ids that must be reported not found.
type ReadRow = (&'static str, Vec<String>, Vec<String>, Vec<String>);

/// A threat model the service accepts, configured with something to analyse.
fn threat_model_request(agent_space_id: &str, title: &str) -> Value {
    json!({
        "agentSpaceId": agent_space_id,
        "title": title,
        "serviceRole": LISTED_ROLE,
        "scopeDocs": [{"s3Location": "s3://sec-agent/scope.md"}],
    })
}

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
/// job a threat of this suite is created under.
async fn start_job(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    title: &str,
    case: &str,
) -> String {
    let model = ok(
        router,
        "CreateThreatModel",
        &threat_model_request(agent_space_id, title),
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

/// A `CreateThreat` request addressed to `agent_space_id` and `threat_job_id`, carrying the
/// members of `extras`.
fn create_request(agent_space_id: &str, threat_job_id: &str, extras: &Value) -> Value {
    let mut body = Map::new();
    body.insert("agentSpaceId".to_string(), json!(agent_space_id));
    body.insert("threatJobId".to_string(), json!(threat_job_id));
    for (name, value) in extras
        .as_object()
        .expect("the extra members are a JSON object")
    {
        body.insert(name.clone(), value.clone());
    }
    Value::Object(body)
}

/// The whole 200 payload of a `BatchGetThreats` over `ids` in `agent_space_id`.
async fn batch_get(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    ids: &[String],
    case: &str,
) -> Value {
    ok(
        router,
        "BatchGetThreats",
        &json!({"agentSpaceId": agent_space_id, "threatIds": ids}),
        case,
    )
    .await
}

/// The one stored threat `threat_id` names, as `BatchGetThreats` reports it.
async fn read_threat(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_id: &str,
    case: &str,
) -> Value {
    let payload = batch_get(router, agent_space_id, &[threat_id.to_string()], case).await;
    array(&payload, "threats", case)
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the threat {threat_id} must read back: {payload}"))
}

/// A `@timestampFormat("date-time")` member as the RFC 3339 instant STRING it has to be — a
/// JSON epoch number is the restJson1 default for a timestamp carrying no format.
fn date_time(payload: &Value, name: &str, case: &str) -> DateTime {
    let value = payload
        .get(name)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {name} member, got {payload}"));
    let text = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: expected {name} as an RFC 3339 date-time string, got {value}")
    });
    DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {name} {text:?} is not an RFC 3339 date-time: {error}")
    })
}

/// RULE: a create answers from the record it persisted — the id it minted is of the threat
/// CLASS, every member the caller supplied is kept, the collections it named none of are
/// reported empty, the status is the one an unresolved threat carries, the actor is the
/// customer that wrote it, and the batch read of that id reports the SAME record.
#[tokio::test]
async fn a_created_threat_reads_back_member_for_member() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threats", "seed").await;
    let threat_job_id = start_job(&router, &agent_space_id, "threat-source", "seed").await;

    // The rows differ along which optional members the create carries and how many entries
    // its lists hold: everything the shape declares, the least the service accepts, lists
    // the caller sent empty, and one row per severity the model admits.
    let mut rows: Vec<(String, Value)> = vec![
        (
            "every member the shape declares".to_string(),
            json!({
                "title": "Unauthenticated admin route",
                "statement": "An anonymous caller reaches the admin route and changes a tenant",
                "severity": "CRITICAL",
                "comments": "raised during design review",
                "stride": ["SPOOFING", "ELEVATION_OF_PRIVILEGE"],
                "threatSource": "An anonymous internet client",
                "prerequisites": "The admin route is reachable without a session",
                "threatAction": "Call the admin route directly",
                "threatImpact": "Tenant configuration is changed",
                "impactedGoal": ["CONFIDENTIALITY", "INTEGRITY"],
                "impactedAssets": ["tenant-config", "audit-log", "session-store"],
                "anchor": {"kind": "process", "id": "admin-api", "packageId": "pkg-7"},
                "evidence": [
                    {"packageId": "pkg-7", "path": "src/admin/routes.rs"},
                    {"packageId": "pkg-7", "path": "src/admin/auth.rs"},
                ],
                "recommendation": "Require an authenticated session on every admin route",
            }),
        ),
        (
            "only the members the create requires".to_string(),
            json!({}),
        ),
        (
            "lists the caller sent empty".to_string(),
            json!({
                "title": "Empty lists",
                "stride": [],
                "impactedGoal": [],
                "impactedAssets": [],
                "evidence": [],
            }),
        ),
        (
            "one STRIDE category and one evidence file".to_string(),
            json!({
                "statement": "A request is replayed against the ingest endpoint",
                "stride": ["REPUDIATION"],
                "evidence": [{"packageId": "pkg-1", "path": "src/ingest.rs"}],
            }),
        ),
    ];
    // A list exactly AT the ceiling a threat's lists carry is accepted and kept whole; one
    // entry past it is refused by `a_create_the_service_refuses_stores_nothing`.
    rows.push((
        "lists filled to the ceiling".to_string(),
        json!({
            "title": "At the ceiling",
            "impactedAssets": (0..MAX_THREAT_LIST_ENTRIES)
                .map(|entry| format!("asset-{entry}"))
                .collect::<Vec<String>>(),
            "evidence": (0..MAX_THREAT_LIST_ENTRIES)
                .map(|entry| json!({"packageId": "pkg-1", "path": format!("src/f{entry}.rs")}))
                .collect::<Vec<Value>>(),
        }),
    ));
    // One row per `ThreatSeverity` the model admits, read off the model's own generated
    // value set rather than a second copy of it, so a severity this suite never spelled out
    // is covered too.
    for severity in THREAT_SEVERITY_VALUES {
        rows.push((
            format!("a threat of {severity} severity"),
            json!({"title": format!("{severity} finding"), "severity": severity}),
        ));
    }
    // The same for `StrideCategory`: a threat carrying exactly one category, for each the
    // model admits.
    for category in STRIDE_CATEGORY_VALUES {
        rows.push((
            format!("a threat classified {category}"),
            json!({"title": format!("{category} finding"), "stride": [category]}),
        ));
    }

    let mut minted = BTreeSet::new();
    for (case, extras) in &rows {
        let case = case.as_str();
        let request = create_request(&agent_space_id, &threat_job_id, extras);
        let created = ok(&router, "CreateThreat", &request, case).await;

        // The identity is the threat class's own form over a body that carries no text from
        // the request, and it is fresh on every call.
        let threat_id = member(&created, "threatId")
            .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatId: {created}"));
        let body = threat_id.strip_prefix(THREAT_ID_PREFIX).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a threatId carrying the {THREAT_ID_PREFIX:?} prefix, \
                 got {threat_id:?}"
            )
        });
        assert_uuid_body(body, case, "threatId");
        assert!(
            minted.insert(threat_id.clone()),
            "case {case:?}: the threatId {threat_id:?} was already handed out"
        );

        // The job the threat was created under, and the members only the service assigns.
        assert_eq!(
            member(&created, "threatJobId").as_deref(),
            Some(threat_job_id.as_str()),
            "case {case:?}: expected the threat to belong to the job it was created under, \
             got {created}"
        );
        assert_eq!(
            member(&created, "status").as_deref(),
            Some(THREAT_STATUS_OPEN),
            "case {case:?}: expected a threat nothing has resolved to be {THREAT_STATUS_OPEN}, \
             got {created}"
        );
        for actor in ["createdBy", "updatedBy"] {
            assert_eq!(
                member(&created, actor).as_deref(),
                Some(THREAT_ACTOR_CUSTOMER),
                "case {case:?}: expected {actor} to be {THREAT_ACTOR_CUSTOMER} on a threat the \
                 customer wrote, got {created}"
            );
        }
        let created_at = date_time(&created, "createdAt", case);
        let updated_at = date_time(&created, "updatedAt", case);
        assert_eq!(
            created_at, updated_at,
            "case {case:?}: expected one instant on a record nothing has updated, got \
             {created_at:?} and {updated_at:?}"
        );

        // Every member the request supplied comes back unchanged, and every collection is
        // reported present — empty when the request named no entry of it.
        for (name, value) in extras.as_object().expect("the extras are an object") {
            assert_eq!(
                created.get(name),
                Some(value),
                "case {case:?}: expected {name} to come back as it was supplied, got {created}"
            );
        }
        for name in COLLECTION_MEMBERS {
            let reported = array(&created, name, case);
            let supplied = extras.get(name).and_then(Value::as_array);
            assert_eq!(
                &reported,
                supplied.unwrap_or(&Vec::new()),
                "case {case:?}: expected {name} to report the entries the request carried, \
                 got {created}"
            );
        }

        // The read is what makes the record the STORE's: it is answered from the persisted
        // threat through the same projection, so it matches the create member for member.
        let read = read_threat(&router, &agent_space_id, &threat_id, case).await;
        assert_eq!(
            read, created,
            "case {case:?}: expected the read of {threat_id} to report the record the create \
             persisted, got {read}"
        );
    }
}

/// RULE: a batch read answers each requested id ONCE, in the order it was asked for, from
/// the record the store holds for the agent space the request names; an id that space holds
/// no threat under — one nothing created, or one of ANOTHER space — is reported in
/// `notFound` rather than as a failure of the call.
#[tokio::test]
async fn a_batch_read_answers_every_requested_id_exactly_once() {
    let router = emulator();
    let held = create_agent_space(&router, "threats-held", "seed").await;
    let other = create_agent_space(&router, "threats-other", "seed").await;
    let held_job = start_job(&router, &held, "held-source", "seed").await;
    let other_job = start_job(&router, &other, "other-source", "seed").await;

    let mut ids = Vec::new();
    for title in ["first", "second"] {
        let created = ok(
            &router,
            "CreateThreat",
            &create_request(&held, &held_job, &json!({"title": title})),
            "seed",
        )
        .await;
        ids.push(member(&created, "threatId").expect("the create returned a threatId"));
    }
    let foreign = ok(
        &router,
        "CreateThreat",
        &create_request(&other, &other_job, &json!({"title": "foreign"})),
        "seed",
    )
    .await;
    let foreign_id = member(&foreign, "threatId").expect("the create returned a threatId");
    let unknown = format!("{THREAT_ID_PREFIX}00000000-0000-4000-8000-000000000000");

    // The rows differ along how many ids a read asks for, how many of them resolve, how
    // often each is repeated, and whose space holds the threat an id names.
    let rows: Vec<ReadRow> = vec![
        (
            "one id the space holds",
            vec![ids[0].clone()],
            vec![ids[0].clone()],
            Vec::new(),
        ),
        (
            "several ids, answered in the order they were asked for",
            vec![ids[1].clone(), ids[0].clone()],
            vec![ids[1].clone(), ids[0].clone()],
            Vec::new(),
        ),
        (
            "a repeated id is answered once",
            vec![
                ids[0].clone(),
                ids[0].clone(),
                ids[1].clone(),
                ids[0].clone(),
            ],
            vec![ids[0].clone(), ids[1].clone()],
            Vec::new(),
        ),
        (
            "an id nothing created",
            vec![unknown.clone()],
            Vec::new(),
            vec![unknown.clone()],
        ),
        (
            "a repeated unknown id is reported once",
            vec![unknown.clone(), unknown.clone()],
            Vec::new(),
            vec![unknown.clone()],
        ),
        (
            "known and unknown ids in one request",
            vec![ids[0].clone(), unknown.clone(), ids[1].clone()],
            vec![ids[0].clone(), ids[1].clone()],
            vec![unknown.clone()],
        ),
        (
            "a threat of another agent space",
            vec![foreign_id.clone()],
            Vec::new(),
            vec![foreign_id.clone()],
        ),
        ("no ids at all", Vec::new(), Vec::new(), Vec::new()),
    ];

    for (case, requested, resolved, missing) in rows {
        let payload = batch_get(&router, &held, &requested, case).await;
        let reported: Vec<String> = array(&payload, "threats", case)
            .iter()
            .map(|threat| {
                member(threat, "threatId").unwrap_or_else(|| {
                    panic!("case {case:?}: a threats entry carries no threatId: {threat}")
                })
            })
            .collect();
        assert_eq!(
            reported, resolved,
            "case {case:?}: expected the read to resolve {resolved:?}, got {payload}"
        );
        assert_eq!(
            strings(&payload, "notFound", case),
            missing,
            "case {case:?}: expected {missing:?} to be reported not found, got {payload}"
        );
    }
}

/// RULE: a create the service cannot accept is refused with the service's own error — an id
/// that never could name a resource and a value outside a modelled enum are bad requests, an
/// id that names no agent space or no job OF that space is a missing resource — and nothing
/// is written, so no threat exists for a create that was refused.
#[tokio::test]
async fn a_create_the_service_refuses_stores_nothing() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    let agent_space_id = create_agent_space(&router, "threat-refusals", "seed").await;
    let other = create_agent_space(&router, "threat-refusals-other", "seed").await;
    let threat_job_id = start_job(&router, &agent_space_id, "refusal-source", "seed").await;
    let other_job = start_job(&router, &other, "other-source", "seed").await;
    let unknown_job = "tj-00000000-0000-4000-8000-000000000000";

    // The sentence every member-level refusal of this service states, for the member `path`
    // and the constraint it failed.
    let member_refusal = |path: &str, violation: &str| {
        format!(
            "1 validation error detected: value for '{path}' failed to satisfy constraint: \
             {violation}"
        )
    };
    // The sentence the centralized validating walk states for a value outside a modelled
    // enum: it quotes the value, names the member it sat on, and lists the value set in the
    // MODEL's own member order — `CRITICAL, HIGH, MEDIUM, LOW, INFO` for `ThreatSeverity` and
    // the six STRIDE categories in their declared order
    // (`smithy_query(query="shape",shape="ThreatSeverity,StrideCategory",
    // model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`).
    let enum_refusal = |value: &str, path: &str, allowed: &[&str]| {
        format!(
            "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
             constraint: Member must satisfy enum value set: [{}]",
            allowed.join(", ")
        )
    };    let modelled_severities = ["CRITICAL", "HIGH", "MEDIUM", "LOW", "INFO"];
    let modelled_stride = [
        "SPOOFING",
        "TAMPERING",
        "REPUDIATION",
        "INFORMATION_DISCLOSURE",
        "DENIAL_OF_SERVICE",
        "ELEVATION_OF_PRIVILEGE",
    ];
    // One entry past the ceiling a list of a threat may carry, as the two kinds of list the
    // create writes: strings, and the evidence structures.
    let past_the_ceiling: Vec<String> = (0..=MAX_THREAT_LIST_ENTRIES)
        .map(|entry| format!("asset-{entry}"))
        .collect();
    let evidence_past_the_ceiling: Vec<Value> = (0..=MAX_THREAT_LIST_ENTRIES)
        .map(|entry| json!({"packageId": "pkg-1", "path": format!("src/file-{entry}.rs")}))
        .collect();
    let list_violation = format!("member must have at most {MAX_THREAT_LIST_ENTRIES} items");

    // The rows differ along which member of the create is at fault and what is wrong with
    // it: an id that can name nothing, an id that names nothing HERE, and a value outside
    // the set its shape admits.
    let rows: Vec<(&str, Value, u16, &str, String)> = vec![
        (
            "an empty agentSpaceId",
            json!({"agentSpaceId": "", "threatJobId": threat_job_id}),
            400,
            "ValidationException",
            member_refusal("agentSpaceId", "member must not be empty"),
        ),
        (
            "an empty threatJobId",
            json!({"agentSpaceId": agent_space_id, "threatJobId": ""}),
            400,
            "ValidationException",
            member_refusal("threatJobId", "member must not be empty"),
        ),
        (
            "an agentSpaceId that names no agent space",
            json!({"agentSpaceId": "as-00000000-0000-4000-8000-000000000000",
                   "threatJobId": threat_job_id}),
            404,
            "ResourceNotFoundException",
            AGENT_SPACE_NOT_FOUND.to_string(),
        ),
        (
            "a threatJobId nothing started",
            json!({"agentSpaceId": agent_space_id, "threatJobId": unknown_job}),
            404,
            "ResourceNotFoundException",
            THREAT_JOB_NOT_FOUND.to_string(),
        ),
        (
            "a job of another agent space",
            json!({"agentSpaceId": agent_space_id, "threatJobId": other_job}),
            404,
            "ResourceNotFoundException",
            THREAT_JOB_NOT_FOUND.to_string(),
        ),
        (
            "a severity outside the enum",
            json!({"agentSpaceId": agent_space_id, "threatJobId": threat_job_id,
                   "severity": "SEVERE"}),
            400,
            "ValidationException",
            enum_refusal("SEVERE", "severity", &modelled_severities),
        ),
        (
            "a STRIDE category outside the enum",
            json!({"agentSpaceId": agent_space_id, "threatJobId": threat_job_id,
                   "stride": ["SPOOFING", "SOCIAL_ENGINEERING"]}),
            400,
            "ValidationException",
            // An entry of a list is named by its position in the list and the member it sat
            // on, one-based, which is how the walk reports an entry rather than a member.
            enum_refusal("SOCIAL_ENGINEERING", "stride.2.member", &modelled_stride),
        ),
        (
            "more impacted assets than one threat may carry",
            json!({"agentSpaceId": agent_space_id, "threatJobId": threat_job_id,
                   "impactedAssets": past_the_ceiling}),
            400,
            "ValidationException",
            member_refusal("impactedAssets", &list_violation),
        ),
        (
            "more evidence files than one threat may carry",
            json!({"agentSpaceId": agent_space_id, "threatJobId": threat_job_id,
                   "evidence": evidence_past_the_ceiling}),
            400,
            "ValidationException",
            member_refusal("evidence", &list_violation),
        ),
    ];

    for (case, request, status, code, message) in rows {
        let answer = call(&router, "CreateThreat", &request).await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, code,
            "case {case:?}: expected {code}, got {}",
            answer.body
        );
        assert_eq!(
            member(&answer.body, "message").as_deref(),
            Some(message.as_str()),
            "case {case:?}: expected the refusal to state {message:?}, got {}",
            answer.body
        );
    }

    // Nothing a refused create named was written: the store holds no threat at all, so no
    // later read, batch or listing can report one.
    let state = service_state(&*engine).expect("the service store is reachable");
    let stored = state.lock().threats.len();
    assert_eq!(
        stored, 0,
        "expected a refused create to store nothing, the store holds {stored} threat(s)"
    );
}

/// RULE: how many threats ONE threat model job holds is bounded; past the quota a create is
/// refused with the service's own quota error and stores nothing, while another job of the
/// same agent space still accepts one — the ceiling is the JOB's, not the account's.
#[tokio::test]
async fn a_job_holding_its_quota_of_threats_refuses_another() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    let agent_space_id = create_agent_space(&router, "threat-quota", "seed").await;
    let full_job = start_job(&router, &agent_space_id, "full-source", "seed").await;
    let spare_job = start_job(&router, &agent_space_id, "spare-source", "seed").await;

    // One threat written over the wire, then the job filled to its ceiling with copies of
    // that same stored record under fresh ids: the quota is about how many records a job
    // holds, so filling the store is what the rule is stated over, and driving a thousand
    // creates through the wire would only make the case slower.
    let seeded = ok(
        &router,
        "CreateThreat",
        &create_request(&agent_space_id, &full_job, &json!({"title": "seed"})),
        "seed",
    )
    .await;
    let seed_id = member(&seeded, "threatId").expect("the create returned a threatId");
    {
        let state = service_state(&*engine).expect("the service store is reachable");
        let mut state = state.lock();
        let template: ThreatRecord = state.threats[&seed_id].clone();
        for filler in 1..MAX_THREATS_PER_THREAT_MODEL_JOB {
            let mut record = template.clone();
            record.threat_id = format!("{THREAT_ID_PREFIX}filler-{filler}");
            state.threats.insert(record.threat_id.clone(), record);
        }
    }

    let answer = call(
        &router,
        "CreateThreat",
        &create_request(&agent_space_id, &full_job, &json!({"title": "one too many"})),
    )
    .await;
    assert_eq!(
        answer.status, 402,
        "case \"the job holds its quota\": expected the quota refusal, got {} ({}) with {}",
        answer.status, answer.error_code, answer.body
    );
    assert_eq!(
        answer.error_code, "ServiceQuotaExceededException",
        "case \"the job holds its quota\": expected the service's quota error, got {}",
        answer.body
    );
    assert_eq!(
        member(&answer.body, "message").as_deref(),
        Some(
            format!(
                "The request would exceed the maximum number of threats \
                 ({MAX_THREATS_PER_THREAT_MODEL_JOB}) for this threat model job"
            )
            .as_str()
        ),
        "case \"the job holds its quota\": expected the refusal to state the ceiling, got {}",
        answer.body
    );
    assert_eq!(
        service_state(&*engine)
            .expect("the service store is reachable")
            .lock()
            .threat_count(&full_job),
        MAX_THREATS_PER_THREAT_MODEL_JOB,
        "case \"the job holds its quota\": expected the refused create to store nothing"
    );

    // The ceiling bounds the job, so a sibling job of the same agent space is unaffected —
    // and the threat it accepts reads back out of the store.
    let created = ok(
        &router,
        "CreateThreat",
        &create_request(&agent_space_id, &spare_job, &json!({"title": "sibling"})),
        "a sibling job of the same space",
    )
    .await;
    let threat_id =
        member(&created, "threatId").expect("the sibling create returned a threatId");
    let read = read_threat(
        &router,
        &agent_space_id,
        &threat_id,
        "a sibling job of the same space",
    )
    .await;
    assert_eq!(
        member(&read, "threatJobId").as_deref(),
        Some(spare_job.as_str()),
        "case \"a sibling job of the same space\": expected the threat to belong to the \
         sibling job, got {read}"
    );
}
