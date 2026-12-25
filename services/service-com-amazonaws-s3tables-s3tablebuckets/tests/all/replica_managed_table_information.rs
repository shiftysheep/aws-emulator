// SPDX-License-Identifier: CC0-1.0

//! What `GetTable` reports as a table's `managedTableInformation`.
//!
//! RULE — a table S3 Tables manages as a REPLICA, the copy replication maintains at a
//! destination, reports the source table it is fed from: `managedTableInformation`
//! carries "information about the source table from which it is replicated"
//! (`ReplicationInformation`), whose `sourceTableARN` is "The Amazon Resource Name (ARN)
//! of the source table from which this table is replicated"
//! (`smithy_query(query="shape", shape="ManagedTableInformation,ReplicationInformation")`).
//! Every table that is NOT such a copy reports no `managedTableInformation` at all — a
//! table a caller created, a table a service provisioned in its own right, and a table
//! `DisassociateTableReplication` has made standalone, since "GetTable no longer returns
//! managedByService and managedTableInformation for the table"
//! (`DisassociateTableReplication`).
//!
//! The rows differ along what the rule generalises over: the kind of table being copied (a
//! table a caller created, and a table a service provisioned for itself), the number of
//! destinations the source is replicated to — so every replica of one source names that one
//! source — which configuration replicates the source (the table's own, set by
//! `PutTableReplication`, and the one its table bucket carries, set by
//! `PutTableBucketReplication`), the Region, and whether the table read is a replica at all.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_s3tables_s3tablebuckets::state::service_state;

use crate::harness::{await_replication_completed, served, Emulator};

/// The role a replication configuration names.
const ROLE: &str = "arn:aws:iam::000000000000:role/s3tables-managed-table-information";

/// The namespace and the name every table of this suite stands under — a replica stands
/// under the source's own namespace and name at each destination.
const NAMESPACE: &str = "ns_managed_info";
const TABLE: &str = "replicated_table";

/// Which configuration replicates the source table: the table's own, or the one the table
/// bucket holding it carries. Both leave the replica at the destination, so the rule holds
/// whichever set it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// `PutTableReplication`, which names the source TABLE.
    Table,
    /// `PutTableBucketReplication`, which names the source table BUCKET.
    Bucket,
}

/// One row of the table below: where the source table came from, how wide its replication
/// is, and which configuration replicates it.
#[derive(Debug, Clone, Copy)]
struct Case {
    label: &'static str,
    region: &'static str,
    bucket: &'static str,
    /// The service that provisioned the SOURCE table for itself, or `None` for a source a
    /// caller created through `CreateTable`.
    source_managed_by: Option<&'static str>,
    /// How many destination table buckets the source is replicated to.
    destinations: usize,
    /// The configuration that replicates the source.
    scope: Scope,
}

/// The rows: one per kind of table a replication can be copying, and per configuration that
/// can be doing the replicating.
const CASES: &[Case] = &[
    Case {
        label: "a source table the caller created",
        region: "us-east-1",
        bucket: "managed-info-customer",
        source_managed_by: None,
        destinations: 1,
        scope: Scope::Table,
    },
    Case {
        label: "a source table a service provisioned for itself, two destinations",
        region: "eu-west-1",
        bucket: "managed-info-aws",
        source_managed_by: Some("kinesis.amazonaws.com"),
        destinations: 2,
        scope: Scope::Table,
    },
    Case {
        label: "a source replicated by its table bucket's configuration",
        region: "us-west-2",
        bucket: "managed-info-bucket-scope",
        source_managed_by: None,
        destinations: 1,
        scope: Scope::Bucket,
    },
];

/// Create a table bucket and answer its ARN.
async fn create_bucket(emulator: &Emulator, region: &str, name: &str, case: &str) -> String {
    served(
        emulator
            .create_table_bucket(region, &json!({ "name": name }))
            .await,
        "CreateTableBucket",
        case,
    )
    .text("arn")
}

/// Create a table bucket, its namespace and one table in it, and answer the bucket's ARN
/// beside the table's. `managed_by` names the service that provisions the table for itself,
/// or `None` for a table a caller creates through `CreateTable`.
async fn create_source(
    emulator: &Emulator,
    region: &str,
    bucket: &str,
    managed_by: Option<&str>,
    case: &str,
) -> (String, String) {
    let bucket_arn = create_bucket(emulator, region, bucket, case).await;
    served(
        emulator
            .create_namespace(region, &bucket_arn, &json!({ "namespace": [NAMESPACE] }))
            .await,
        "CreateNamespace",
        case,
    );
    let table_arn = match managed_by {
        None => served(
            emulator
                .create_table(
                    region,
                    &bucket_arn,
                    NAMESPACE,
                    &json!({ "name": TABLE, "format": "ICEBERG" }),
                )
                .await,
            "CreateTable",
            case,
        )
        .text("tableARN"),
        // The one place a table a service provisions FOR ITSELF is written: such a table is
        // managed by that service without being a copy of anything.
        Some(service) => {
            let state = service_state(&*emulator.engine).expect("the S3 Tables store is mounted");
            let minted = state.lock().create_service_managed_table(
                &bucket_arn,
                NAMESPACE,
                TABLE,
                service,
                SystemTime::now(),
            );
            minted.unwrap_or_else(|refusal| {
                panic!(
                    "case {case:?}: the bucket and the namespace were just created, got \
                     {refusal:?}"
                )
            })
        }
    };
    (bucket_arn, table_arn)
}

/// Replicate `table_arn`, which stands in `bucket_arn`, to `destinations`, through the
/// configuration `scope` names.
async fn replicate(
    emulator: &Emulator,
    region: &str,
    scope: Scope,
    bucket_arn: &str,
    table_arn: &str,
    destinations: &[String],
    case: &str,
) {
    let configuration = json!({
        "role": ROLE,
        "rules": [{
            "destinations": destinations
                .iter()
                .map(|arn| json!({ "destinationTableBucketARN": arn }))
                .collect::<Vec<Value>>(),
        }],
    });
    match scope {
        Scope::Table => served(
            emulator
                .put_table_replication(
                    region,
                    &[("tableArn", table_arn.to_string())],
                    &configuration,
                )
                .await,
            "PutTableReplication",
            case,
        ),
        Scope::Bucket => served(
            emulator
                .put_table_bucket_replication(
                    region,
                    &[("tableBucketARN", bucket_arn.to_string())],
                    &configuration,
                )
                .await,
            "PutTableBucketReplication",
            case,
        ),
    };
}

/// The `managedTableInformation` a `GetTable` of `table_arn` reports, and `None` when the
/// response carries none.
async fn managed_table_information(
    emulator: &Emulator,
    region: &str,
    table_arn: &str,
    case: &str,
) -> Option<Value> {
    let read = served(
        emulator.get_table_by_arn(region, table_arn).await,
        "GetTable",
        case,
    );
    read.body.get("managedTableInformation").cloned()
}

/// Replicate `case`'s source and answer the source's ARN beside the ARN of every replica
/// standing at a destination.
async fn replicated_source(emulator: &Emulator, case: &Case) -> (String, Vec<String>) {
    let label = case.label;
    let (source_bucket, source_arn) = create_source(
        emulator,
        case.region,
        case.bucket,
        case.source_managed_by,
        label,
    )
    .await;
    let mut buckets = Vec::with_capacity(case.destinations);
    for index in 0..case.destinations {
        buckets.push(
            create_bucket(
                emulator,
                case.region,
                &format!("{bucket}-dest-{index}", bucket = case.bucket),
                label,
            )
            .await,
        );
    }
    replicate(
        emulator,
        case.region,
        case.scope,
        &source_bucket,
        &source_arn,
        &buckets,
        label,
    )
    .await;
    // Wait for the CONDITION — the replication having been carried out — so a replica
    // really stands at every destination.
    let reported =
        await_replication_completed(emulator, case.region, &source_arn, case.destinations, label)
            .await;
    let replicas: Vec<String> = reported
        .iter()
        .map(|entry| {
            entry
                .get("destinationTableArn")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {label:?}: a completed destination names its replica: {entry}")
                })
                .to_string()
        })
        .collect();
    assert_eq!(
        replicas.len(),
        case.destinations,
        "case {label:?}: expected one replica per destination, got {replicas:?}"
    );
    (source_arn, replicas)
}

/// RULE: every replica reports the source table it is replicated from, and the source
/// itself — a copy of nothing — reports no managed table information.
#[tokio::test]
async fn a_replica_reports_the_source_table_it_is_replicated_from() {
    for case in CASES {
        let label = case.label;
        let emulator = Emulator::new();
        let (source_arn, replicas) = replicated_source(&emulator, case).await;

        for replica in &replicas {
            let reported = managed_table_information(&emulator, case.region, replica, label).await;
            assert_eq!(
                reported,
                Some(json!({
                    "replicationInformation": { "sourceTableARN": source_arn },
                })),
                "case {label:?}: GetTable on the replica {replica} must report the source \
                 table it is replicated from, got {reported:?}"
            );
        }

        // The SOURCE is a copy of nothing, whoever created it, so it reports no managed
        // table information of its own.
        let reported = managed_table_information(&emulator, case.region, &source_arn, label).await;
        assert_eq!(
            reported, None,
            "case {label:?}: the source table is a replica of nothing, got {reported:?}"
        );
    }
}

/// RULE: a table that is not a replica reports no managed table information — including a
/// replica `DisassociateTableReplication` has made standalone, and a table a service
/// provisioned in its own right.
#[tokio::test]
async fn a_table_that_is_not_a_replica_reports_no_managed_table_information() {
    let case = &CASES[0];
    let label = "not a replica";
    let region = case.region;
    let emulator = Emulator::new();
    let (source_arn, replicas) = replicated_source(&emulator, case).await;
    let replica = &replicas[0];

    // The premise: while it IS a replica, the table reports its source.
    let before = managed_table_information(&emulator, region, replica, label).await;
    assert_eq!(
        before,
        Some(json!({
            "replicationInformation": { "sourceTableARN": source_arn },
        })),
        "case {label:?}: a replica reports its source until it is disassociated, got \
         {before:?}"
    );

    let disassociated = emulator
        .disassociate_table_replication(region, replica)
        .await;
    assert_eq!(
        disassociated.status, 200,
        "case {label:?}: DisassociateTableReplication answers its modelled 200, got {status} \
         {body}",
        status = disassociated.status,
        body = disassociated.body
    );

    // The rows: every kind of table that is not a replica. A table a caller created and a
    // table a service provisioned for itself stand in a bucket of their own.
    let (_, plain) = create_source(&emulator, region, "managed-info-plain", None, label).await;
    let (_, service_owned) = create_source(
        &emulator,
        region,
        "managed-info-service-owned",
        Some("kinesis.amazonaws.com"),
        label,
    )
    .await;
    let rows: [(&str, &str); 3] = [
        ("a replica that was disassociated", replica),
        ("a table the caller created", &plain),
        ("a table a service provisioned for itself", &service_owned),
    ];
    for (row, table_arn) in rows {
        let reported = managed_table_information(&emulator, region, table_arn, label).await;
        assert_eq!(
            reported, None,
            "case {label:?} ({row}): a table that is not a replica reports no managed table \
             information, got {reported:?}"
        );
    }
}
