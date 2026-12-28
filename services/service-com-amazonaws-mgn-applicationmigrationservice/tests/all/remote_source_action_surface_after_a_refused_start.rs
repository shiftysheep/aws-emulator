// SPDX-License-Identifier: CC0-1.0

//! What the remote-source-action surface reports when a `StartRemoteSourceActionJob`
//! names a connector the account holds no record of, end to end over HTTP.
//!
//! THE RULES UNDER TEST, read together over one account:
//!
//! * A `ResourceNotFoundException` for a resource the request addressed by an ARN that
//!   ENDS in the resource's own typed id names the resource by that ID — in `resourceId`
//!   and in the sentence built from it (`<Kind> with Id: '<id>' was not found`) — never by
//!   the whole ARN. The id is the part of such an ARN that identifies the resource; the
//!   partition, region and account around it only say where it was looked for.
//! * A source action holds the script timeout its last write established, and every answer
//!   carrying the action reports that held time — so a start the service REFUSES
//!   establishes nothing and leaves every action's held time exactly as its create left
//!   it.
//!
//! Grounded in the model: `ConnectorArn`'s `@pattern` ends in
//! `connector\/(connector-[0-9a-zA-Z]{17})` with the region and the account OPTIONAL, and
//! `RemoteSourceAction.timeoutSeconds` targets `RemoteSourceActionTimeoutSeconds`, an
//! integer of `@range` 60..5400 documented "the maximum time, in seconds, that the script
//! can run on each source server"
//! (`smithy_query(query="shape",shape="com.amazonaws.mgn#ConnectorArn,com.amazonaws.mgn#RemoteSourceAction")`).
//!
//! The rows differ along what the rules generalise over: the FORM of the ARN around the
//! connector id (this region and account, an empty region and account, another partition,
//! another account) and the id's own body characters, crossed with an account whose source
//! actions hold times spanning the modelled range — each published bound, one step inside
//! each bound, a time between them, and a create naming none.
//!
//! The harness (`Mgn`, `error_code`, the region and account constants) is
//! `application_lifecycle.rs`'s, the preconditions are the ones
//! `remote_source_action_jobs.rs` prepares, the paging helpers are
//! `materialised_members_on_every_answer.rs`'s, and the timeout class is the one
//! `remote_source_action_timeout_is_reported_per_action.rs` states.

use serde_json::json;

use crate::application_lifecycle::{error_code, EMULATOR_ACCOUNT, OTHER_ACCOUNT, REGION};
use crate::arn_addressed_refusals_name_the_resource_id::not_found_message;
use crate::materialised_members_on_every_answer::{answer, arn_of, element_by_arn, page};
use crate::remote_source_action_jobs::prepared;
use crate::remote_source_action_timeout_is_reported_per_action::{
    create_request, held_timeout, reported_timeout, timeout_rows,
};

/// How this service spells the connector kind wherever a refusal names it.
const CONNECTOR_KIND: &str = "Connector";

/// Connector ids inside the modelled `^connector-[0-9a-zA-Z]{17}$`, each the tail of one
/// row's ARN below and held by no connector of the account.
fn unheld_connector_id(body: &str) -> String {
    assert_eq!(
        body.len(),
        17,
        "a connector id's body is the modelled 17 [0-9a-zA-Z] characters, got {body:?}"
    );
    assert!(
        body.chars().all(|c| c.is_ascii_alphanumeric()),
        "a connector id's body carries only [0-9a-zA-Z], got {body:?}"
    );
    format!("connector-{body}")
}

/// (case, the ARN the request carries, the id that ARN names). The id varies in its body
/// characters, and the ARN varies in everything AROUND the id — the part the rule says only
/// states where the resource was looked for.
fn unheld_connector_arns() -> Vec<(&'static str, String, String)> {
    let all_zero = unheld_connector_id("00000000000000000");
    let all_z = unheld_connector_id("zzzzzzzzzzzzzzzzz");
    let mixed_case = unheld_connector_id("A1b2C3d4E5f6G7h8I");
    let digits = unheld_connector_id("12345678901234567");
    vec![
        (
            "this region and account",
            format!("arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:connector/{all_zero}"),
            all_zero,
        ),
        (
            "an empty region and account",
            format!("arn:aws:mgn:::connector/{all_z}"),
            all_z,
        ),
        (
            "another partition",
            format!("arn:aws-us-gov:mgn:us-gov-west-1::connector/{mixed_case}"),
            mixed_case,
        ),
        (
            "another account",
            format!("arn:aws:mgn:{REGION}:{OTHER_ACCOUNT}:connector/{digits}"),
            digits,
        ),
    ]
}

/// RULE: a start naming an unheld connector is refused by the ID that ARN carries, whatever
/// the ARN around the id looks like; it records no job; and every source action still
/// reports the script timeout its own create established. A start naming the connector the
/// account DOES hold is served, so the refusal is about the id resolving to nothing rather
/// than about ARNs at large.
#[tokio::test]
async fn an_unheld_connector_arn_is_refused_by_its_id_and_moves_no_held_timeout() {
    let (mgn, connector_arn, action_arn, server_arns) = prepared(2).await;

    // One source action per row of the timeout class, so the listing below reports several
    // actions whose held times all differ.
    // (case, the action's ARN, the time it holds)
    let mut actions: Vec<(&str, String, i64)> = Vec::new();
    for (ordinal, (case, requested)) in timeout_rows().into_iter().enumerate() {
        let created = answer(
            &mgn,
            case,
            "CreateRemoteSourceAction",
            &create_request(ordinal, requested),
            201,
        )
        .await;
        actions.push((case, arn_of(case, &created), held_timeout(requested)));
    }

    for (case, arn, id) in unheld_connector_arns() {
        let (status, refusal) = mgn
            .call(
                "StartRemoteSourceActionJob",
                &json!({
                    "remoteSourceActionArns": [action_arn.clone()],
                    "connectorArn": arn,
                    "sourceServerArns": server_arns.clone(),
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&refusal)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {status} with \
             {refusal:?}"
        );
        assert_eq!(
            refusal["resourceId"].as_str(),
            Some(id.as_str()),
            "case {case:?}: resourceId must name the id the ARN carries ({id:?}), got {:?}",
            refusal["resourceId"]
        );
        assert_eq!(
            refusal["resourceType"].as_str(),
            Some(CONNECTOR_KIND),
            "case {case:?}: resourceType must name the kind {CONNECTOR_KIND:?}, got {:?}",
            refusal["resourceType"]
        );
        assert_eq!(
            refusal["message"].as_str(),
            Some(not_found_message(CONNECTOR_KIND, &id).as_str()),
            "case {case:?}: the sentence must name the id the ARN carries, got {:?}",
            refusal["message"]
        );

        // The refused start recorded nothing, and no action's held time moved.
        let jobs = page(&mgn, case, "ListRemoteSourceActionJobs", &json!({})).await;
        assert!(
            jobs.is_empty(),
            "case {case:?}: a refused start must record no job, got {jobs:?}"
        );
        let items = page(&mgn, case, "ListRemoteSourceActions", &json!({})).await;
        for (action_case, action_arn, owed) in &actions {
            let item = element_by_arn(action_case, "ListRemoteSourceActions", &items, action_arn);
            assert_eq!(
                reported_timeout(action_case, "ListRemoteSourceActions", &item),
                *owed,
                "case {case:?}: after the refusal {action_case:?} must still report {owed}, got \
                 {:?}",
                item["timeoutSeconds"]
            );
        }
    }

    // The same call against the connector the account holds is served, so what the rows
    // above assert is the missing ID — not an ARN-shaped member being refused outright.
    let started = answer(
        &mgn,
        "the connector the account holds",
        "StartRemoteSourceActionJob",
        &json!({
            "remoteSourceActionArns": [action_arn],
            "connectorArn": connector_arn.clone(),
            "sourceServerArns": server_arns,
        }),
        202,
    )
    .await;
    assert_eq!(
        started["remoteSourceActionJob"]["connectorArn"].as_str(),
        Some(connector_arn.as_str()),
        "the started job must run through the connector the request named, got {started:?}"
    );
}
