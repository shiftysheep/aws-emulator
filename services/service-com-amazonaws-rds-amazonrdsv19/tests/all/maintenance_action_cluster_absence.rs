// SPDX-License-Identifier: CC0-1.0

//! How `ApplyPendingMaintenanceAction` reports a `ResourceIdentifier` that resolves to nothing,
//! driven end to end over the awsQuery wire.
//!
//! RULE: a `ResourceIdentifier` that resolves to nothing is reported by what the value ADDRESSES.
//! An ARN of this service
//! (`arn:aws:rds:<region>:<account>:<resource-type>:<identifier>`) that names a resource this
//! endpoint
//! does not hold is reported as that absent resource: the modelled `ResourceNotFoundFault`
//! (`smithy_query(query="operation", operation="ApplyPendingMaintenanceAction")` lists it at
//! HTTP 404 with awsQuery code `ResourceNotFoundFault`, "The specified resource ID was not
//! found.") and `Resource not found: ` followed by the resource identifier the ARN carries. Every
//! other value is judged as the parameter VALUE it is: `InvalidParameterValue` (HTTP 400) and
//! `Unknown resource: ` followed by the value the member carried, WHOLE — another vendor's ARN, an
//! ARN carrying no resource identifier at all, and a value
//! that is no ARN at all.
//!
//! The rows span what the rule generalises over: the resource type the value names, and — for
//! the cluster half — the ARN's region, account and partition, the identifier's length at the
//! bound `DBClusterIdentifier` publishes and one character past it, its case, a near-miss of a
//! stored cluster, and a stored DB INSTANCE's identifier spelled under the cluster resource type.
//! The contrast is each stored resource's own ARN, which is SERVED, and the store itself, which a
//! refusal leaves exactly as it was — so the rows are about the value and not about the call.//!
//! Every call goes over the wire through the harness `db_instances.rs` keeps, and the cluster and
//! instance the controls resolve against are stood up through the same implemented operations a
//! client would use.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_cluster_subject_operations::{cluster_arn, create_available_cluster};
use crate::db_instances::{call, emulator, expect_ok, text, texts, wait_for_settle, REGION};
use crate::maintenance_action_absent_resource::{apply, assert_reported, ACCOUNT};

/// The cluster and the instance this suite stands up, so every row is answered about the value it
/// carries rather than because the account holds nothing of that kind.
const STORED_CLUSTER: &str = "emu-maint-cluster-stored";
const STORED_INSTANCE: &str = "emu-maint-cluster-instance";

/// The longest identifier `CreateDBCluster` documents for a DB cluster: 1–63 letters, digits or
/// hyphens (`smithy_query(query="doc",shape="CreateDBClusterMessage",
/// member="DBClusterIdentifier")`).
const MAX_IDENTIFIER_LEN: usize = 63;

/// An identifier of `length` characters that no row ever creates a cluster for.
fn identifier_of_length(length: usize) -> String {
    let mut identifier = String::from("c");
    while identifier.len() < length {
        identifier.push('x');
    }
    identifier
}

/// A `cluster` ARN of this service in another region, account or partition.
fn foreign_cluster_arn(partition: &str, region: &str, account: &str, identifier: &str) -> String {
    format!("arn:{partition}:rds:{region}:{account}:cluster:{identifier}")
}

/// Stand up one available cluster and one available instance.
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

/// RULE, the resource half: a value addressing a resource of this service that the endpoint holds
/// nothing under is reported as that absent resource, by the identifier the ARN carries, whichever
/// resource type it names.
#[tokio::test]
async fn a_maintained_resource_arn_that_names_nothing_is_refused_by_what_it_addresses() {
    let router = emulator();
    seed(&router).await;

    let longest = identifier_of_length(MAX_IDENTIFIER_LEN);
    let past_the_bound = identifier_of_length(MAX_IDENTIFIER_LEN + 1);
    // (case, the value the request carries, the identifier inside it, which the absent-resource
    // sentence names exactly)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a cluster ARN for a cluster that was never created",
            cluster_arn("emu-maint-cluster-absent"),
            "emu-maint-cluster-absent".to_string(),
        ),
        (
            "a near-miss of the stored cluster",
            cluster_arn(&format!("{STORED_CLUSTER}-2")),
            format!("{STORED_CLUSTER}-2"),
        ),
        (
            "the stored cluster's identifier differing only in case",
            cluster_arn(&STORED_CLUSTER.to_ascii_uppercase()),
            STORED_CLUSTER.to_ascii_uppercase(),
        ),
        (
            "a one-character identifier",
            cluster_arn("c"),
            "c".to_string(),
        ),
        (
            "an identifier as long as the member admits",
            cluster_arn(&longest),
            longest.clone(),
        ),
        (
            "an identifier one character past that bound",
            cluster_arn(&past_the_bound),
            past_the_bound.clone(),
        ),
        (
            "the stored cluster's ARN in another region",
            foreign_cluster_arn("aws", "eu-west-1", ACCOUNT, STORED_CLUSTER),
            STORED_CLUSTER.to_string(),
        ),
        (
            "the stored cluster's ARN in another account",
            foreign_cluster_arn("aws", REGION, "210987654321", STORED_CLUSTER),
            STORED_CLUSTER.to_string(),
        ),
        (
            "a cluster ARN in the China partition",
            foreign_cluster_arn("aws-cn", "cn-north-1", ACCOUNT, "emu-maint-cluster-cn"),
            "emu-maint-cluster-cn".to_string(),
        ),
        (
            "a cluster ARN in a GovCloud partition",
            foreign_cluster_arn(
                "aws-us-gov",
                "us-gov-west-1",
                ACCOUNT,
                "emu-maint-cluster-gov",
            ),
            "emu-maint-cluster-gov".to_string(),
        ),
        (
            "the stored DB instance's identifier under the cluster resource type",
            cluster_arn(STORED_INSTANCE),
            STORED_INSTANCE.to_string(),
        ),
        (
            "a DB instance ARN for an instance that was never created",
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:emu-maint-cluster-absent-db"),
            "emu-maint-cluster-absent-db".to_string(),
        ),
        (
            "the stored cluster's identifier under the DB instance resource type",
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:{STORED_CLUSTER}"),
            STORED_CLUSTER.to_string(),
        ),
        (
            "a DB cluster snapshot ARN, a type whose prefix the cluster type is",
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster-snapshot:emu-maint-cluster-cs"),
            "emu-maint-cluster-cs".to_string(),
        ),
    ];

    for (case, resource, identifier) in &rows {
        let body = assert_reported(&router, case, resource, Some(identifier)).await;
        // The awsQuery envelope names the one request it answers.
        assert!(
            !text(&body, "RequestId").is_empty(),
            "case {case:?}: expected the error envelope to carry a RequestId, got {body}"
        );
    }

    // Every refusal above was a refusal: the store still holds exactly the cluster and the
    // instance this suite created.
    let clusters = expect_ok(
        "the clusters the account holds after the reports",
        call(&router, "DescribeDBClusters", &[("", ""); 0]).await,
    );
    assert_eq!(
        texts(&clusters, "DBClusterIdentifier"),
        vec![STORED_CLUSTER.to_string()],
        "a refused maintenance action must store nothing, got {clusters}"
    );

    // The control: each stored resource's own ARN resolves and is answered with its own
    // pending-action report.
    for (case, resource) in [
        ("the stored cluster's ARN", cluster_arn(STORED_CLUSTER)),
        (
            "the stored instance's ARN",
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:{STORED_INSTANCE}"),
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

/// RULE, the other half: a value that addresses no resource of this service at all is refused
/// as the parameter value it carries, echoing the value whole — so the absent-resource report
/// above follows from the value ADDRESSING a resource of this service and not from it resolving to
/// nothing.
#[tokio::test]
async fn a_value_that_addresses_no_resource_of_this_service_is_a_parameter_refusal() {
    let router = emulator();
    seed(&router).await;

    // (case, the value the request carries)
    let rows: Vec<(&str, String)> = vec![
        (
            "a cluster ARN with no identifier after its resource type",
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:"),
        ),
        (
            "a cluster resource field carrying no identifier at all",
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster"),
        ),
        (
            "a cluster ARN whose account field is not an account id",
            format!("arn:aws:rds:{REGION}:not-an-account:cluster:emu-maint-cluster-acct"),
        ),
        (
            "another vendor's cluster ARN",
            format!("arn:aws:redshift:{REGION}:{ACCOUNT}:cluster:emu-maint-cluster-other"),
        ),
        (
            "the stored cluster's bare identifier, which is no ARN",
            STORED_CLUSTER.to_string(),
        ),
        ("a value of no identifier shape at all", "?".to_string()),
    ];

    for (case, resource) in &rows {
        assert_reported(&router, case, resource, None).await;
    }
}
