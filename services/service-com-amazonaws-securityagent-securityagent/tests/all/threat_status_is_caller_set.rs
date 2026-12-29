// SPDX-License-Identifier: CC0-1.0

//! WHO sets a threat's `ThreatStatus`, end to end over the wire: a threat carries no status
//! until a caller sets one, and from then on the one the last caller set.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against a
//! handler that answers a canned body: a value must come back out of the shared store through
//! a read before a case counts.
//!
//! The rule this suite owns: `status` is an optional member no operation that CREATES a
//! threat takes, so the service assigns none — every projection of a threat whose status no
//! caller has set (the create echo, the batch read and the listed summary alike) OMITS the
//! member rather than carrying a service-chosen value, and the member appears, with the value
//! asked for, exactly once `UpdateThreat` names one and for every value of the enum.
//!
//! Each case asserts that over a TABLE of inputs: the rows differ along which optional members
//! the create carries, which status value an update names (every value the model admits),
//! whether an update names a status at all, and which of the three reads of the threat is
//! inspected.

use serde_json::{json, Map, Value};
use service_com_amazonaws_securityagent_securityagent::ops::types::THREAT_STATUS_VALUES;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, emulator, member, ok};

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role a threat model created in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatStatus";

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

/// `CreateThreat` under `threat_job_id` carrying `extras` beside the two ids, as the whole 200
/// payload of the create. No row ever sends a `status`: the create takes no such member
/// (`smithy_query(query="operation",operation="CreateThreat",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`).
async fn create_threat(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_job_id: &str,
    extras: &Value,
    case: &str,
) -> Value {
    let mut body = Map::new();
    body.insert("agentSpaceId".to_string(), json!(agent_space_id));
    body.insert("threatJobId".to_string(), json!(threat_job_id));
    for (name, value) in extras.as_object().expect("the row's members are an object") {
        body.insert(name.clone(), value.clone());
    }
    ok(router, "CreateThreat", &Value::Object(body), case).await
}

/// `UpdateThreat` on `threat_id` carrying `extras`, as the whole 200 payload of the update.
async fn update_threat(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_id: &str,
    extras: &Value,
    case: &str,
) -> Value {
    let mut body = Map::new();
    body.insert("agentSpaceId".to_string(), json!(agent_space_id));
    body.insert("threatId".to_string(), json!(threat_id));
    for (name, value) in extras.as_object().expect("the row's members are an object") {
        body.insert(name.clone(), value.clone());
    }
    ok(router, "UpdateThreat", &Value::Object(body), case).await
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

/// Every projection of one stored threat — the batch read and the summary the listing of its
/// job carries — paired with the name of the read that answered it, so a case asserts the rule
/// on each read rather than on one of them.
async fn reads_of(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_job_id: &str,
    threat_id: &str,
    case: &str,
) -> Vec<(&'static str, Value)> {
    vec![
        (
            "BatchGetThreats",
            read_threat(router, agent_space_id, threat_id, case).await,
        ),
        (
            "ListThreats",
            listed_threat(router, agent_space_id, threat_job_id, threat_id, case).await,
        ),
    ]
}

/// What `status` a payload reports: the member's value when it is there, `None` when the
/// payload omits it, and a failed case when it is present as anything but a string.
fn reported_status(payload: &Value, case: &str) -> Option<String> {
    match payload.get("status") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected status as a string, got {value}")
                })
                .to_string(),
        ),
    }
}

/// The rows of the create table: the case, and the members the create carries beside the two
/// ids that address the job. None of them is a status, since the create takes none.
fn create_rows() -> Vec<(String, Value)> {
    let mut rows: Vec<(String, Value)> = vec![
        ("no optional member at all".to_string(), json!({})),
        ("a title only".to_string(), json!({"title": "refund-tampering"})),
        (
            "every scalar a create may carry".to_string(),
            json!({
                "title": "Refund amount edited after approval",
                "statement": "A staff member edits a refund amount after approval",
                "comments": "raised by the payments team",
                "threatSource": "An operator with console access",
                "prerequisites": "The approval queue is editable",
                "threatAction": "Rewrite the approved amount",
                "threatImpact": "A refund larger than the one approved is paid",
                "recommendation": "Freeze the amount at approval",
            }),
        ),
        (
            "collections and an anchor".to_string(),
            json!({
                "title": "Anchored threat",
                "impactedGoal": ["INTEGRITY"],
                "impactedAssets": ["refund-queue"],
                "anchor": {"kind": "dataflow", "id": "refund-approval", "packageId": "pkg-2"},
                "evidence": [{"packageId": "pkg-2", "path": "src/refund/approve.rs"}],
            }),
        ),
    ];
    // A severity and a STRIDE classification are the members a client most often reads BESIDE
    // the status, so a row carries each: still no status comes back.
    rows.push((
        "a severity and a stride classification".to_string(),
        json!({
            "title": "Classified threat",
            "severity": "MEDIUM",
            "stride": ["TAMPERING", "REPUDIATION"],
        }),
    ));
    rows
}

/// RULE: no operation that creates a threat takes a `status`, so the service assigns none —
/// the create echo, the batch read and the listed summary of a threat no caller has set a
/// status on all OMIT the member, whatever else the create carried.
#[tokio::test]
async fn a_created_threat_carries_no_status_on_any_read_of_it() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-status-unset", "setup").await;
    let threat_job_id = start_job(&router, &agent_space_id, "threat-source", "setup").await;

    for (case, extras) in &create_rows() {
        let case = case.as_str();
        let created = create_threat(&router, &agent_space_id, &threat_job_id, extras, case).await;
        let threat_id = member(&created, "threatId")
            .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatId: {created}"));

        assert_eq!(
            reported_status(&created, case),
            None,
            "case {case:?}: expected the create to report no status, got {created}"
        );
        for (read, payload) in reads_of(
            &router,
            &agent_space_id,
            &threat_job_id,
            &threat_id,
            case,
        )
        .await
        {
            assert_eq!(
                reported_status(&payload, case),
                None,
                "case {case:?}: expected {read} to report no status for a threat no caller \
                 has set one on, got {payload}"
            );
        }

        // A write that names OTHER members is not a write of the status: an update carrying
        // no status leaves the member absent on every read of the record.
        let updated = update_threat(
            &router,
            &agent_space_id,
            &threat_id,
            &json!({"comments": "triaged by hand", "severity": "LOW"}),
            case,
        )
        .await;
        assert_eq!(
            reported_status(&updated, case),
            None,
            "case {case:?}: expected an update that names no status to leave it unset, got \
             {updated}"
        );
        for (read, payload) in reads_of(
            &router,
            &agent_space_id,
            &threat_job_id,
            &threat_id,
            case,
        )
        .await
        {
            assert_eq!(
                reported_status(&payload, case),
                None,
                "case {case:?}: expected {read} to report no status after an update that \
                 named none, got {payload}"
            );
        }
    }
}

/// RULE: `UpdateThreat` is the one writer of a threat's status — naming one makes the member
/// appear, carrying exactly the value asked for, on the update echo and on every later read;
/// a following update that names no status leaves that value standing.
#[tokio::test]
async fn an_update_is_what_gives_a_threat_its_status() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-status-set", "setup").await;
    let threat_job_id = start_job(&router, &agent_space_id, "threat-source", "setup").await;

    // One row per value the model's `ThreatStatus` admits, read off the model's own generated
    // value set (`ops::types::THREAT_STATUS_VALUES`, from
    // `smithy_query(query="shape",shape="ThreatStatus")`) rather than a second copy of it — so
    // OPEN, the value the member may never carry unasked, is covered beside the others.
    for status in THREAT_STATUS_VALUES {
        let case = format!("a threat set to {status}");
        let case = case.as_str();
        // A threat of its own per row, so a row can only pass by the write it drove.
        let created = create_threat(
            &router,
            &agent_space_id,
            &threat_job_id,
            &json!({"title": format!("threat set to {status}"), "severity": "MEDIUM"}),
            case,
        )
        .await;
        let threat_id = member(&created, "threatId")
            .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatId: {created}"));
        assert_eq!(
            reported_status(&created, case),
            None,
            "case {case:?}: expected the create to report no status, got {created}"
        );

        let updated = update_threat(
            &router,
            &agent_space_id,
            &threat_id,
            &json!({"status": status}),
            case,
        )
        .await;
        assert_eq!(
            reported_status(&updated, case).as_deref(),
            Some(*status),
            "case {case:?}: expected the update to report the status it was asked for, got \
             {updated}"
        );
        for (read, payload) in reads_of(
            &router,
            &agent_space_id,
            &threat_job_id,
            &threat_id,
            case,
        )
        .await
        {
            assert_eq!(
                reported_status(&payload, case).as_deref(),
                Some(*status),
                "case {case:?}: expected {read} to report the status the update wrote, got \
                 {payload}"
            );
        }

        // The status a caller set is the record's from then on: an update that names other
        // members does not clear it.
        let kept = update_threat(
            &router,
            &agent_space_id,
            &threat_id,
            &json!({"comments": "left as triaged"}),
            case,
        )
        .await;
        assert_eq!(
            reported_status(&kept, case).as_deref(),
            Some(*status),
            "case {case:?}: expected the status a caller set to survive an update that names \
             none, got {kept}"
        );
        for (read, payload) in reads_of(
            &router,
            &agent_space_id,
            &threat_job_id,
            &threat_id,
            case,
        )
        .await
        {
            assert_eq!(
                reported_status(&payload, case).as_deref(),
                Some(*status),
                "case {case:?}: expected {read} to keep reporting the status a caller set, \
                 got {payload}"
            );
        }
    }
}

/// RULE: the status belongs to the ONE record a caller wrote, so setting one on a threat
/// leaves every other threat of the same job exactly as it was — still with no status at all.
#[tokio::test]
async fn setting_one_threats_status_leaves_its_siblings_unset() {
    let router = emulator();
    let case = "siblings of an updated threat";
    let agent_space_id = create_agent_space(&router, "threat-status-siblings", case).await;
    let threat_job_id = start_job(&router, &agent_space_id, "threat-source", case).await;

    // Three threats of one job: the rows differ along whether the threat is the one the update
    // names and along where it sits among the job's threats.
    let mut threat_ids = Vec::new();
    for index in 0..3 {
        let created = create_threat(
            &router,
            &agent_space_id,
            &threat_job_id,
            &json!({"title": format!("sibling {index}"), "severity": "MEDIUM"}),
            case,
        )
        .await;
        threat_ids.push(
            member(&created, "threatId")
                .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatId")),
        );
    }

    let updated_id = threat_ids[1].clone();
    update_threat(
        &router,
        &agent_space_id,
        &updated_id,
        &json!({"status": "DISMISSED"}),
        case,
    )
    .await;

    for threat_id in &threat_ids {
        let expected = (threat_id == &updated_id).then_some("DISMISSED");
        for (read, payload) in reads_of(
            &router,
            &agent_space_id,
            &threat_job_id,
            threat_id,
            case,
        )
        .await
        {
            assert_eq!(
                reported_status(&payload, case).as_deref(),
                expected,
                "case {case:?}: expected {read} to report {expected:?} for {threat_id}, got \
                 {payload}"
            );
        }
    }
}
