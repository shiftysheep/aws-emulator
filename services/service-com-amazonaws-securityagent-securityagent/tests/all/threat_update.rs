// SPDX-License-Identifier: CC0-1.0

//! What `UpdateThreat` WRITES onto a stored threat, end to end over the wire: the one record
//! `CreateThreat` left, rewritten member by member and read back through `BatchGetThreats`
//! and through the listing of the job that holds it.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against a
//! handler that answers a canned body: a value must come back out of the shared store
//! through a read before a case counts.
//!
//! The rules this suite owns:
//!
//! * an update writes the members the request NAMES onto the one stored threat, leaves every
//!   member it does not name as the last write left it, and moves the instant the record was
//!   last written without moving the instant it was created — so the batch read of that
//!   threat and the listing of its job both report the updated record;
//! * an update the service cannot accept is refused with the service's own error and writes
//!   nothing: an id that resolves to no agent space or to no threat of it, an id that never
//!   could, a value outside a modelled enum, and a list past the ceiling a threat's lists
//!   carry.
//!
//! Each case asserts its rule over a TABLE of inputs: the rows differ along which members the
//! update carries, the status and the severity it names, how many entries its lists hold,
//! whether a collection is replaced, emptied or left alone, and which member is at fault.

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Map, Value};
use service_com_amazonaws_securityagent_securityagent::ops::types::{
    THREAT_SEVERITY_VALUES, THREAT_STATUS_VALUES,
};
use service_com_amazonaws_securityagent_securityagent::state::{
    AGENT_SPACE_NOT_FOUND, MAX_THREAT_LIST_ENTRIES, THREAT_ACTOR_CUSTOMER, THREAT_NOT_FOUND,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, call, emulator, member, ok};

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role a threat model created in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModel";

/// The members of a threat an UPDATE may rewrite: every member `UpdateThreatInput` declares
/// beside the two ids it addresses the record by
/// (`smithy_query(query="operation",operation="UpdateThreat",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`).
const WRITABLE_MEMBERS: [&str; 14] = [
    "title",
    "statement",
    "severity",
    "status",
    "comments",
    "threatSource",
    "prerequisites",
    "threatAction",
    "threatImpact",
    "impactedGoal",
    "impactedAssets",
    "anchor",
    "evidence",
    "recommendation",
];

/// The members of a threat NO update of it names, so the ones a stored threat keeps across
/// every update: its identity, the job that holds it, the categories and the actor and
/// instant of its creation.
const IMMUTABLE_MEMBERS: [&str; 5] = [
    "threatId",
    "threatJobId",
    "stride",
    "createdBy",
    "createdAt",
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

/// A threat the suite then updates, carrying every member a create of one accepts, as the
/// whole 200 payload of the create.
async fn create_threat(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_job_id: &str,
    case: &str,
) -> Value {
    ok(
        router,
        "CreateThreat",
        &json!({
            "agentSpaceId": agent_space_id,
            "threatJobId": threat_job_id,
            "title": "Unauthenticated admin route",
            "statement": "An anonymous caller reaches the admin route and changes a tenant",
            "severity": "HIGH",
            "comments": "raised during design review",
            "stride": ["SPOOFING", "ELEVATION_OF_PRIVILEGE"],
            "threatSource": "An anonymous internet client",
            "prerequisites": "The admin route is reachable without a session",
            "threatAction": "Call the admin route directly",
            "threatImpact": "Tenant configuration is changed",
            "impactedGoal": ["CONFIDENTIALITY", "INTEGRITY"],
            "impactedAssets": ["tenant-config", "audit-log"],
            "anchor": {"kind": "process", "id": "admin-api", "packageId": "pkg-7"},
            "evidence": [{"packageId": "pkg-7", "path": "src/admin/routes.rs"}],
            "recommendation": "Require an authenticated session on every admin route",
        }),
        case,
    )
    .await
}

/// An `UpdateThreat` request addressed to `agent_space_id` and `threat_id`, carrying the
/// members of `extras`.
fn update_request(agent_space_id: &str, threat_id: &str, extras: &Value) -> Value {
    let mut body = Map::new();
    body.insert("agentSpaceId".to_string(), json!(agent_space_id));
    body.insert("threatId".to_string(), json!(threat_id));
    for (name, value) in extras
        .as_object()
        .expect("the extra members are a JSON object")
    {
        body.insert(name.clone(), value.clone());
    }
    Value::Object(body)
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
        .unwrap_or_else(|| panic!("case {case:?}: the threat {threat_id} must read back: {payload}"))
}

/// The summary `ListThreats` reports for `threat_id` in the job that holds it.
async fn listed_threat(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_job_id: &str,
    threat_id: &str,
    case: &str,
) -> Value {
    let payload = ok(
        router,
        "ListThreats",
        &json!({"agentSpaceId": agent_space_id, "threatJobId": threat_job_id}),
        case,
    )
    .await;
    array(&payload, "threats", case)
        .into_iter()
        .find(|summary| member(summary, "threatId").as_deref() == Some(threat_id))
        .unwrap_or_else(|| panic!("case {case:?}: the listing must report the threat {threat_id}"))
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

/// The rows of the write table: the case, and the members the update carries.
fn write_rows() -> Vec<(String, Value)> {
    let mut rows: Vec<(String, Value)> = vec![
        (
            "every member an update may rewrite".to_string(),
            json!({
                "title": "Admin route reachable without a session",
                "statement": "A caller with no session changes another tenant's configuration",
                "severity": "LOW",
                "status": "DISMISSED",
                "comments": "accepted risk, compensating control in the gateway",
                "threatSource": "A partner network client",
                "prerequisites": "The gateway forwards the route unauthenticated",
                "threatAction": "Replay a captured admin call",
                "threatImpact": "Another tenant's configuration is rewritten",
                "impactedGoal": ["AVAILABILITY"],
                "impactedAssets": ["gateway-config"],
                "anchor": {"kind": "dataflow", "id": "gateway-admin", "packageId": "pkg-9"},
                "evidence": [
                    {"packageId": "pkg-9", "path": "src/gateway/forward.rs"},
                    {"packageId": "pkg-9", "path": "src/gateway/admin.rs"},
                ],
                "recommendation": "Terminate the session at the gateway",
            }),
        ),
        (
            "one scalar member only".to_string(),
            json!({"comments": "re-opened after the pentest"}),
        ),
        (
            "no member beyond the ids that address the record".to_string(),
            json!({}),
        ),
        (
            "collections the caller emptied".to_string(),
            json!({"impactedGoal": [], "impactedAssets": [], "evidence": []}),
        ),
        (
            "an anchor replaced and nothing else".to_string(),
            json!({"anchor": {"kind": "store", "id": "tenant-table"}}),
        ),
    ];
    // A list exactly AT the ceiling a threat's lists carry is accepted and kept whole; one
    // entry past it is refused by `an_update_the_service_refuses_writes_nothing`.
    rows.push((
        "lists filled to the ceiling".to_string(),
        json!({
            "impactedAssets": (0..MAX_THREAT_LIST_ENTRIES)
                .map(|entry| format!("asset-{entry}"))
                .collect::<Vec<String>>(),
            "evidence": (0..MAX_THREAT_LIST_ENTRIES)
                .map(|entry| json!({"packageId": "pkg-1", "path": format!("src/f{entry}.rs")}))
                .collect::<Vec<Value>>(),
        }),
    ));
    // One row per `ThreatStatus` and per `ThreatSeverity` the model admits, read off the
    // model's own generated value sets rather than a second copy of them, so a value this
    // suite never spelled out is covered too.
    for status in THREAT_STATUS_VALUES {
        rows.push((
            format!("a threat moved to {status}"),
            json!({"status": status, "comments": format!("moved to {status}")}),
        ));
    }
    for severity in THREAT_SEVERITY_VALUES {
        rows.push((
            format!("a threat re-rated {severity}"),
            json!({"severity": severity, "title": format!("{severity} finding")}),
        ));
    }
    rows
}

/// RULE: an update writes the members the request NAMES onto the one stored threat, leaves
/// every member it does not name as the last write left it, keeps the record's identity, its
/// job, its categories and the actor and instant of its creation, and reports the actor that
/// last wrote it — so the batch read of the threat and the listing of its job report that
/// same record, member for member.
#[tokio::test]
async fn an_update_writes_the_members_it_names_and_reads_back_member_for_member() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-updates", "seed").await;
    let threat_job_id = start_job(&router, &agent_space_id, "threat-source", "seed").await;

    for (case, extras) in &write_rows() {
        let case = case.as_str();
        // Each row updates a threat of its own, so a row can only be passed by the write it
        // drove rather than by one an earlier row left behind.
        let created = create_threat(&router, &agent_space_id, &threat_job_id, case).await;
        let threat_id = member(&created, "threatId")
            .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatId: {created}"));

        let request = update_request(&agent_space_id, &threat_id, extras);
        let updated = ok(&router, "UpdateThreat", &request, case).await;

        // Every member the request named carries the value it sent.
        let written = extras.as_object().expect("the row's members are an object");
        for (name, value) in written {
            assert_eq!(
                updated.get(name),
                Some(value),
                "case {case:?}: expected the update to write {name} as {value}, got {updated}"
            );
        }
        // Every member it did NOT name is what the create left on the record.
        for name in WRITABLE_MEMBERS
            .iter()
            .filter(|name| !written.contains_key(**name))
        {
            assert_eq!(
                updated.get(*name),
                created.get(*name),
                "case {case:?}: expected the update to leave {name} as the create left it, \
                 got {updated}"
            );
        }
        // No update of a threat names its identity, its job, its categories or the actor and
        // instant of its creation, so each stays exactly what the create reported.
        for name in IMMUTABLE_MEMBERS {
            assert_eq!(
                updated.get(name),
                created.get(name),
                "case {case:?}: expected {name} to survive the update unchanged, got {updated}"
            );
        }
        // The customer wrote this record, and it was last written no earlier than it was
        // created.
        assert_eq!(
            member(&updated, "updatedBy").as_deref(),
            Some(THREAT_ACTOR_CUSTOMER),
            "case {case:?}: expected the customer to be the actor that last wrote the threat, \
             got {updated}"
        );
        let created_at = date_time(&updated, "createdAt", case);
        let updated_at = date_time(&updated, "updatedAt", case);
        assert!(
            updated_at >= created_at,
            "case {case:?}: expected updatedAt {updated_at:?} to be no earlier than createdAt \
             {created_at:?}"
        );

        // The response is the stored record: the batch read of that id reports it member for
        // member, so nothing here was answered out of the request alone.
        let read_back = read_threat(&router, &agent_space_id, &threat_id, case).await;
        assert_eq!(
            read_back, updated,
            "case {case:?}: expected the batch read to report the record the update answered \
             from, got {read_back}"
        );
        // And so does the listing of the job that holds it, narrowed to the summary members.
        let summary = listed_threat(&router, &agent_space_id, &threat_job_id, &threat_id, case)
            .await;
        for name in [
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
        ] {
            assert_eq!(
                summary.get(name),
                updated.get(name),
                "case {case:?}: expected the listing to report {name} as the update left it, \
                 got {summary}"
            );
        }
    }
}

/// RULE: successive updates of one threat each write onto the SAME record, so the last write
/// of a member is what a read reports and a member no later update named keeps the value an
/// earlier one wrote.
#[tokio::test]
async fn successive_updates_accumulate_on_the_one_record() {
    let router = emulator();
    let case = "successive updates of one threat";
    let agent_space_id = create_agent_space(&router, "threat-update-sequence", case).await;
    let threat_job_id = start_job(&router, &agent_space_id, "threat-source", case).await;
    let created = create_threat(&router, &agent_space_id, &threat_job_id, case).await;
    let threat_id = member(&created, "threatId")
        .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatId: {created}"));

    // Each step names one member and leaves the rest alone; after the last one the record has
    // to carry the latest value of every member any step wrote.
    let steps = [
        json!({"severity": "LOW"}),
        json!({"status": "DISMISSED"}),
        json!({"comments": "closed by the application team"}),
        json!({"severity": "MEDIUM"}),
    ];
    let mut previous_updated_at = date_time(&created, "updatedAt", case);
    for (index, extras) in steps.iter().enumerate() {
        let step = format!("{case}, step {index}");
        let updated = ok(
            &router,
            "UpdateThreat",
            &update_request(&agent_space_id, &threat_id, extras),
            &step,
        )
        .await;
        let updated_at = date_time(&updated, "updatedAt", &step);
        assert!(
            updated_at >= previous_updated_at,
            "case {step:?}: expected updatedAt {updated_at:?} to be no earlier than the one the \
             previous write left, {previous_updated_at:?}"
        );
        previous_updated_at = updated_at;
    }

    let read_back = read_threat(&router, &agent_space_id, &threat_id, case).await;
    for (name, expected) in [
        ("severity", "MEDIUM"),
        ("status", "DISMISSED"),
        ("comments", "closed by the application team"),
    ] {
        assert_eq!(
            member(&read_back, name).as_deref(),
            Some(expected),
            "case {case:?}: expected {name} to be the last value written for it, got {read_back}"
        );
    }
    // A member no step named is still what the create left on the record.
    assert_eq!(
        read_back.get("statement"),
        created.get("statement"),
        "case {case:?}: expected the statement no update named to survive, got {read_back}"
    );
}

/// RULE: an update the service cannot accept is refused with the service's own error — an id
/// that resolves to nothing is HTTP 404 `ResourceNotFoundException` with the sentence its
/// resource class states, an id or a value the service cannot accept is HTTP 400
/// `ValidationException` naming the member — and the stored threat is left exactly as it was.
#[tokio::test]
async fn an_update_the_service_refuses_writes_nothing() {
    let router = emulator();
    let case = "refusal fixtures";
    let agent_space_id = create_agent_space(&router, "threat-update-refusals", case).await;
    let threat_job_id = start_job(&router, &agent_space_id, "threat-source", case).await;
    let created = create_threat(&router, &agent_space_id, &threat_job_id, case).await;
    let threat_id = member(&created, "threatId")
        .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatId: {created}"));
    // A SECOND agent space, holding a threat of its own: a threat is reachable only through
    // the space whose job holds it, so the one space's id cannot address the other's threat.
    let other_space_id = create_agent_space(&router, "threat-update-other-space", case).await;
    let other_job_id = start_job(&router, &other_space_id, "other-source", case).await;
    let other_threat = create_threat(&router, &other_space_id, &other_job_id, case).await;
    let other_threat_id = member(&other_threat, "threatId")
        .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatId"));

    // Each row: the case, the whole request body, the HTTP status and the wire error code it
    // must answer, and the message the refusal has to state (empty when the row asserts only
    // the member the `ValidationException` names).
    let rows: Vec<(String, Value, u16, &str, String)> = vec![
        (
            "an agentSpaceId no account holds".to_string(),
            update_request("as-00000000-0000-4000-8000-000000000000", &threat_id, &json!({"status": "RESOLVED"})),
            404,
            "ResourceNotFoundException",
            AGENT_SPACE_NOT_FOUND.to_string(),
        ),
        (
            "a threatId the space does not hold".to_string(),
            update_request(&agent_space_id, "t-00000000-0000-4000-8000-000000000000", &json!({"status": "RESOLVED"})),
            404,
            "ResourceNotFoundException",
            THREAT_NOT_FOUND.to_string(),
        ),
        (
            "a threat of ANOTHER agent space".to_string(),
            update_request(&agent_space_id, &other_threat_id, &json!({"status": "RESOLVED"})),
            404,
            "ResourceNotFoundException",
            THREAT_NOT_FOUND.to_string(),
        ),
        (
            "an empty agentSpaceId".to_string(),
            update_request("", &threat_id, &json!({"status": "RESOLVED"})),
            400,
            "ValidationException",
            String::new(),
        ),
        (
            "an empty threatId".to_string(),
            update_request(&agent_space_id, "", &json!({"status": "RESOLVED"})),
            400,
            "ValidationException",
            String::new(),
        ),
        (
            "a status outside the modelled value set".to_string(),
            update_request(&agent_space_id, &threat_id, &json!({"status": "CLOSED"})),
            400,
            "ValidationException",
            String::new(),
        ),
        (
            "a severity outside the modelled value set".to_string(),
            update_request(&agent_space_id, &threat_id, &json!({"severity": "SEVERE"})),
            400,
            "ValidationException",
            String::new(),
        ),
        (
            "impactedAssets one entry past the ceiling".to_string(),
            update_request(
                &agent_space_id,
                &threat_id,
                &json!({
                    "impactedAssets": (0..=MAX_THREAT_LIST_ENTRIES)
                        .map(|entry| format!("asset-{entry}"))
                        .collect::<Vec<String>>(),
                }),
            ),
            400,
            "ValidationException",
            String::new(),
        ),
        (
            "impactedGoal one entry past the ceiling".to_string(),
            update_request(
                &agent_space_id,
                &threat_id,
                &json!({
                    "impactedGoal": (0..=MAX_THREAT_LIST_ENTRIES)
                        .map(|entry| format!("goal-{entry}"))
                        .collect::<Vec<String>>(),
                }),
            ),
            400,
            "ValidationException",
            String::new(),
        ),
        (
            "evidence one entry past the ceiling".to_string(),
            update_request(
                &agent_space_id,
                &threat_id,
                &json!({
                    "evidence": (0..=MAX_THREAT_LIST_ENTRIES)
                        .map(|entry| json!({"packageId": "pkg-1", "path": format!("src/f{entry}.rs")}))
                        .collect::<Vec<Value>>(),
                }),
            ),
            400,
            "ValidationException",
            String::new(),
        ),
    ];

    let before = read_threat(&router, &agent_space_id, &threat_id, case).await;
    for (row, request, status, error_code, message) in &rows {
        let row = row.as_str();
        let answer = call(&router, "UpdateThreat", request).await;
        assert_eq!(
            answer.status, *status,
            "case {row:?}: expected HTTP {status}, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, *error_code,
            "case {row:?}: expected {error_code}, got {} with {}",
            answer.error_code, answer.body
        );
        if !message.is_empty() {
            assert_eq!(
                member(&answer.body, "message").as_deref(),
                Some(message.as_str()),
                "case {row:?}: expected the refusal to state {message:?}, got {}",
                answer.body
            );
        }

        // The refused call wrote nothing: the stored threat is exactly what it was before any
        // of these rows ran.
        let after = read_threat(&router, &agent_space_id, &threat_id, row).await;
        assert_eq!(
            after, before,
            "case {row:?}: expected the refused update to leave the stored threat unchanged, \
             got {after}"
        );
    }

    // And the threat of the other space, which one row addressed through the wrong space, is
    // untouched too.
    let other_after = read_threat(&router, &other_space_id, &other_threat_id, case).await;
    assert_eq!(
        other_after, other_threat,
        "case {case:?}: expected a threat addressed through the wrong agent space to be left \
         alone, got {other_after}"
    );
}

/// RULE: the refusal of an id a threat update names comes with the member path a client
/// reads, so a `ValidationException` for an empty id carries that member in its `fieldList`.
#[tokio::test]
async fn an_empty_id_names_the_member_at_fault() {
    let router = emulator();
    let case = "an empty id names the member";
    let agent_space_id = create_agent_space(&router, "threat-update-field-list", case).await;
    let threat_job_id = start_job(&router, &agent_space_id, "threat-source", case).await;
    let created = create_threat(&router, &agent_space_id, &threat_job_id, case).await;
    let threat_id = member(&created, "threatId")
        .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatId: {created}"));

    for (row, request, path) in [
        (
            "an empty agentSpaceId",
            update_request("", &threat_id, &json!({})),
            "agentSpaceId",
        ),
        (
            "an empty threatId",
            update_request(&agent_space_id, "", &json!({})),
            "threatId",
        ),
    ] {
        let answer = call(&router, "UpdateThreat", &request).await;
        assert_eq!(
            answer.status, 400,
            "case {row:?}: expected HTTP 400, got {} ({})",
            answer.status, answer.error_code
        );
        let fields = array(&answer.body, "fieldList", row);
        assert_eq!(
            fields.len(),
            1,
            "case {row:?}: expected exactly one field at fault, got {}",
            answer.body
        );
        assert_eq!(
            member(&fields[0], "path").as_deref(),
            Some(path),
            "case {row:?}: expected the refusal to name {path}, got {}",
            answer.body
        );
    }
}
