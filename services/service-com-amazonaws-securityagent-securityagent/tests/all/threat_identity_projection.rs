// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY and LINKAGE every threat response carries beside the members the model
//! declares, end to end over the wire: the threat's own numeric handle, the mitigations
//! linked to it, and the agent space it belongs to.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against a
//! handler that answers a canned body: a value must come back out of the shared store through
//! a read before a case counts.
//!
//! The rule this suite owns: every response that projects a whole threat — the create echo,
//! the update echo and the batch read alike — reports, beside the modelled members, the
//! service-assigned numeric handle the threat was minted with, the (possibly empty) list of
//! mitigation ids linked to it, and the agent space the threat belongs to under BOTH
//! `agentInstanceId` and `agentSpaceId`; a listing's summary of that threat carries the same
//! handle. The handle belongs to the record: it is unique among the account's threats and no
//! write of the threat moves it.
//!
//! Each case asserts that over a TABLE of inputs: the rows differ along which operation
//! answered the projection, which members an update of the threat named, how many threats one
//! job holds, which page of a listing reports the summary, whether the threat has been
//! rewritten since it was created, and which agent space holds the threat.

use serde_json::{json, Map, Value};
use service_com_amazonaws_securityagent_securityagent::state::THREAT_ID_PREFIX;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, emulator, member, ok, strings};

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role a threat model created in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatIdentity";

/// The members a whole-threat response carries beyond the ones the model declares, and the
/// shape each of them takes on the wire.
///
/// Recorded, not modelled: no threat shape of this service's model declares any of them
/// (`smithy_query(query="shape",shape="Threat,ThreatSummary",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`
/// and the output of `CreateThreat`/`UpdateThreat`), so the requirement is the recorded wire's.
const IDENTITY_MEMBERS: [&str; 4] = [
    "numericId",
    "mitigationIds",
    "agentInstanceId",
    "agentSpaceId",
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

/// One threat under `threat_job_id`, as the whole 200 payload of the create.
async fn create_threat(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_job_id: &str,
    title: &str,
    case: &str,
) -> Value {
    ok(
        router,
        "CreateThreat",
        &json!({
            "agentSpaceId": agent_space_id,
            "threatJobId": threat_job_id,
            "title": title,
            "statement": "An anonymous caller reaches the admin route and changes a tenant",
            "severity": "HIGH",
            "stride": ["SPOOFING"],
        }),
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

/// The numeric handle a whole-threat or summary payload carries: present, a string of decimal
/// digits, and not empty — a handle a client can render and join on.
fn handle(payload: &Value, case: &str) -> String {
    let value = payload.get("numericId").unwrap_or_else(|| {
        panic!("case {case:?}: expected a numericId on the threat, got {payload}")
    });
    let text = value
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected numericId as a string, got {value}"));
    assert!(
        !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()),
        "case {case:?}: expected numericId to be a non-empty run of decimal digits, got {text:?}"
    );
    text.to_string()
}

/// RULE: the identity and linkage members a whole-threat projection carries, asserted against
/// the agent space `agent_space_id` the threat belongs to.
fn assert_identity(payload: &Value, agent_space_id: &str, case: &str) -> String {
    for name in IDENTITY_MEMBERS {
        assert!(
            payload.get(name).is_some(),
            "case {case:?}: expected the threat projection to carry {name}, got {payload}"
        );
    }
    // The mitigation list is PRESENT and empty on a threat nothing is linked to, so a client
    // iterates it zero times instead of faulting on an absent member: nothing in this
    // service's API links a mitigation to a threat.
    assert_eq!(
        strings(payload, "mitigationIds", case),
        Vec::<String>::new(),
        "case {case:?}: expected the threat's mitigation list to be present and empty, got \
         {payload}"
    );
    // Both id members report the agent space the threat belongs to: the service's own name
    // for an agent space is an agent instance, so the instance's id is the space's id.
    for name in ["agentInstanceId", "agentSpaceId"] {
        assert_eq!(
            member(payload, name).as_deref(),
            Some(agent_space_id),
            "case {case:?}: expected {name} to report the agent space the threat belongs to, \
             got {payload}"
        );
    }
    handle(payload, case)
}

/// The members an update of a threat names, per row: the rows differ along how much of the
/// record the write rewrites, since the identity the response projects is the record's and
/// not the request's.
fn update_rows() -> Vec<(&'static str, Value)> {
    vec![
        (
            "no member beyond the ids that address the record",
            json!({}),
        ),
        ("one scalar member", json!({"comments": "re-opened"})),
        (
            "status, severity and the collections",
            json!({
                "status": "DISMISSED",
                "severity": "LOW",
                "impactedAssets": ["tenant-config"],
                "evidence": [{"packageId": "pkg-4", "path": "src/admin.rs"}],
            }),
        ),
    ]
}

/// RULE: every response that projects a whole threat — the create echo, the update echo and
/// the batch read — reports the threat's numeric handle, its (empty) mitigation list and the
/// agent space it belongs to under both id members, and the listing of its job reports the
/// same handle; the handle is the record's, so no update moves it.
#[tokio::test]
async fn every_threat_projection_carries_the_handle_and_the_agent_space_linkage() {
    let router = emulator();

    // Two agent spaces, so a case can only pass by reporting the space its OWN threat belongs
    // to rather than the last one created.
    for space_name in ["threat-identity-one", "threat-identity-two"] {
        let agent_space_id = create_agent_space(&router, space_name, space_name).await;
        let threat_job_id = start_job(&router, &agent_space_id, "threat-source", space_name).await;

        for (row, extras) in update_rows() {
            let case = format!("{space_name}: {row}");
            let case = case.as_str();
            let created = create_threat(&router, &agent_space_id, &threat_job_id, row, case).await;
            let threat_id = member(&created, "threatId")
                .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatId"));
            let created_handle = assert_identity(&created, &agent_space_id, case);

            // The batch read of that id reports the same identity the create echoed, so the
            // create answered from the record rather than from its own request.
            let read_back = read_threat(&router, &agent_space_id, &threat_id, case).await;
            assert_eq!(
                assert_identity(&read_back, &agent_space_id, case),
                created_handle,
                "case {case:?}: expected the batch read to report the handle the create \
                 assigned, got {read_back}"
            );

            // And so does the update echo, whatever the update rewrote.
            let mut request = Map::new();
            request.insert("agentSpaceId".to_string(), json!(agent_space_id));
            request.insert("threatId".to_string(), json!(threat_id));
            for (name, value) in extras.as_object().expect("the row's members are an object") {
                request.insert(name.clone(), value.clone());
            }
            let updated = ok(&router, "UpdateThreat", &Value::Object(request), case).await;
            assert_eq!(
                assert_identity(&updated, &agent_space_id, case),
                created_handle,
                "case {case:?}: expected the update to report the handle the record carries, \
                 got {updated}"
            );

            // The listing of the job narrows the record to a summary, which carries that one
            // handle too.
            let summary =
                listed_threat(&router, &agent_space_id, &threat_job_id, &threat_id, case).await;
            assert_eq!(
                handle(&summary, case),
                created_handle,
                "case {case:?}: expected the listing to report the threat's handle, got {summary}"
            );
            // A summary is the narrowed record: the linkage members are not part of the
            // summary shape the recorded listing carries.
            for name in ["mitigationIds", "agentInstanceId", "agentSpaceId"] {
                assert!(
                    summary.get(name).is_none(),
                    "case {case:?}: expected a listed summary to carry no {name}, got {summary}"
                );
            }
            // The threat id and the handle are two identities of one record, and the id stays
            // the class's own opaque form.
            assert!(
                threat_id.starts_with(THREAT_ID_PREFIX),
                "case {case:?}: expected the threat id to keep its class prefix, got \
                 {threat_id:?}"
            );
        }
    }
}

/// Every summary a full walk of the listing of `threat_job_id` reports, following `nextToken`
/// until an answer carries none — so a case reaches the rows a RESUMED page reports and not
/// only the first page's.
///
/// The walk is bounded by the number of threats the job holds, since a page carries at least
/// one summary while a cursor remains: a listing whose cursor never retires fails the case
/// instead of spinning, and each page is required to hold at most the size asked for.
async fn walk_summaries(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_job_id: &str,
    page_size: Option<i32>,
    held: usize,
    case: &str,
) -> Vec<Value> {
    let mut collected = Vec::new();
    let mut next_token: Option<String> = None;
    for _ in 0..=held {
        let mut body = Map::new();
        body.insert("agentSpaceId".to_string(), json!(agent_space_id));
        body.insert("threatJobId".to_string(), json!(threat_job_id));
        if let Some(size) = page_size {
            body.insert("maxResults".to_string(), json!(size));
        }
        if let Some(token) = next_token.as_deref() {
            body.insert("nextToken".to_string(), json!(token));
        }
        let payload = ok(router, "ListThreats", &Value::Object(body), case).await;
        let page = array(&payload, "threats", case);
        if let Some(size) = page_size {
            assert!(
                i32::try_from(page.len()).is_ok_and(|held| held <= size),
                "case {case:?}: expected at most {size} summaries on a page, got {}: {payload}",
                page.len()
            );
        }
        collected.extend(page);
        next_token = member(&payload, "nextToken");
        if next_token.is_none() {
            return collected;
        }
    }
    panic!("case {case:?}: paging ListThreats did not terminate")
}

/// RULE: the handle is part of the summary projection itself, so EVERY threat a listing
/// reports carries its own — whichever row of whichever page it lands on, and at whatever
/// point in the threat's lifecycle the job is listed, since a write of a threat never moves
/// its handle.
#[tokio::test]
async fn every_page_of_a_listing_reports_each_threats_own_handle() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "listed-handles", "setup").await;

    // The rows differ along how many threats the listed job holds, so a handle is asserted on
    // a one-row page, on the later rows of a multi-row page, and — through the page sizes
    // below — on rows only a resumed page reports.
    for (held, exact) in [(1_usize, 1_i32), (2, 2), (5, 5)] {
        let threat_job_id =
            start_job(&router, &agent_space_id, &format!("held-{held}"), "setup").await;
        let mut minted: Vec<(String, String)> = Vec::new();
        for index in 0..held {
            let created = create_threat(
                &router,
                &agent_space_id,
                &threat_job_id,
                &format!("threat {index} of {held}"),
                "setup",
            )
            .await;
            let threat_id = member(&created, "threatId")
                .unwrap_or_else(|| panic!("case \"setup\": the create returned no threatId"));
            minted.push((threat_id, handle(&created, "setup")));
        }
        minted.sort();

        // Listed as created, and listed again after one of the job's threats was rewritten:
        // the second row is the one a projection that only served a freshly created threat
        // would miss.
        for lifecycle in ["as created", "after an update of one threat"] {
            if lifecycle == "after an update of one threat" {
                let (threat_id, _) = &minted[0];
                ok(
                    &router,
                    "UpdateThreat",
                    &json!({
                        "agentSpaceId": agent_space_id,
                        "threatId": threat_id,
                        "status": "DISMISSED",
                        "severity": "LOW",
                    }),
                    lifecycle,
                )
                .await;
            }

            // One summary per page, several per page, the job's exact count, and the page
            // size the service picks when the caller names none — each distinct size once,
            // since a row whose count is 1 or 2 already asks for its exact count above.
            let mut sizes: Vec<Option<i32>> = Vec::new();
            for size in [Some(1), Some(2), Some(exact), None] {
                if !sizes.contains(&size) {
                    sizes.push(size);
                }
            }
            for page_size in sizes {
                let case = format!("{held} threats, maxResults {page_size:?}, {lifecycle}");
                let case = case.as_str();
                let summaries = walk_summaries(
                    &router,
                    &agent_space_id,
                    &threat_job_id,
                    page_size,
                    held,
                    case,
                )
                .await;
                assert_eq!(
                    summaries.len(),
                    held,
                    "case {case:?}: expected the walk to report every threat of the job once, \
                     got {summaries:?}"
                );
                let mut reported: Vec<(String, String)> = summaries
                    .iter()
                    .map(|summary| {
                        let threat_id = member(summary, "threatId").unwrap_or_else(|| {
                            panic!("case {case:?}: a summary carries no threatId: {summary}")
                        });
                        (threat_id, handle(summary, case))
                    })
                    .collect();
                reported.sort();
                assert_eq!(
                    reported, minted,
                    "case {case:?}: expected every listed summary to carry the handle its \
                     threat was minted with, got {reported:?}"
                );
            }
        }
    }
}

/// RULE: the handle belongs to the threat, so no two threats of the account — of one job, of
/// two jobs of one space, or of two spaces — are handed the same one.
#[tokio::test]
async fn no_two_threats_are_handed_one_handle() {
    let router = emulator();
    let case = "handles across jobs and spaces";
    let first_space = create_agent_space(&router, "handle-space-one", case).await;
    let second_space = create_agent_space(&router, "handle-space-two", case).await;
    let first_job = start_job(&router, &first_space, "first-source", case).await;
    let sibling_job = start_job(&router, &first_space, "sibling-source", case).await;
    let far_job = start_job(&router, &second_space, "far-source", case).await;

    let mut handles = Vec::new();
    // The rows differ along which space and which job holds the threat, and how many threats
    // that job already holds.
    for (space, job) in [
        (&first_space, &first_job),
        (&first_space, &first_job),
        (&first_space, &first_job),
        (&first_space, &sibling_job),
        (&second_space, &far_job),
        (&second_space, &far_job),
    ] {
        let created = create_threat(&router, space, job, "handle row", case).await;
        handles.push(assert_identity(&created, space, case));
    }

    let mut unique = handles.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        handles.len(),
        "case {case:?}: expected a handle of its own per threat, got {handles:?}"
    );
}
