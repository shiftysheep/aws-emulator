// SPDX-License-Identifier: CC0-1.0

//! The `type` a REPLICA table reports, for the whole life of its record.
//!
//! RULE — a table replication creates at a destination is a COPY of the source table, so it
//! carries the source table's own `type`: copying a table does not change whose table it is.
//! What replication contributes is reported by the SEPARATE member the model documents for
//! it — `managedByService`, "The Amazon Web Services service managing this table, if
//! applicable. For example, a replicated table is managed by the S3 Tables replication
//! service" (`smithy_query(query="shape", shape="TableSummary")`, the same member on
//! `GetTableResponse`) — and dropping that management with
//! `DisassociateTableReplication` leaves the `type` exactly as it was. Every read of the
//! replica answers that one stored value: `GetTable` and the `ListTables` row alike.
//!
//! The rows differ along what the rule generalises over: the `type` of the table being
//! copied (a table a caller created through `CreateTable`, and a table a service provisioned
//! for itself), the number of destinations the source is replicated to — so a replica that is
//! disassociated is told apart from the ones left alone — which configuration replicates the
//! source (the table's own, set by `PutTableReplication`, and the one its table bucket
//! carries, set by `PutTableBucketReplication`) and the Region. The recorded case is the first
//! of those rows; the others are the SAME rule read on a source of the other type and through
//! the other configuration scope, derived from the rule rather than from a recording of their
//! own.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_s3tables_s3tablebuckets::state::service_state;

use crate::harness::{await_replication_completed, served, Emulator};

/// The service that manages a replica (`GetTable$managedByService`): S3 Tables' own
/// replication principal.
const REPLICATION_PRINCIPAL: &str = "replication.s3tables.amazonaws.com";

/// The role a replication configuration names.
const ROLE: &str = "arn:aws:iam::000000000000:role/s3tables-replica-type";

/// The namespace and the name every table of this suite stands under — the replica stands
/// under the source's own namespace and name at each destination.
const NAMESPACE: &str = "ns_replica_type";
const TABLE: &str = "replicated_table";

/// Which configuration replicates the source table: the table's own, or the one the table
/// bucket holding it carries — "table-level replication" is defined "independently of
/// bucket-level replication" (`PutTableReplication`), and both leave the replica at the
/// destination, so the rule holds whichever set it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// `PutTableReplication`, which names the source TABLE.
    Table,
    /// `PutTableBucketReplication`, which names the source table BUCKET.
    Bucket,
}

/// One row of the table below: where the source table came from, how wide its
/// replication is, and which configuration replicates it.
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
    /// The `type` the source carries, and therefore the one every replica of it must report.
    expected_type: &'static str,
}

/// The rows: one per kind of table a replication can be copying, and per configuration that
/// can be doing the replicating.
const CASES: &[Case] = &[
    Case {
        label: "a source table the caller created",
        region: "us-east-1",
        bucket: "replica-type-customer",
        source_managed_by: None,
        destinations: 1,
        scope: Scope::Table,
        expected_type: "customer",
    },
    Case {
        label: "a source table a service provisioned for itself",
        region: "eu-west-1",
        bucket: "replica-type-aws",
        source_managed_by: Some("kinesis.amazonaws.com"),
        destinations: 2,
        scope: Scope::Table,
        expected_type: "aws",
    },
    Case {
        label: "a source table the caller created, replicated by its table bucket's \
                configuration",
        region: "us-west-2",
        bucket: "replica-type-bucket-scope",
        source_managed_by: None,
        destinations: 1,
        scope: Scope::Bucket,
        expected_type: "customer",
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

/// Create `case`'s source table bucket, its namespace and the source table itself, and answer
/// the bucket's ARN beside the table's.
async fn create_source(emulator: &Emulator, case: &Case) -> (String, String) {
    let bucket_arn = create_bucket(emulator, case.region, case.bucket, case.label).await;
    served(
        emulator
            .create_namespace(
                case.region,
                &bucket_arn,
                &json!({ "namespace": [NAMESPACE] }),
            )
            .await,
        "CreateNamespace",
        case.label,
    );
    let table_arn = match case.source_managed_by {
        None => served(
            emulator
                .create_table(
                    case.region,
                    &bucket_arn,
                    NAMESPACE,
                    &json!({ "name": TABLE, "format": "ICEBERG" }),
                )
                .await,
            "CreateTable",
            case.label,
        )
        .text("tableARN"),
        // The one place a table a service provisions FOR ITSELF is written, which is the
        // source whose copies must come out of replication as that service's own.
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
                    "case {label:?}: the bucket and the namespace were just created, got \
                     {refusal:?}",
                    label = case.label
                )
            })
        }
    };
    (bucket_arn, table_arn)
}

/// Replicate `table_arn`, which stands in `bucket_arn`, to `destinations`, through the
/// configuration `case`'s scope names.
async fn replicate(
    emulator: &Emulator,
    case: &Case,
    bucket_arn: &str,
    table_arn: &str,
    destinations: &[String],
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
    match case.scope {
        Scope::Table => served(
            emulator
                .put_table_replication(
                    case.region,
                    &[("tableArn", table_arn.to_string())],
                    &configuration,
                )
                .await,
            "PutTableReplication",
            case.label,
        ),
        Scope::Bucket => served(
            emulator
                .put_table_bucket_replication(
                    case.region,
                    &[("tableBucketARN", bucket_arn.to_string())],
                    &configuration,
                )
                .await,
            "PutTableBucketReplication",
            case.label,
        ),
    };
}

/// The `type` and `managedByService` a `GetTable` of `table_arn` reports.
async fn read_table(
    emulator: &Emulator,
    region: &str,
    table_arn: &str,
    case: &str,
) -> (String, Option<String>) {
    let read = served(
        emulator.get_table_by_arn(region, table_arn).await,
        "GetTable",
        case,
    );
    (read.text("type"), read.optional_text("managedByService"))
}

/// The `type` and `managedByService` the `ListTables` row for the replica in `bucket_arn`
/// carries.
async fn listed_row(
    emulator: &Emulator,
    region: &str,
    bucket_arn: &str,
    case: &str,
) -> (Option<String>, Option<String>) {
    let listed = served(
        emulator.list_tables(region, bucket_arn, &[]).await,
        "ListTables",
        case,
    );
    let rows = listed.list("tables");
    let row = rows
        .iter()
        .find(|row| row.get("name").and_then(Value::as_str) == Some(TABLE))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the listing of {bucket_arn} reports the replica, got {rows:?}")
        });
    (
        row.get("type")
            .and_then(Value::as_str)
            .map(str::to_string),
        row.get("managedByService")
            .and_then(Value::as_str)
            .map(str::to_string),
    )
}

/// RULE: the replica carries the source table's own `type`, while it is a replica and after
/// it has been disassociated, through `GetTable` and through the `ListTables` row.
#[tokio::test]
async fn a_replica_carries_the_type_of_the_table_it_copies() {
    for case in CASES {
        let label = case.label;
        let emulator = Emulator::new();
        let (source_bucket, source_arn) = create_source(&emulator, case).await;

        // The premise of the row: the source really carries the type the replicas must.
        let (source_type, _) = read_table(&emulator, case.region, &source_arn, label).await;
        assert_eq!(
            source_type, case.expected_type,
            "case {label:?}: the source table must carry the type this row replicates, got \
             {source_type:?}"
        );

        let mut buckets = Vec::with_capacity(case.destinations);
        for index in 0..case.destinations {
            buckets.push(
                create_bucket(
                    &emulator,
                    case.region,
                    &format!("{bucket}-dest-{index}", bucket = case.bucket),
                    label,
                )
                .await,
            );
        }
        replicate(&emulator, case, &source_bucket, &source_arn, &buckets).await;
        // Wait for the CONDITION — the replication having been carried out — so a replica
        // really stands at every destination.
        let reported =
            await_replication_completed(&emulator, case.region, &source_arn, case.destinations, label)
                .await;
        let replicas: Vec<(String, String)> = reported
            .iter()
            .map(|entry| {
                let bucket = entry
                    .get("destinationTableBucketArn")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {label:?}: a destination names its table bucket: {entry}")
                    });
                let replica = entry
                    .get("destinationTableArn")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {label:?}: a completed destination names its replica: {entry}")
                    });
                (bucket.to_string(), replica.to_string())
            })
            .collect();
        assert_eq!(
            replicas.len(),
            case.destinations,
            "case {label:?}: expected one replica per destination, got {replicas:?}"
        );

        // While it is still a replica: the copied table's type, and the managing service
        // beside it.
        for (bucket, replica) in &replicas {
            let (read_type, managed) = read_table(&emulator, case.region, replica, label).await;
            assert_eq!(
                (read_type.as_str(), managed.as_deref()),
                (case.expected_type, Some(REPLICATION_PRINCIPAL)),
                "case {label:?}: GetTable on the replica {replica} must report the copied \
                 table's type beside the managing service, got {read_type:?} {managed:?}"
            );
            let (row_type, row_managed) = listed_row(&emulator, case.region, bucket, label).await;
            assert_eq!(
                (row_type.as_deref(), row_managed.as_deref()),
                (Some(case.expected_type), Some(REPLICATION_PRINCIPAL)),
                "case {label:?}: the ListTables row for the replica in {bucket} must report \
                 the copied table's type beside the managing service, got {row_type:?} \
                 {row_managed:?}"
            );
        }

        // Disassociating the first replica drops the managing service and NOTHING else: the
        // type is the same value both reads answered before the call.
        let (bucket, replica) = &replicas[0];
        let disassociated = emulator
            .disassociate_table_replication(case.region, replica)
            .await;
        assert_eq!(
            disassociated.status, 200,
            "case {label:?}: DisassociateTableReplication answers its modelled 200, got \
             {status} {body}",
            status = disassociated.status,
            body = disassociated.body
        );
        let (read_type, managed) = read_table(&emulator, case.region, replica, label).await;
        assert_eq!(
            (read_type.as_str(), managed.as_deref()),
            (case.expected_type, None),
            "case {label:?}: a disassociated replica keeps the copied table's type and is \
             managed by no service, got {read_type:?} {managed:?}"
        );
        let (row_type, row_managed) = listed_row(&emulator, case.region, bucket, label).await;
        assert_eq!(
            (row_type.as_deref(), row_managed.as_deref()),
            (Some(case.expected_type), None),
            "case {label:?}: the ListTables row for a disassociated replica keeps the copied \
             table's type and names no managing service, got {row_type:?} {row_managed:?}"
        );

        // Every OTHER replica of the same source is exactly as it was.
        for (bucket, replica) in replicas.iter().skip(1) {
            let (read_type, managed) = read_table(&emulator, case.region, replica, label).await;
            assert_eq!(
                (read_type.as_str(), managed.as_deref()),
                (case.expected_type, Some(REPLICATION_PRINCIPAL)),
                "case {label:?}: disassociating one replica must leave the replica in {bucket} \
                 alone, got {read_type:?} {managed:?}"
            );
        }
    }
}
