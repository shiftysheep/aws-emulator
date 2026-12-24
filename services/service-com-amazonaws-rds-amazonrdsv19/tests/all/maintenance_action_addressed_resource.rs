// SPDX-License-Identifier: CC0-1.0

//! Which form a `ResourceIdentifier` takes, and which part of that form moves the answer
//! `ApplyPendingMaintenanceAction` gives a value that resolves to nothing.
//!
//! RULE: a value that resolves to no resource of this endpoint is reported by what it ADDRESSES:
//! an ARN of this service that names a resource this endpoint does not hold is reported as that
//! absent resource — the modelled
//! `ResourceNotFoundFault` (`smithy_query(query="operation",
//! operation="ApplyPendingMaintenanceAction")` lists it at httpError 404 with awsQueryError code
//! `ResourceNotFoundFault`, "The specified resource ID was not found") and `Resource not found: `
//! followed by the resource identifier the ARN carries — while every other value is judged as a
//! parameter VALUE: the Query API's `InvalidParameterValue` at HTTP 400 and the fixed text
//! `Unknown resource: ` followed by that value, whole. So an ARN whose resource type is a DB
//! instance's (`db`) reads as an ARN of any other type of this service, while another vendor's ARN
//! and a value that is no ARN at all read as the value they are. Neither the Region, nor the
//! account, nor the partition the ARN names moves the answer
//! either.
//!
//! What the table varies is the FORM of the value: each row takes one absent resource identifier
//! and asks for it under BOTH maintained resource types — and, for each, in several partitions,
//! Regions and accounts — then asks for the SAME identifier in the forms that address no
//! resource of this service at all (another vendor's ARN, the bare
//! identifier). So one identifier is asked for in every form and only whether it addresses a
//! resource of this service moves the answer. The rows span both resource kinds, an identifier at
//! each end of the length the
//! member admits, and a store that holds a resource of each kind, which the controls at the end
//! resolve through. The sentence each half carries is read from the suite that owns the rule
//! (`all/maintenance_action_absent_resource.rs`), so it is stated in exactly one place.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, text, wait_for_settle, REGION};
// The suite that owns the rule owns the wording of both sentences; this one asserts through it so
// neither is restated here.
use crate::maintenance_action_absent_resource::assert_reported;

/// The canonical account id every generated emulator presents, and so the account every ARN this
/// service mints belongs to.
const ACCOUNT: &str = "000000000000";

/// The DB instance and the DB cluster this suite stands up, so every row is answered about the
/// value it carries and never because the account holds nothing of that kind.
const STORED_INSTANCE: &str = "emu-addr-stored-instance";
const STORED_CLUSTER: &str = "emu-addr-stored-cluster";

/// An ARN of this service in `region`, `account` and `partition`, over `resource_type` and
/// `identifier` — the one place this suite composes a value, so a row differs only in the field it
/// names.
fn rds_arn(
    partition: &str,
    region: &str,
    account: &str,
    resource_type: &str,
    identifier: &str,
) -> String {
    format!("arn:{partition}:rds:{region}:{account}:{resource_type}:{identifier}")
}

/// `ApplyPendingMaintenanceAction` over `resource`, with one documented action and opt-in pairing,
/// so nothing but the identifier can decide the answer.
async fn apply(router: &MultiServiceRouter, resource: &str) -> (u16, String) {
    call(
        router,
        "ApplyPendingMaintenanceAction",
        &[
            ("ResourceIdentifier", resource),
            ("ApplyAction", "system-update"),
            ("OptInType", "immediate"),
        ],
    )
    .await
}

/// Assert the answer for an ARN ADDRESSING a resource of this service that names none of this
/// store: the absent resource it names, by the identifier the ARN carries — never the value whole.
async fn expect_absent(router: &MultiServiceRouter, case: &str, resource: &str, identifier: &str) {
    assert_reported(router, case, resource, Some(identifier)).await;
}

/// Assert the PARAMETER-VALUE answer for `resource`: HTTP 400 and the value echoed whole, never
/// the modelled not-found fault.
async fn expect_bad_value(router: &MultiServiceRouter, case: &str, resource: &str) {
    assert_reported(router, case, resource, None).await;
}

/// The longest identifier `CreateDBInstance` documents for a DB instance: "1 to 63 letters,
/// numbers, or hyphens" (`smithy_query(query="doc",shape="CreateDBInstanceMessage",
/// member="DBInstanceIdentifier")`), so one row asks at the far end of what the member admits.
fn longest_identifier() -> String {
    let mut identifier = String::from("emu-addr-");
    while identifier.len() < 63 {
        identifier.push('z');
    }
    identifier
}

/// RULE: for one and the same absent resource identifier, every form of the value earns the answer
/// its form does — the absent resource for an ARN of this service, the parameter refusal echoing
/// what the caller sent for every other form.
#[tokio::test]
async fn only_the_resource_type_of_an_unresolvable_value_moves_the_answer_it_earns() {
    let router = emulator();
    expect_ok(
        "the instance the controls resolve against",
        call(
            &router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", STORED_INSTANCE),
                ("Engine", "postgres"),
                ("DBInstanceClass", "db.t3.micro"),
            ],
        )
        .await,
    );
    expect_ok(
        "the cluster the controls resolve against",
        call(
            &router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", STORED_CLUSTER),
                ("Engine", "aurora-postgresql"),
            ],
        )
        .await,
    );
    wait_for_settle();

    let long = longest_identifier();
    // (case, the identifier no resource of either kind exists for)
    let rows: Vec<(&str, String)> = vec![
        ("a resource nothing created", "emu-addr-absent".to_string()),
        ("a one-character identifier", "a".to_string()),
        (
            "an identifier as long as the member admits",
            long.clone(),
        ),
        (
            "a near-miss of the stored instance's identifier",
            format!("{STORED_INSTANCE}-2"),
        ),
        (
            "a near-miss of the stored cluster's identifier",
            format!("{STORED_CLUSTER}-2"),
        ),
    ];

    for (case, identifier) in &rows {
        // Every ARN naming a DB INSTANCE: the Region, the account and the partition do not move
        // the answer, so each is varied here.
        for (form, resource) in [
            (
                "as a DB instance of this Region and account",
                rds_arn("aws", REGION, ACCOUNT, "db", identifier),
            ),
            (
                "as a DB instance of another Region",
                rds_arn("aws", "eu-west-1", ACCOUNT, "db", identifier),
            ),
            (
                "as a DB instance of the China partition",
                rds_arn("aws-cn", "cn-north-1", ACCOUNT, "db", identifier),
            ),
        ] {
            let case = format!("{case}, {form}");
            expect_absent(&router, &case, &resource, identifier).await;
        }

        // And every ARN naming a DB CLUSTER: the same fields are varied, and each is reported as
        // the absent cluster it names, whatever Region, account or partition the ARN states.
        for (form, resource) in [
            (
                "as a DB cluster of this Region and account",
                rds_arn("aws", REGION, ACCOUNT, "cluster", identifier),
            ),
            (
                "as a DB cluster of another account",
                rds_arn("aws", REGION, "210987654321", "cluster", identifier),
            ),
            (
                "as a DB cluster of the China partition",
                rds_arn("aws-cn", "cn-north-1", ACCOUNT, "cluster", identifier),
            ),
        ] {
            let case = format!("{case}, {form}");
            expect_absent(&router, &case, &resource, identifier).await;
        }

        // A resource type that carries no maintenance action is still a resource of this service,
        // so it is reported the same way.
        expect_absent(
            &router,
            &format!("{case}, under a resource type that carries no maintenance action"),
            &rds_arn("aws", REGION, ACCOUNT, "snapshot", identifier),
            identifier,
        )
        .await;

        // And every form that addresses no resource of this service: the endpoint resolves none of
        // them, so each is the value the caller has to correct, echoed whole.
        for (form, resource) in [
            (
                "under another vendor's namespace",
                rds_arn("aws", REGION, ACCOUNT, "cluster", identifier).replace(":rds:", ":ec2:"),
            ),
            ("as the bare identifier, which is no ARN", identifier.clone()),
        ] {
            let case = format!("{case}, {form}");
            expect_bad_value(&router, &case, &resource).await;
        }
    }

    // Each stored resource's identifier under the OTHER kind's resource type: the identifier of a
    // resource this account DOES hold names nothing under the other type, and is answered as that
    // type's own miss.
    expect_absent(
        &router,
        "the stored instance's identifier under the cluster resource type",
        &rds_arn("aws", REGION, ACCOUNT, "cluster", STORED_INSTANCE),
        STORED_INSTANCE,
    )
    .await;
    expect_absent(
        &router,
        "the stored cluster's identifier under the DB instance resource type",
        &rds_arn("aws", REGION, ACCOUNT, "db", STORED_CLUSTER),
        STORED_CLUSTER,
    )
    .await;

    // The controls: each stored resource's own ARN resolves and is answered with its
    // pending-action report, so the rows above are about the value and not about the call.
    for (case, resource) in [
        (
            "the stored instance's ARN",
            rds_arn("aws", REGION, ACCOUNT, "db", STORED_INSTANCE),
        ),
        (
            "the stored cluster's ARN",
            rds_arn("aws", REGION, ACCOUNT, "cluster", STORED_CLUSTER),
        ),
    ] {
        let served = expect_ok(case, apply(&router, &resource).await);
        assert_eq!(
            text(&served, "ResourceIdentifier"),
            resource,
            "case {case:?}: expected the report to name the resolved resource, got {served}"
        );
    }
}
