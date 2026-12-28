// SPDX-License-Identifier: CC0-1.0

//! How a State Manager association that runs an Automation runbook SUPPLIES that runbook's
//! parameters, end to end over the front door.
//!
//! RULE under test: a runbook parameter an association binds to its TARGETS is supplied — the
//! parameter named by `AutomationTargetParameterName` ("the parameter name used as the target
//! resource for the rate-controlled association", whose values come from the targets the
//! association runs on) and every parameter a `TargetMaps` entry keys ("a key-value mapping of
//! document parameters to target resources") — so a write that names a required parameter that
//! way is served rather than refused for leaving it without a value, exactly as an Automation
//! start of the same runbook is. A required parameter named NO way at all is still refused,
//! naming it.
//!
//! Every case goes through the wire a client uses — `POST /` with `X-Amz-Target:
//! AmazonSSM.<Operation>` and an `awsJson1_1` body, on the router this crate's suites share —
//! and every association a case asserts on is read back through `DescribeAssociation`, so no
//! row can pass on an echoed request.
//!
//! The rows span what the rule generalises over: WHICH write carries it (the single create, an
//! entry of a batch, the update of an association in force), WHICH way the parameter is
//! supplied (the target parameter, a target map, the write's own `Parameters`), and the
//! contrast of a required parameter nothing supplies.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

/// An Automation runbook Systems Manager publishes, which declares `BucketName` with no
/// default — so the runbook requires a value for it from whoever runs it
/// (`state::PUBLISHED_DOCUMENTS`).
const RUNBOOK: &str = "AWS-EnableS3BucketEncryption";

/// The parameter that runbook requires.
const REQUIRED_PARAMETER: &str = "BucketName";

/// A cron schedule an association is applied on ("a cron expression when the association will
/// be applied to the targets", `CreateAssociationRequest$ScheduleExpression`).
const SCHEDULE: &str = "cron(0 2 ? * SAT *)";

/// The targets a rate-controlled association runs on: a tag criterion, which is how an estate
/// names the resources an association applies to.
fn tag_targets() -> Value {
    json!([{ "Key": "tag:Patch Group", "Values": ["production"] }])
}

/// How one write supplies the runbook's required parameter.
struct Supplied {
    /// What it is, for a case label.
    case: &'static str,
    /// The members the write carries beside the document name.
    members: Value,
    /// The refusal the write is answered with, or `None` for a write that is served.
    refused: Option<String>,
}

/// The ways a write of an automation association supplies — or fails to supply — the one
/// parameter its runbook requires.
fn supplied_rows() -> Vec<Supplied> {
    vec![
        Supplied {
            case: "the required parameter bound to the targets, with rate control",
            members: json!({
                "AutomationTargetParameterName": REQUIRED_PARAMETER,
                "Targets": tag_targets(),
                "ScheduleExpression": SCHEDULE,
                "ApplyOnlyAtCronInterval": true,
                "MaxConcurrency": "1",
                "MaxErrors": "1",
            }),
            refused: None,
        },
        Supplied {
            case: "the required parameter bound to the targets and nothing else",
            members: json!({
                "AutomationTargetParameterName": REQUIRED_PARAMETER,
                "Targets": tag_targets(),
            }),
            refused: None,
        },
        Supplied {
            case: "the required parameter keyed by a target map",
            members: json!({ "TargetMaps": [{ REQUIRED_PARAMETER: ["a-bucket"] }] }),
            refused: None,
        },
        Supplied {
            case: "the required parameter carried by the write's own parameters",
            members: json!({
                "Parameters": { REQUIRED_PARAMETER: ["a-bucket"] },
                "Targets": tag_targets(),
            }),
            refused: None,
        },
        Supplied {
            case: "the required parameter supplied no way at all",
            members: json!({ "Targets": tag_targets() }),
            refused: Some(format!("Parameter \"{REQUIRED_PARAMETER}\" requires a value.")),
        },
        Supplied {
            case: "a target parameter naming something else, the required one left out",
            members: json!({
                "AutomationTargetParameterName": "NotDeclared",
                "Targets": tag_targets(),
            }),
            refused: Some("Parameter \"NotDeclared\" is not defined in the document.".to_string()),
        },
    ]
}

/// The body of one write: the runbook, the association name that tells the rows apart, and the
/// members the row carries.
fn write_body(case: &str, members: &Value) -> Value {
    let mut body = json!({
        "Name": RUNBOOK,
        "AssociationName": association_name(case),
    });
    let (Value::Object(body_members), Value::Object(row)) = (&mut body, members) else {
        panic!("case {case:?}: a write body and its members are objects");
    };
    for (member, value) in row {
        body_members.insert(member.clone(), value.clone());
    }
    body
}

/// An `AssociationName` for one row (the modelled pattern admits letters, digits, dot, dash
/// and underscore).
fn association_name(case: &str) -> String {
    let case: String = case
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() {
                letter
            } else {
                '-'
            }
        })
        .collect();
    format!("Automation-{case}")
}

/// `DescribeAssociation` of `association_id`, asserted to have been served.
async fn described(router: &MultiServiceRouter, case: &str, association_id: &str) -> Value {
    let (status, body) = call(
        router,
        "DescribeAssociation",
        &json!({ "AssociationId": association_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAssociation, got {status} with {body}"
    );
    body["AssociationDescription"].clone()
}

/// RULE: every way of supplying the runbook's required parameter is served by the CREATE, and
/// the association it persisted reports what the write bound — read back through the describe.
#[tokio::test]
async fn a_create_binds_the_runbooks_parameter_to_its_targets() {
    let router = router();

    for row in supplied_rows() {
        let case = row.case;
        let body = write_body(case, &row.members);
        let (status, response) = call(&router, "CreateAssociation", &body).await;

        let Some(refused) = row.refused else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} with {response}"
            );
            let description = &response["AssociationDescription"];
            let association_id = description["AssociationId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a create mints an id: {description}"));
            assert_eq!(
                description["Name"].as_str(),
                Some(RUNBOOK),
                "case {case:?}: expected the runbook it applies, got {description}"
            );
            // Read back through the service's own reader: the association exists, and reports
            // the targeting the write bound its parameter through.
            let read = described(&router, case, association_id).await;
            assert_eq!(
                read["AssociationId"].as_str(),
                Some(association_id),
                "case {case:?}: expected the describe to report the created association, got \
                 {read}"
            );
            assert_eq!(
                read["AutomationTargetParameterName"],
                row.members["AutomationTargetParameterName"],
                "case {case:?}: expected the target parameter the write named, got {read}"
            );
            if let Some(schedule) = row.members["ScheduleExpression"].as_str() {
                assert_eq!(
                    read["ScheduleExpression"].as_str(),
                    Some(schedule),
                    "case {case:?}: expected the schedule the write named, got {read}"
                );
            }
            continue;
        };

        assert_eq!(
            (status, error_code(&response), error_message(&response)),
            (400, "InvalidParameters".to_string(), refused.clone()),
            "case {case:?}: expected the refusal {refused:?}, got {status} with {response}"
        );
    }
}

/// RULE, the other two writes: an entry of a BATCH and an UPDATE read the association's
/// parameters the same way the create does, so a parameter bound to the targets is supplied for
/// all three.
#[tokio::test]
async fn a_batch_entry_and_an_update_bind_it_the_same_way() {
    let router = router();

    for row in supplied_rows() {
        let case = row.case;

        // The batch: an entry is created, or the call is refused in whole with the reading's
        // own modelled error — the reading behind it is the single create's.
        let (status, parsed) = call(
            &router,
            "CreateAssociationBatch",
            &json!({ "Entries": [write_body(&format!("batch {case}"), &row.members)] }),
        )
        .await;
        match &row.refused {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the batch to be served, got {status} with {parsed}"
                );
                assert!(
                    parsed["Successful"][0]["AssociationId"].is_string(),
                    "case {case:?}: expected the entry to be created, got {parsed}"
                );
            }
            Some(refused) => assert_eq!(
                (status, error_code(&parsed), error_message(&parsed)),
                (400, "InvalidParameters".to_string(), refused.clone()),
                "case {case:?}: expected the call refused with {refused:?}, got {status} with \
                 {parsed}"
            ),
        }
    }

    // The update: an association created with its parameter bound to the targets keeps being
    // served when a later update changes something else about it, since the binding the version
    // in force carries is still a value for that parameter.
    let case = "an update of an association whose parameter is bound to its targets";
    let (created, body) = call(
        &router,
        "CreateAssociation",
        &json!({
            "Name": RUNBOOK,
            "AssociationName": association_name(case),
            "AutomationTargetParameterName": REQUIRED_PARAMETER,
            "Targets": tag_targets(),
            "ScheduleExpression": SCHEDULE,
        }),
    )
    .await;
    assert_eq!(
        created, 200,
        "case {case:?}: the association must be created first, got {created} with {body}"
    );
    let association_id = body["AssociationDescription"]["AssociationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a create mints an id: {body}"))
        .to_string();
    let (status, updated) = call(
        &router,
        "UpdateAssociation",
        &json!({
            "AssociationId": association_id,
            "ScheduleExpression": "cron(0 3 ? * SUN *)",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update to be served, got {status} with {updated}"
    );
    let read = described(&router, case, &association_id).await;
    assert_eq!(
        read["ScheduleExpression"].as_str(),
        Some("cron(0 3 ? * SUN *)"),
        "case {case:?}: expected the schedule the update named, got {read}"
    );
    assert_eq!(
        read["AutomationTargetParameterName"].as_str(),
        Some(REQUIRED_PARAMETER),
        "case {case:?}: expected the target parameter to be carried forward, got {read}"
    );
}
