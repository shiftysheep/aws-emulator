// SPDX-License-Identifier: CC0-1.0

//! How this service NAMES a resource it was asked for by ARN and found no record of, end to
//! end over HTTP: `StartRemoteSourceActionJob`, whose `connectorArn`,
//! `remoteSourceActionArns` and `sourceServerArns` members each address a resource by ARN.
//!
//! THE RULE UNDER TEST: a `ResourceNotFoundException` for a resource the request addressed
//! by an ARN that ENDS in the resource's own typed id names the resource by that ID — in
//! `resourceId` and in the sentence built from it — not by the whole ARN. The id is the part
//! of such an ARN that identifies the resource; the partition, region and account around it
//! only say where it was looked for, so a caller reading `resourceId` to name what was
//! missing reads one id whichever member it submitted it in, and the sentence reads the same
//! as a refusal of that id submitted on its own.
//!
//! Every ARN member of this model is
//! `arn:<partition>:mgn:<region>:<account>:<kind>/<id>`
//! (`smithy_query(query="shape",shape="ConnectorArn,SourceServerArn,RemoteSourceActionArn")`:
//! the `@pattern` of each ends in `connector\/(connector-[0-9a-zA-Z]{17})`,
//! `source-server\/(s-[0-9a-zA-Z]{17})` and
//! `remote-source-action\/(rsa-[0-9a-zA-Z]{17})`), and each pattern makes the region and the
//! account OPTIONAL — so the rows below differ along what the rule generalises over: WHICH
//! member carried the ARN (and so which resource KIND the refusal names), and the FORM of the
//! ARN around the id (a full one, one whose region and account are empty, one in another
//! partition).
//!
//! The harness (`Mgn`, `error_code`, the region and account constants) is the one
//! `application_lifecycle.rs` defines, and the preconditions are the ones
//! `remote_source_action_jobs.rs` prepares.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, EMULATOR_ACCOUNT, REGION};
use crate::remote_source_action_jobs::prepared;

/// The `resourceType` each kind's refusal names, as this service spells the kind.
const CONNECTOR_KIND: &str = "Connector";
const ACTION_KIND: &str = "Remote source action";
const SOURCE_SERVER_KIND: &str = "Source server";

/// One ARN-addressed resource that no record of the account answers: which member carries
/// the ARN, the ARN itself, the id inside it and the kind the refusal must name.
struct UnheldByArn {
    case: &'static str,
    member: &'static str,
    arn: String,
    id: &'static str,
    kind: &'static str,
}

/// The id of an ARN as this service reports it back: `<Kind> with Id: '<id>' was not found`.
///
/// `pub(crate)` so the sibling suite about what a REFUSED start leaves behind
/// (`remote_source_action_surface_after_a_refused_start.rs`) words the sentence through this
/// one seam rather than restating it.
pub(crate) fn not_found_message(kind: &str, id: &str) -> String {
    format!("{kind} with Id: '{id}' was not found")
}

/// The rows: one per ARN member, each kind read over several forms of the ARN around the
/// same id. Every id is in the modelled shape and no record of the account is held under it.
fn unheld_by_arn() -> Vec<UnheldByArn> {
    const CONNECTOR_ID: &str = "connector-zzzzzzzzzzzzzzzzz";
    const ACTION_ID: &str = "rsa-zzzzzzzzzzzzzzzzz";
    const SERVER_ID: &str = "s-zzzzzzzzzzzzzzzzz";
    vec![
        UnheldByArn {
            case: "a connector ARN naming this region and account",
            member: "connectorArn",
            arn: format!("arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:connector/{CONNECTOR_ID}"),
            id: CONNECTOR_ID,
            kind: CONNECTOR_KIND,
        },
        UnheldByArn {
            case: "a connector ARN whose region and account are empty",
            member: "connectorArn",
            arn: format!("arn:aws:mgn:::connector/{CONNECTOR_ID}"),
            id: CONNECTOR_ID,
            kind: CONNECTOR_KIND,
        },
        UnheldByArn {
            case: "a connector ARN in another partition",
            member: "connectorArn",
            arn: format!("arn:aws-us-gov:mgn:us-gov-west-1::connector/{CONNECTOR_ID}"),
            id: CONNECTOR_ID,
            kind: CONNECTOR_KIND,
        },
        UnheldByArn {
            case: "a source action ARN naming this region and account",
            member: "remoteSourceActionArns",
            arn: format!(
                "arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:remote-source-action/{ACTION_ID}"
            ),
            id: ACTION_ID,
            kind: ACTION_KIND,
        },
        UnheldByArn {
            case: "a source action ARN whose region and account are empty",
            member: "remoteSourceActionArns",
            arn: format!("arn:aws:mgn:::remote-source-action/{ACTION_ID}"),
            id: ACTION_ID,
            kind: ACTION_KIND,
        },
        UnheldByArn {
            case: "a source server ARN naming this region and account",
            member: "sourceServerArns",
            arn: format!("arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:source-server/{SERVER_ID}"),
            id: SERVER_ID,
            kind: SOURCE_SERVER_KIND,
        },
        UnheldByArn {
            case: "a source server ARN in another partition",
            member: "sourceServerArns",
            arn: format!("arn:aws-us-gov:mgn:us-gov-west-1::source-server/{SERVER_ID}"),
            id: SERVER_ID,
            kind: SOURCE_SERVER_KIND,
        },
    ]
}

/// RULE: the refusal of an ARN that addresses no record names the resource by the ID that
/// ARN carries, in `resourceId` and in the sentence, whatever the ARN around the id looks
/// like — and nothing is recorded for the refused start.
#[tokio::test]
async fn an_unheld_arn_is_refused_by_the_id_the_arn_carries() {
    let (mgn, connector_arn, action_arn, server_arns) = prepared(1).await;

    for row in unheld_by_arn() {
        let mut request = json!({
            "remoteSourceActionArns": [action_arn.clone()],
            "connectorArn": connector_arn.clone(),
            "sourceServerArns": server_arns.clone(),
        });
        // A list member carries the one ARN under test; a string member carries it alone.
        request[row.member] = if row.member == "connectorArn" {
            json!(row.arn)
        } else {
            json!([row.arn.clone()])
        };

        let (status, answer) = mgn.call("StartRemoteSourceActionJob", &request).await;
        assert_eq!(
            (status, error_code(&answer)),
            (404, "ResourceNotFoundException"),
            "case {:?}: expected 404 ResourceNotFoundException, got {status} with {answer:?}",
            row.case
        );
        assert_eq!(
            answer["resourceId"].as_str(),
            Some(row.id),
            "case {:?}: resourceId must name the id the ARN carries, got {:?}",
            row.case,
            answer["resourceId"]
        );
        assert_eq!(
            answer["resourceType"].as_str(),
            Some(row.kind),
            "case {:?}: resourceType must name the kind, got {:?}",
            row.case,
            answer["resourceType"]
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(not_found_message(row.kind, row.id).as_str()),
            "case {:?}: the sentence must name the id the ARN carries, got {:?}",
            row.case,
            answer["message"]
        );
    }

    let (status, listed) = mgn.call("ListRemoteSourceActionJobs", &json!({})).await;
    assert_eq!(
        (status, listed["items"].as_array().map(Vec::len)),
        (200, Some(0)),
        "a refused start must record no job, got {status} with {listed:?}"
    );
}

/// RULE, read from the other side: the refusal a caller reads for a resource it addressed by
/// ARN is the SAME refusal — the same `resourceId` and the same sentence — as the one for
/// that resource's id submitted on its own to an operation that takes the typed id.
#[tokio::test]
async fn an_arn_and_the_id_it_carries_are_refused_alike() {
    let (mgn, _connector_arn, action_arn, server_arns) = prepared(1).await;
    // The connector is the kind both forms are reachable for: `StartRemoteSourceActionJob`
    // takes `connectorArn`, `DeleteConnector` and `UpdateConnector` take `connectorID`.
    const UNHELD_CONNECTOR_ID: &str = "connector-00000000000000000";
    let by_arn = json!({
        "remoteSourceActionArns": [action_arn],
        "connectorArn": format!(
            "arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:connector/{UNHELD_CONNECTOR_ID}"
        ),
        "sourceServerArns": server_arns,
    });

    let (arn_status, by_arn_answer) = mgn.call("StartRemoteSourceActionJob", &by_arn).await;
    let (id_status, by_id_answer) = mgn
        .call(
            "DeleteConnector",
            &json!({"connectorID": UNHELD_CONNECTOR_ID}),
        )
        .await;
    for (case, status, answer) in [
        ("addressed by ARN", arn_status, &by_arn_answer),
        ("addressed by its typed id", id_status, &by_id_answer),
    ] {
        assert_eq!(
            (status, error_code(answer)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {status} with {answer:?}"
        );
    }
    let named = |answer: &Value| {
        (
            answer["resourceId"].as_str().map(str::to_string),
            answer["resourceType"].as_str().map(str::to_string),
            answer["message"].as_str().map(str::to_string),
        )
    };
    assert_eq!(
        named(&by_arn_answer),
        named(&by_id_answer),
        "the two forms must name the missing connector alike, got {by_arn_answer:?} against \
         {by_id_answer:?}"
    );
    assert_eq!(
        by_arn_answer["message"].as_str(),
        Some(not_found_message(CONNECTOR_KIND, UNHELD_CONNECTOR_ID).as_str()),
        "the sentence must name the connector's own id, got {:?}",
        by_arn_answer["message"]
    );
}
