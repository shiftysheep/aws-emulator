// SPDX-License-Identifier: CC0-1.0

//! That `ApplyPendingMaintenanceAction` decides its answer from the `ResourceIdentifier` ALONE,
//! driven end to end over the awsQuery wire.
//!
//! RULE: the operation reads `ResourceIdentifier` ("The RDS Amazon Resource Name (ARN) of the
//! resource that the pending maintenance action applies to",
//! `smithy_query(query="doc",shape="ApplyPendingMaintenanceActionMessage",
//! member="ResourceIdentifier")`) and answers from it alone — nothing about what else the store
//! holds, or about how often the call is repeated, moves the answer. A value that resolves to no
//! resource of this endpoint is reported by what it ADDRESSES: an ARN of this service naming a
//! resource this endpoint does not hold is reported as that absent resource (HTTP 404,
//! the modelled `ResourceNotFoundFault`), while every value that addresses no resource of this
//! service at all is judged as a PARAMETER VALUE:
//! HTTP 400 with the Query API's
//! `InvalidParameterValue` and the message `Unknown resource: ` followed by the value the member
//! carried, whole and in the caller's own spelling — another vendor's ARN, an ARN carrying no
//! resource identifier, and a bare name included.
//! The operation's modelled `ResourceNotFoundFault`
//! (`smithy_query(query="operation",operation="ApplyPendingMaintenanceAction")` lists it at
//! httpError 404, awsQueryError code `ResourceNotFoundFault`) is what the ARN half answers.
//!
//! The first test spans the rule over the ARN RESOURCE TYPES Amazon RDS publishes for its own
//! resources — the `db` instance ARN of the request's own Region and account that the recorded
//! miss carries is one of them — and over the fields around
//! the type (partition, Region, account) and the forms that are no ARN of this service at all. The
//! second test holds the value fixed and varies everything around the call: what the store holds,
//! how often the call is repeated, and whether a resolving value is still served afterwards.
//!
//! Every call goes over the wire through the harness `db_instances.rs` keeps, and the resources
//! the controls resolve against are stood up through the same implemented operations a client
//! would use.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_cluster_subject_operations::{cluster_arn, create_available_cluster};
use crate::db_instances::{
    call, emulator, expect_error, expect_ok, text, texts, wait_for_settle, REGION,
};
use crate::maintenance_action_absent_resource::{
    apply, assert_reported, ACCOUNT, INVALID_PARAMETER_VALUE, RESOURCE_NOT_FOUND,
    RESOURCE_NOT_FOUND_FAULT, UNKNOWN_RESOURCE,
};

/// The ARN resource types that ADDRESS a resource carrying pending maintenance actions: the DB
/// instance's and the DB cluster's, the two types the controls below resolve against.
const MAINTAINED_RESOURCE_TYPES: [&str; 2] = ["db", "cluster"];

/// The DB instance and the DB cluster this suite stands up, so every row is answered for the
/// value it carries rather than because the account holds nothing at all.
const STORED_INSTANCE: &str = "emu-maint-value-instance";
const STORED_CLUSTER: &str = "emu-maint-value-cluster";

/// The resource types Amazon RDS puts in the ARNs of its own resources, as "Constructing an ARN
/// for Amazon RDS" publishes them — the DB instance (`db`) and DB cluster (`cluster`) this
/// operation reports actions for among them, each asked for here under an identifier nothing
/// creates.
const RDS_ARN_RESOURCE_TYPES: [&str; 12] = [
    "cluster",
    "cluster-endpoint",
    "cluster-pg",
    "cluster-snapshot",
    "db",
    "db-proxy",
    "es",
    "og",
    "pg",
    "ri",
    "secgrp",
    "snapshot",
];

/// Assert the parameter refusal for `resource`: the status, the code, the whole sentence, that the
/// sentence did not shrink to some field parsed out of the value, and that neither the modelled
/// not-found fault nor its sentence is anywhere in the envelope.
async fn expect_unknown_resource(router: &MultiServiceRouter, case: &str, resource: &str) {
    let body = expect_error(
        case,
        apply(router, resource).await,
        400,
        INVALID_PARAMETER_VALUE,
    );
    let message = text(&body, "Message");
    let expected = format!("{UNKNOWN_RESOURCE}{resource}");
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    if let Some((_, last_field)) = resource.rsplit_once(':') {
        assert_ne!(
            message,
            format!("{UNKNOWN_RESOURCE}{last_field}"),
            "case {case:?}: expected the whole value and not the field {last_field:?} inside it, \
             got {message:?}"
        );
    }
    assert!(
        !body.contains(RESOURCE_NOT_FOUND_FAULT) && !message.starts_with(RESOURCE_NOT_FOUND),
        "case {case:?}: expected the parameter refusal and not the modelled not-found fault, got \
         {body}"
    );
    assert_eq!(
        text(&body, "Type"),
        "Sender",
        "case {case:?}: expected a Sender fault, got {body}"
    );
}

/// Assert whichever answer `resource` earns: the absent resource it names when the value addresses
/// one, and otherwise the parameter refusal — that sentence states the value and never the
/// identifier inside it.
///
/// The wording of both sentences is the rule's own suite's
/// ([`crate::maintenance_action_absent_resource::assert_reported`]), so neither is restated here.
async fn expect_reported(
    router: &MultiServiceRouter,
    case: &str,
    resource: &str,
    addressed: Option<&str>,
) {
    assert_reported(router, case, resource, addressed).await;
    if let Some(identifier) = addressed {
        assert_ne!(
            resource, identifier,
            "case {case:?}: a row that addresses {identifier:?} must carry the value it was \
             written with"
        );
    }
}

/// Stand up one available DB cluster and one available DB instance.
async fn seed(router: &MultiServiceRouter) {
    create_available_cluster(router, STORED_CLUSTER, "aurora-postgresql", &[]).await;
    expect_ok(
        "the instance the controls resolve against",
        call(
            router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", STORED_INSTANCE),
                ("Engine", "postgres"),
                ("DBInstanceClass", "db.t3.micro"),
            ],
        )
        .await,
    );
    wait_for_settle();
}

/// RULE: every value that resolves to nothing is answered from the value alone — as the absent
/// resource it addresses, or as the value it carried.
#[tokio::test]
async fn every_unresolvable_resource_identifier_is_answered_from_the_value_alone() {
    let router = emulator();
    seed(&router).await;

    // One identifier, asked for under every resource type an RDS ARN can carry: each addresses a
    // resource of this service, so each is reported as the absent resource it names.
    for resource_type in RDS_ARN_RESOURCE_TYPES {
        let case = format!("an ARN of resource type {resource_type} naming nothing");
        let resource =
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:{resource_type}:emu-maint-value-absent");
        expect_reported(&router, &case, &resource, Some("emu-maint-value-absent")).await;
    }

    // The fields AROUND the resource type, over the two types this operation acts on:
    // another Region, another account, another partition, an identifier at each end of the
    // length a DB identifier admits ("1 to 63 letters, numbers, or hyphens",
    // `smithy_query(query="doc",shape="CreateDBInstanceMessage",member="DBInstanceIdentifier")`)
    // and one character past it, a near-miss of a stored resource and a stored resource's own
    // identifier under the other type.
    let longest = format!("e{}", "m".repeat(62));
    let past_the_bound = format!("e{}", "m".repeat(63));
    // (case, the value, the resource identifier it addresses)
    let mut rows: Vec<(String, String, Option<String>)> = Vec::new();
    for resource_type in MAINTAINED_RESOURCE_TYPES {
        for (field, identifier) in [
            ("another Region", "emu-maint-value-absent".to_string()),
            ("another account", "emu-maint-value-absent".to_string()),
            ("the China partition", "emu-maint-value-cn".to_string()),
            ("a GovCloud partition", "emu-maint-value-gov".to_string()),
            ("a one-character identifier", "e".to_string()),
            (
                "an identifier as long as the member admits",
                longest.clone(),
            ),
            (
                "an identifier one character past that bound",
                past_the_bound.clone(),
            ),
            (
                "a near-miss of the stored instance",
                format!("{STORED_INSTANCE}-2"),
            ),
            ("the stored cluster's identifier", STORED_CLUSTER.to_string()),
            (
                "the stored instance's identifier",
                STORED_INSTANCE.to_string(),
            ),
            (
                "an upper-case spelling of the stored instance",
                STORED_INSTANCE.to_ascii_uppercase(),
            ),
        ] {
            let resource = match field {
                "another Region" => {
                    format!("arn:aws:rds:eu-west-1:{ACCOUNT}:{resource_type}:{identifier}")
                }
                "another account" => {
                    format!("arn:aws:rds:{REGION}:210987654321:{resource_type}:{identifier}")
                }
                "the China partition" => {
                    format!("arn:aws-cn:rds:cn-north-1:{ACCOUNT}:{resource_type}:{identifier}")
                }
                "a GovCloud partition" => format!(
                    "arn:aws-us-gov:rds:us-gov-west-1:{ACCOUNT}:{resource_type}:{identifier}"
                ),
                _ => format!("arn:aws:rds:{REGION}:{ACCOUNT}:{resource_type}:{identifier}"),
            };
            // The one pair that DOES resolve is the control at the end of this test, not a row.
            if resource == format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:{STORED_INSTANCE}")
                || resource == format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:{STORED_CLUSTER}")
            {
                continue;
            }
            let addressed = Some(identifier.clone());
            rows.push((
                format!("a {resource_type} ARN with {field}"),
                resource,
                addressed,
            ));
        }
    }
    // And the forms that are no ARN of this service at all.
    rows.extend([
        (
            "another vendor's ARN".to_string(),
            format!("arn:aws:ec2:{REGION}:{ACCOUNT}:instance:i-0a1b2c3d4e5f60718"),
            None,
        ),
        (
            "an ARN with no identifier after its resource type".to_string(),
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:"),
            None,
        ),
        (
            "a cluster ARN with no identifier after its resource type".to_string(),
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:"),
            None,
        ),
        (
            "the stored instance's bare identifier, which is no ARN".to_string(),
            STORED_INSTANCE.to_string(),
            None,
        ),
        (
            "the stored cluster's bare identifier, which is no ARN".to_string(),
            STORED_CLUSTER.to_string(),
            None,
        ),
        (
            "a value of no identifier shape at all".to_string(),
            "not-an-rds-resource?".to_string(),
            None,
        ),
    ]);

    for (case, resource, addressed) in &rows {
        expect_reported(&router, case, resource, addressed.as_deref()).await;
    }

    // The controls: each stored resource's own ARN resolves and is answered with its own
    // pending-action report, so the rows above are about the value and not about the call.
    for (case, resource) in [
        (
            "the stored instance's ARN",
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:{STORED_INSTANCE}"),
        ),
        ("the stored cluster's ARN", cluster_arn(STORED_CLUSTER)),
    ] {
        let served = expect_ok(case, apply(&router, &resource).await);
        assert_eq!(
            text(&served, "ResourceIdentifier"),
            resource,
            "case {case:?}: expected the report to name the resolved resource, got {served}"
        );
    }
}

/// RULE, held against everything around the call: the answer depends on the value alone, and it
/// is a refusal — nothing it names comes into existence.
#[tokio::test]
async fn the_refusal_depends_on_the_value_alone_and_creates_nothing() {
    let router = emulator();
    // A value that addresses no resource of this service at all, so the refusal this test follows
    // is the parameter one.
    let absent = "emu-maint-value-probe".to_string();

    // An EMPTY store: the answer is already the one the value earns.
    expect_unknown_resource(&router, "an empty store", &absent).await;
    // Asked again, the same answer: a refused call leaves nothing a later call could resolve.
    expect_unknown_resource(&router, "the same call a second time", &absent).await;

    // Now the account holds resources of both kinds, none of them the one the value names.
    seed(&router).await;
    expect_unknown_resource(&router, "a store holding other resources", &absent).await;
    expect_unknown_resource(&router, "that store, asked again", &absent).await;

    // Every refusal was a refusal: the store still holds exactly the instance the seed created,
    // and the identifier the value carried resolves to no DB instance.
    let page = expect_ok(
        "the instances the account holds after the refusals",
        call(&router, "DescribeDBInstances", &[("", ""); 0]).await,
    );
    assert_eq!(
        texts(&page, "DBInstanceIdentifier"),
        vec![STORED_INSTANCE.to_string()],
        "a refused maintenance action must store nothing, got {page}"
    );
    expect_error(
        "describe the instance the refusals named",
        call(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", "emu-maint-value-probe")],
        )
        .await,
        404,
        "DBInstanceNotFound",
    );

    // And a value that DOES resolve is served in the same emulator, so the refusals above are
    // about the value and not about the call.
    let resolved = expect_ok(
        "the stored instance's own ARN",
        apply(
            &router,
            &format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:{STORED_INSTANCE}"),
        )
        .await,
    );
    assert_eq!(
        text(&resolved, "ResourceIdentifier"),
        format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:{STORED_INSTANCE}"),
        "expected the report to name the resolved resource, got {resolved}"
    );
}
