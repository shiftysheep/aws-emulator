// SPDX-License-Identifier: CC0-1.0

//! What a rollback reports about a resource whose create NEVER produced one.
//!
//! RULE: CloudFormation opens a deletion only against a resource that exists, so the rollback of
//! a create reports a logical resource whose create produced no physical resource by its
//! completion alone — `CREATE_IN_PROGRESS`, `CREATE_FAILED`, `DELETE_COMPLETE`, with no
//! `DELETE_IN_PROGRESS` between them, because no delete is ever started — while a resource of
//! the same rollback that WAS created is deleted and reports both halves of that deletion. The
//! event stream is what a client reads to decide whether a failed resource ever existed, so a
//! deletion reported against a resource nothing created tells it a physical resource was made
//! and removed when none ever was.
//!
//! The rows differ along what the rule generalises over: WHO refused the create — the service
//! that owns the type, reached because the pre-deployment validations were off, or
//! CloudFormation's own existence check with them on — and the TYPE of the resource whose create
//! was refused. The first row also carries a resource the same create really did make, which
//! is the contrast the rule turns on: that one's deletion is opened and completed.
//!
//! Nothing here waits a fixed time: a stack operation's terminal status is a stored due instant,
//! so every deployment is LOOKED AT AGAIN until the stack settles or the shared waiter's
//! deadline passes, and no assertion is made about elapsed time.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamic_references::{parameter_value, put_parameter};
use crate::stack_lifecycle::{
    acknowledging_iam, create_stack, iam, member, resource_event_statuses, router, settled_stack,
    xml_text,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical id every row declares the resource whose create is refused under.
const REFUSED: &str = "Taken";

/// The logical id the first row declares the resource its create really makes under.
const MADE: &str = "Made";

/// The name of the parameter that resource takes, and the value it carries — written through
/// Systems Manager's own wire before the stack is deployed, so the stack really made it and
/// really released it.
const MADE_PARAMETER: &str = "/rollback-unprovisioned/made";

/// What one row deploys and what it expects.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The template the row deploys.
    template: String,
    /// The members the create carries beside the template.
    extra: Vec<(String, String)>,
    /// Whether the row's create also made a resource the rollback must really delete.
    made_a_resource: bool,
}

/// The names held OUTSIDE any stack, which the rows whose create the OWNING service refuses
/// collide with: a parameter a client wrote and a role a client created.
const HELD_PARAMETER: &str = "/rollback-unprovisioned/held";
const HELD_ROLE: &str = "rollback-unprovisioned-held";

/// The stack that MANAGES a name of the Region, and the parameter name it manages — the row
/// whose create CloudFormation's own pre-deployment check refuses collides with it.
const OWNER_STACK: &str = "rollback-unprovisioned-owner";
const OWNED_PARAMETER: &str = "/rollback-unprovisioned/owned";

/// A template declaring one `AWS::SSM::Parameter` under `name`. The type's required properties
/// are its `Type` and its `Value` (source: the CloudFormation resource reference for
/// `AWS::SSM::Parameter`).
fn parameter(name: &str, value: &str) -> serde_json::Value {
    json!({
        "Type": "AWS::SSM::Parameter",
        "Properties": { "Name": name, "Type": "String", "Value": value }
    })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the owning service refuses the create, beside a resource the same create made",
            stack: "rollback-unprovisioned-handler",
            template: json!({"Resources": {
                MADE: parameter(MADE_PARAMETER, "deployed"),
                // Declared AFTER the resource it depends on, so the create that fails is
                // reached only once the other resource really exists.
                REFUSED: {
                    "Type": "AWS::SSM::Parameter",
                    "DependsOn": MADE,
                    "Properties": {
                        "Name": HELD_PARAMETER,
                        "Type": "String",
                        "Value": "mine"
                    }
                }
            }})
            .to_string(),
            // With the pre-deployment validations OFF the create reaches the owning service,
            // which is what refuses it.
            extra: vec![member("DisableValidation", "true")],
            made_a_resource: true,
        },
        Row {
            case: "CloudFormation's own check refuses a name another live stack of the Region \
                   manages",
            stack: "rollback-unprovisioned-validated",
            template: json!({"Resources": {
                REFUSED: parameter(OWNED_PARAMETER, "mine")
            }})
            .to_string(),
            // The pre-deployment validations are left ON, so what refuses this create is
            // CloudFormation's own record of which stack manages the name.
            extra: Vec::new(),
            made_a_resource: false,
        },
        Row {
            case: "a role name held outside any stack: another type, refused by the service \
                   that owns it",
            stack: "rollback-unprovisioned-role",
            template: json!({"Resources": {
                REFUSED: {
                    "Type": "AWS::IAM::Role",
                    "Properties": {
                        "RoleName": HELD_ROLE,
                        "AssumeRolePolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Principal": { "Service": "glue.amazonaws.com" },
                                "Action": "sts:AssumeRole"
                            }]
                        }
                    }
                }
            }})
            .to_string(),
            extra: acknowledging_iam(&[member("DisableValidation", "true")]),
            made_a_resource: false,
        },
    ]
}

/// The statuses the stack's event stream carries for `logical_id`, OLDEST first — the order the
/// deployment reported them in.
async fn reported(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> Vec<String> {
    let mut statuses = resource_event_statuses(router, case, stack, logical_id).await;
    statuses.reverse();
    statuses
}

/// RULE: the rollback of a create reports a resource nothing created by its completion alone,
/// and opens a deletion only against one that really exists.
#[tokio::test]
async fn a_rollback_opens_no_deletion_for_a_resource_nothing_created() {
    let router = router();

    // The name another live stack of the Region MANAGES, which is what CloudFormation's own
    // pre-deployment check refuses a second deployment for.
    let (code, body) = create_stack(
        &router,
        OWNER_STACK,
        &json!({"Resources": { "Owned": parameter(OWNED_PARAMETER, "owned") }}).to_string(),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "the owning stack must be created first, got {code} {body}"
    );
    let described = settled_stack(&router, "the owning stack", OWNER_STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "the owning stack must complete, got {described}"
    );

    // ...and the names held OUTSIDE any stack: a parameter a client wrote, and a role a client
    // created. Neither is managed by a stack, so each create is left to the service that owns
    // the type.
    put_parameter(
        &router,
        "a client's own parameter",
        HELD_PARAMETER,
        "String",
        "live",
    )
    .await;
    let (code, body) = iam(
        &router,
        "CreateRole",
        &[
            ("RoleName", HELD_ROLE),
            (
                "AssumeRolePolicyDocument",
                &json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "Service": "glue.amazonaws.com" },
                        "Action": "sts:AssumeRole"
                    }]
                })
                .to_string(),
            ),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "a client's own role must be created first, got {code} {body}"
    );

    for row in rows() {
        let case = row.case;
        let (code, body) = create_stack(&router, row.stack, &row.template, &row.extra).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the creation starts and the stack \
             reports the outcome — got {code} {body}"
        );
        let described = settled_stack(&router, case, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the failed create to roll back, got {settled:?} ({described})"
        );

        // The resource whose create produced nothing: its disposal is its completion alone.
        let events = reported(&router, case, row.stack, REFUSED).await;
        assert!(
            !events.contains(&resource_status::DELETE_IN_PROGRESS.to_string()),
            "case {case:?}: expected no deletion opened against a resource nothing created, got \
             {events:?}"
        );
        assert_eq!(
            events.last().map(String::as_str),
            Some(resource_status::DELETE_COMPLETE),
            "case {case:?}: expected the disposal to be the resource's last event, got {events:?}"
        );
        assert!(
            events.contains(&resource_status::CREATE_FAILED.to_string()),
            "case {case:?}: expected the refused create to be reported, got {events:?}"
        );

        if row.made_a_resource {
            // The create's own event sequence, for a resource the owning service refused after
            // the deployment had reported it under way.
            let expected: Vec<String> = [
                resource_status::CREATE_IN_PROGRESS,
                resource_status::CREATE_FAILED,
                resource_status::DELETE_COMPLETE,
            ]
            .iter()
            .map(|status| (*status).to_string())
            .collect();
            assert_eq!(
                events, expected,
                "case {case:?}: expected the three events of a resource nothing created, got \
                 {events:?}"
            );

            // ...and the CONTRAST: the resource the same create really made is deleted, with
            // both halves of that deletion reported and the resource itself gone from the
            // service that held it.
            let made = reported(&router, case, row.stack, MADE).await;
            let opened = made
                .iter()
                .position(|event| event == resource_status::DELETE_IN_PROGRESS);
            let completed = made
                .iter()
                .position(|event| event == resource_status::DELETE_COMPLETE);
            assert!(
                opened.is_some() && completed > opened,
                "case {case:?}: expected the created resource's deletion to be opened and then \
                 completed, got {made:?}"
            );
            assert_eq!(
                parameter_value(&router, MADE_PARAMETER).await,
                None,
                "case {case:?}: expected the rollback to have really deleted {MADE_PARAMETER}"
            );
        }
    }

    // Nothing the deployments collided with was touched: the client's parameter and the one the
    // owning stack manages each still carry the value they were written with.
    assert_eq!(
        parameter_value(&router, HELD_PARAMETER).await,
        Some("live".to_string()),
        "the client's own parameter must be left exactly as it was"
    );
    assert_eq!(
        parameter_value(&router, OWNED_PARAMETER).await,
        Some("owned".to_string()),
        "the owning stack's parameter must be left exactly as it was"
    );
}
