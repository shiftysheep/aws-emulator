// SPDX-License-Identifier: CC0-1.0

//! What `UpdateStack` does to the REPLICATION of an `AWS::SecretsManager::Secret` the stack
//! already has, end to end over the wire each service speaks.
//!
//! RULE under test: **a changed property of a resource that exists is applied IN PLACE through
//! the call the owning service publishes for that property**, which for a secret's
//! `ReplicaRegions` is not the update of the secret at all: `UpdateSecret` carries no replica,
//! so a Region the declaration adds is put in force by `ReplicateSecretToRegions` and one it no
//! longer states by `RemoveRegionsFromReplication`. The resource records `UPDATE_COMPLETE`
//! under the same `PhysicalResourceId`, the secret keeps its ARN and its value, and the
//! Regions the owning service reports it replicated to are exactly the ones the declaration
//! states.
//!
//! Why it matters: adding a Region to a secret a stack owns is the documented way to make it
//! readable in a second Region, and a deployment that cannot apply it fails the resource and
//! rolls the whole stack back — so the stack that owns the secret can never be updated again
//! and the only workaround, replacing the secret, moves the ARN every consumer resolved.
//!
//! The rows differ along what the rule generalises over: a Region added to a secret with none,
//! a Region added beside one already replicated to, one of two Regions dropped, the last
//! replica taken away, and — as the boundary — the same list stated again, which asks for
//! neither call.
//!
//! Every observation is one a client makes: the stack's status and its physical id over the
//! awsQuery wire, and the secret's replication over Secrets Manager's own awsJson wire, read
//! both from the Region the stack deployed in and from the Region a replica is in — so what is
//! asserted is that the replica is HELD by the service that owns it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    call, create_stack, member, resource_event_statuses, router, settled_stack, xml_text,
};
use crate::stack_owned_secret_teardown::{secretsmanager, secretsmanager_in};

/// The logical id every row declares its one secret under.
const DECLARED: &str = "Secret";

/// The statuses a stack settles in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The per-resource status the updated secret must record.
const RESOURCE_UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The value every row's secret holds, which no row changes: what the rows are about is the
/// replication, and the value is what must survive it.
const VALUE: &str = "a-plain-text-value";

/// One row: the stack it deploys, the Regions its two declarations state, and the Regions the
/// secret must end up replicated to.
struct Row {
    case: &'static str,
    stack: &'static str,
    created: &'static [&'static str],
    updated: &'static [&'static str],
    /// The `Description` the UPDATE states, which is what gives the boundary row — the one
    /// stating the same Region list again — a change to deploy at all ("No updates are to be
    /// performed" is what a redeclaration of everything earns).
    updated_description: &'static str,
}

/// The Regions the rows replicate to: two the account holds by default, neither of them the
/// Region the stacks deploy in (a secret "is already in" its own Region, so it cannot be
/// replicated there).
const ROWS: &[Row] = &[
    Row {
        // The recorded shape: a Region added to a secret that had none.
        case: "a Region added to a secret with no replica",
        stack: "sm-replica-added",
        created: &[],
        updated: &["us-west-2"],
        updated_description: DESCRIPTION,
    },
    Row {
        case: "a Region added beside one already replicated to",
        stack: "sm-replica-added-beside",
        created: &["us-west-2"],
        updated: &["us-west-2", "eu-west-1"],
        updated_description: DESCRIPTION,
    },
    Row {
        case: "one of two Regions dropped",
        stack: "sm-replica-dropped",
        created: &["us-west-2", "eu-west-1"],
        updated: &["us-west-2"],
        updated_description: DESCRIPTION,
    },
    Row {
        case: "the last replica taken away",
        stack: "sm-replica-emptied",
        created: &["us-west-2"],
        updated: &[],
        updated_description: DESCRIPTION,
    },
    Row {
        // The boundary: the same list stated again asks for neither call, and the change the
        // deployment does carry is applied all the same.
        case: "the same list stated again beside a changed description",
        stack: "sm-replica-unchanged",
        created: &["us-west-2"],
        updated: &["us-west-2"],
        updated_description: "the credential the probe reads, revised",
    },
];

/// The description every row's secret is created with.
const DESCRIPTION: &str = "the credential the probe reads";

/// The name the row's secret is created under, which no update changes.
fn secret_name(row: &Row) -> String {
    format!("{}-secret", row.stack)
}

/// One of the row's two declarations, as the template body a deployment states.
fn template(row: &Row, regions: &[&str], description: &str) -> String {
    let mut properties = json!({
        "Name": secret_name(row),
        "Description": description,
        "SecretString": VALUE,
    });
    if !regions.is_empty() {
        properties["ReplicaRegions"] = regions
            .iter()
            .map(|region| json!({"Region": region}))
            .collect();
    }
    json!({
        "Resources": {
            DECLARED: {
                "Type": "AWS::SecretsManager::Secret",
                "Properties": properties,
            }
        }
    })
    .to_string()
}

/// `UpdateStack` with a new template body.
async fn update_stack(router: &MultiServiceRouter, stack: &str, body: &str) -> (u16, String) {
    call(
        router,
        "UpdateStack",
        &[member("StackName", stack), member("TemplateBody", body)],
    )
    .await
}

/// The Regions AWS Secrets Manager itself reports the secret replicated to, sorted so the
/// assertion is about the SET rather than about the order one call happened to answer in.
async fn replicated_regions(
    router: &MultiServiceRouter,
    case: &str,
    secret_id: &str,
) -> Vec<String> {
    let (code, answered) =
        secretsmanager(router, "DescribeSecret", &json!({"SecretId": secret_id})).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeSecret({secret_id}) must answer 200, got {code} {answered}"
    );
    let mut regions: Vec<String> = answered
        .get("ReplicationStatus")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("Region").and_then(Value::as_str))
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    regions.sort();
    regions
}

/// The physical id the stack reports for the declared secret.
async fn physical_id(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    crate::harness::physical_resource_id(router, case, stack, DECLARED).await
}

#[tokio::test]
async fn a_changed_replica_list_is_applied_to_the_secret_the_stack_has() {
    for row in ROWS {
        let case = row.case;
        // A router of its own per row: what each case is about is its own deployment, not what
        // another row left behind.
        let router = router();

        let (code, body) =
            create_stack(&router, row.stack, &template(row, row.created, DESCRIPTION), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the declared secret to be created, got {settled}"
        );
        let created_id = physical_id(&router, case, row.stack).await;

        let (code, body) = update_stack(
            &router,
            row.stack,
            &template(row, row.updated, row.updated_description),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200, got {code} {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(UPDATE_COMPLETE),
            "case {case:?}: expected the changed declaration to be applied in place, got \
             {settled} after {:?}",
            resource_event_statuses(&router, case, row.stack, DECLARED).await
        );
        let statuses = resource_event_statuses(&router, case, row.stack, DECLARED).await;
        assert!(
            statuses
                .iter()
                .any(|status| status == RESOURCE_UPDATE_COMPLETE),
            "case {case:?}: expected the resource to record {RESOURCE_UPDATE_COMPLETE}, got \
             {statuses:?}"
        );

        // The resource was not replaced: the handle the stack publishes is the one it had.
        let updated_id = physical_id(&router, case, row.stack).await;
        assert_eq!(
            updated_id, created_id,
            "case {case:?}: expected the update to keep the physical id {created_id:?}, got \
             {updated_id:?}"
        );

        // ...and the Regions that service reports the secret replicated to are the declared
        // ones, whichever direction the declaration moved in.
        let mut expected: Vec<String> = row.updated.iter().map(ToString::to_string).collect();
        expected.sort();
        let reported = replicated_regions(&router, case, &created_id).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the secret replicated to {expected:?}, got {reported:?}"
        );

        // ...and a replica is a secret of its own Region, readable there by the name the
        // primary carries.
        for region in row.updated {
            let name = secret_name(row);
            let (code, answered) = secretsmanager_in(
                &router,
                region,
                "DescribeSecret",
                &json!({"SecretId": name}),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected the replica in {region} to be readable there, got \
                 {code} {answered}"
            );
            assert_eq!(
                answered.get("Name").and_then(Value::as_str),
                Some(name.as_str()),
                "case {case:?}: expected the replica in {region} to carry the primary's name, \
                 got {answered}"
            );
        }

        // ...and the value a consumer reads is untouched by the replication.
        let (code, answered) =
            secretsmanager(&router, "GetSecretValue", &json!({"SecretId": created_id})).await;
        assert_eq!(
            code, 200,
            "case {case:?}: GetSecretValue must answer 200, got {code} {answered}"
        );
        assert_eq!(
            answered.get("SecretString").and_then(Value::as_str),
            Some(VALUE),
            "case {case:?}: expected the secret to keep its value, got {answered}"
        );
    }
}
