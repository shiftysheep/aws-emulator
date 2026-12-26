// SPDX-License-Identifier: CC0-1.0

//! What a table's `type` reports, and what never changes it.
//!
//! RULE — `type` reports WHOSE table it is, settled once when the record is created and
//! unchanged by every later write to that table: `customer` for a table standing in the
//! account's own right (one a caller created, and the copy replication leaves at a
//! destination of such a table) and `aws` for one an Amazon Web Services service provisioned
//! for itself. What a service CONTRIBUTES to a table is a separate question, reported by the
//! separate member the model documents for it — `managedByService`, "The Amazon Web Services
//! service managing this table, if applicable. For example, a replicated table is managed by
//! the S3 Tables replication service" (`smithy_query(query="shape", shape="TableSummary")`,
//! the same member on `GetTableResponse`) — so a service taking up or dropping the management
//! of a table moves that member and leaves `type` exactly as it was. Every read answers the
//! one stored value: `GetTable` and the `ListTables` row alike.
//!
//! `replica_table_type.rs` pins which value a replica is created with; this suite pins that
//! NO write a caller can make to a table afterwards moves it. The rows differ along what the
//! rule generalises over: whose table it is (a caller's own and a table a service provisioned
//! for itself, and the replica replication created from each of them in a destination bucket
//! of the caller's own) and the write applied to it — one per handler that rewrites a table
//! record: its tags being set and removed, its maintenance configuration, the metadata document
//! it points at, the coordinates it is addressed by, and replication's management of it being
//! dropped.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_s3tables_s3tablebuckets::state::service_state;

use crate::harness::{
    await_replication_completed, created_table_bucket, listed_table_type_and_manager, served,
    table_type_and_manager, Emulator,
};

/// The Region every table of this suite stands in.
const REGION: &str = "us-east-1";

/// The namespace every table of this suite stands in — the replica stands under the source's
/// own namespace and name at its destination.
const NAMESPACE: &str = "ns_type_writes";

/// The name the source table, and therefore its replica, is created under.
const TABLE: &str = "ledger";

/// The role the replication configuration names.
const ROLE: &str = "arn:aws:iam::000000000000:role/s3tables-type-writes";

/// The service that manages a replica (`GetTable$managedByService`): S3 Tables' own
/// replication principal.
const REPLICATION_PRINCIPAL: &str = "replication.s3tables.amazonaws.com";

/// The service that provisioned the `aws` table of this suite for itself.
const PROVISIONING_PRINCIPAL: &str = "kinesis.amazonaws.com";

/// One write a caller can make to a table that rewrites its record, one per handler that
/// writes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Write {
    /// `TagResource` on the table's own ARN.
    Tag,
    /// `UntagResource`, taking that tag back off.
    Untag,
    /// `PutTableMaintenanceConfiguration` for the compaction task.
    Maintenance,
    /// `UpdateTableMetadataLocation`, which points the table at another metadata document
    /// and advances its version token.
    MetadataLocation,
    /// `RenameTable`, which re-keys the record under another name.
    Rename,
    /// `DisassociateTableReplication`, which drops replication's management of a replica.
    Disassociate,
}

/// Every write above, in the order the suite applies them.
const WRITES: &[Write] = &[
    Write::Tag,
    Write::Untag,
    Write::Maintenance,
    Write::MetadataLocation,
    Write::Rename,
    Write::Disassociate,
];

impl Write {
    /// How this write reads in a case label.
    fn label(self) -> &'static str {
        match self {
            Self::Tag => "TagResource",
            Self::Untag => "UntagResource",
            Self::Maintenance => "PutTableMaintenanceConfiguration",
            Self::MetadataLocation => "UpdateTableMetadataLocation",
            Self::Rename => "RenameTable",
            Self::Disassociate => "DisassociateTableReplication",
        }
    }

    /// Whether this write can be applied to `subject` at all: disassociation acts only on a
    /// table replication manages, which is the one table it can be called on.
    fn applies_to(self, subject: &Subject) -> bool {
        match self {
            Self::Disassociate => {
                subject.managed_by.as_deref() == Some(REPLICATION_PRINCIPAL)
            }
            _ => true,
        }
    }
}

/// One table under test: where it stands, how it is addressed now, and what every read of it
/// must report.
#[derive(Debug)]
struct Subject {
    label: &'static str,
    /// The table bucket the table stands in, which is also the bucket its listing row comes
    /// from.
    bucket_arn: String,
    /// The name the table is addressed by NOW — a rename moves it.
    name: String,
    /// The name this subject's rename moves it to. One per subject, because renaming the
    /// replication SOURCE leaves replication owing a copy under the source's new name at the
    /// destination, and a name another table of that namespace already stands under is a
    /// rename `RenameTable` refuses.
    renamed_to: &'static str,
    /// The table's own ARN, which no write moves.
    arn: String,
    /// The `type` every read of the table must report, whatever has been written to it.
    expected_type: &'static str,
    /// The service every read must report as managing the table, and `None` once none does.
    managed_by: Option<String>,
}

/// Create the bucket `name` holding this suite's namespace, and answer its ARN.
async fn create_bucket_with_namespace(emulator: &Emulator, name: &str, case: &str) -> String {
    let bucket_arn = created_table_bucket(emulator, REGION, name, case).await;
    served(
        emulator
            .create_namespace(REGION, &bucket_arn, &json!({ "namespace": [NAMESPACE] }))
            .await,
        "CreateNamespace",
        case,
    );
    bucket_arn
}

/// Assert both reads of `subject` report the `type` it was created with, and the managing
/// service it stands under now.
async fn assert_reads(emulator: &Emulator, subject: &Subject, case: &str) {
    let (read_type, read_managed) =
        table_type_and_manager(emulator, REGION, &subject.arn, case).await;
    assert_eq!(
        (read_type.as_str(), read_managed.as_deref()),
        (subject.expected_type, subject.managed_by.as_deref()),
        "case {case:?}: GetTable on {arn} must report the type the table was created with \
         beside the service managing it, got {read_type:?} {read_managed:?}",
        arn = subject.arn
    );
    let (row_type, row_managed) =
        listed_table_type_and_manager(emulator, REGION, &subject.bucket_arn, &subject.name, case)
            .await;
    assert_eq!(
        (row_type.as_deref(), row_managed.as_deref()),
        (Some(subject.expected_type), subject.managed_by.as_deref()),
        "case {case:?}: the ListTables row for {arn} must report the type the table was \
         created with beside the service managing it, got {row_type:?} {row_managed:?}",
        arn = subject.arn
    );
}

/// Apply `write` to `subject`, asserting the modelled success of the operation it is, and
/// carry the subject's coordinates and management forward over what the write changed.
async fn apply(emulator: &Emulator, subject: &mut Subject, write: Write) {
    let case = format!(
        "{subject} under {write}",
        subject = subject.label,
        write = write.label()
    );
    match write {
        Write::Tag => {
            let tagged = emulator
                .tag_resource(REGION, &subject.arn, &json!({ "owner": "type-writes" }))
                .await;
            assert_eq!(
                tagged.status, 200,
                "case {case:?}: TagResource answers its modelled 200, got {status} {body}",
                status = tagged.status,
                body = tagged.body
            );
        }
        Write::Untag => {
            let untagged = emulator.untag_resource(REGION, &subject.arn, &["owner"]).await;
            assert_eq!(
                untagged.status, 204,
                "case {case:?}: UntagResource answers its modelled 204, got {status} {body}",
                status = untagged.status,
                body = untagged.body
            );
        }
        Write::Maintenance => {
            let put = emulator
                .put_table_maintenance_configuration(
                    REGION,
                    &subject.bucket_arn,
                    NAMESPACE,
                    &subject.name,
                    "icebergCompaction",
                    // `targetFileSizeMB` inside the supported range the suite covering this
                    // operation reads off the model (64..=512).
                    &json!({
                        "status": "enabled",
                        "settings": { "icebergCompaction": { "targetFileSizeMB": 128 } },
                    }),
                )
                .await;
            assert_eq!(
                put.status, 204,
                "case {case:?}: PutTableMaintenanceConfiguration answers its modelled 204, got \
                 {status} {body}",
                status = put.status,
                body = put.body
            );
        }
        Write::MetadataLocation => {
            let read = served(
                emulator.get_table_by_arn(REGION, &subject.arn).await,
                "GetTable",
                &case,
            );
            let location = format!(
                "{warehouse}/metadata/00001.metadata.json",
                warehouse = read.text("warehouseLocation")
            );
            let updated = emulator
                .update_table_metadata_location(
                    REGION,
                    &subject.bucket_arn,
                    NAMESPACE,
                    &subject.name,
                    &json!({
                        "metadataLocation": location,
                        "versionToken": read.text("versionToken"),
                    }),
                )
                .await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: UpdateTableMetadataLocation answers its modelled 200, got \
                 {status} {body}",
                status = updated.status,
                body = updated.body
            );
        }
        Write::Rename => {
            let renamed_to = subject.renamed_to.to_string();
            let token = served(
                emulator.get_table_by_arn(REGION, &subject.arn).await,
                "GetTable",
                &case,
            )
            .text("versionToken");
            let renamed = emulator
                .rename_table(
                    REGION,
                    &subject.bucket_arn,
                    NAMESPACE,
                    &subject.name,
                    &json!({ "newName": renamed_to, "versionToken": token }),
                )
                .await;
            assert_eq!(
                renamed.status, 204,
                "case {case:?}: RenameTable answers its modelled 204, got {status} {body}",
                status = renamed.status,
                body = renamed.body
            );
            // The table is addressed by its new name from here on; its ARN is unchanged.
            subject.name = renamed_to;
        }
        Write::Disassociate => {
            let disassociated = emulator
                .disassociate_table_replication(REGION, &subject.arn)
                .await;
            assert_eq!(
                disassociated.status, 200,
                "case {case:?}: DisassociateTableReplication answers its modelled 200, got \
                 {status} {body}",
                status = disassociated.status,
                body = disassociated.body
            );
            // The one member the call moves: no service manages the table now.
            subject.managed_by = None;
        }
    }
}

/// Replicate `source_arn` to a table bucket created here under `destination_name`, and answer
/// that bucket's ARN beside the replica standing in it.
///
/// The destination is a table bucket the CALLER created, which is where replication leaves the
/// copy the rows below read.
async fn replicate_to_new_bucket(
    emulator: &Emulator,
    source_arn: &str,
    destination_name: &str,
) -> (String, String) {
    let destination = created_table_bucket(emulator, REGION, destination_name, "setup").await;
    served(
        emulator
            .put_table_replication(
                REGION,
                &[("tableArn", source_arn.to_string())],
                &json!({
                    "role": ROLE,
                    "rules": [{
                        "destinations": [{ "destinationTableBucketARN": destination.clone() }],
                    }],
                }),
            )
            .await,
        "PutTableReplication",
        "setup",
    );
    // Wait for the CONDITION — the replication having been carried out — so the replica really
    // stands at the destination.
    let reported = await_replication_completed(emulator, REGION, source_arn, 1, "setup").await;
    let replica = reported
        .first()
        .and_then(|entry| entry.get("destinationTableArn"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("setup: a completed destination names its replica, got {reported:?}")
        })
        .to_string();
    (destination, replica)
}

/// The four tables the rule is read on: a caller's own and a table a service provisioned for
/// itself, and the replica replication created from each of them in a destination bucket of the
/// caller's own.
async fn subjects(emulator: &Emulator) -> Vec<Subject> {
    let source_bucket = create_bucket_with_namespace(emulator, "type-writes-source", "setup").await;
    let source_arn = served(
        emulator
            .create_table(
                REGION,
                &source_bucket,
                NAMESPACE,
                &json!({ "name": TABLE, "format": "ICEBERG" }),
            )
            .await,
        "CreateTable",
        "setup",
    )
    .text("tableARN");

    let (destination, replica_arn) =
        replicate_to_new_bucket(emulator, &source_arn, "type-writes-destination").await;

    // And a table a service provisioned for ITSELF, through the one entry point such a table is
    // written by.
    let service_bucket =
        create_bucket_with_namespace(emulator, "type-writes-service", "setup").await;
    let service_arn = {
        let state = service_state(&*emulator.engine).expect("the S3 Tables store is mounted");
        let minted = state.lock().create_service_managed_table(
            &service_bucket,
            NAMESPACE,
            TABLE,
            PROVISIONING_PRINCIPAL,
            SystemTime::now(),
        );
        minted.unwrap_or_else(|refusal| {
            panic!("setup: the bucket and the namespace were just created, got {refusal:?}")
        })
    };
    let (service_destination, service_replica_arn) =
        replicate_to_new_bucket(emulator, &service_arn, "type-writes-service-destination").await;

    vec![
        Subject {
            label: "a table the caller created",
            bucket_arn: source_bucket,
            name: TABLE.to_string(),
            renamed_to: "ledger_source_moved",
            arn: source_arn,
            expected_type: "customer",
            managed_by: None,
        },
        Subject {
            label: "the replica replication created in the caller's destination bucket",
            bucket_arn: destination,
            name: TABLE.to_string(),
            renamed_to: "ledger_replica_moved",
            arn: replica_arn,
            expected_type: "customer",
            managed_by: Some(REPLICATION_PRINCIPAL.to_string()),
        },
        Subject {
            label: "a table a service provisioned for itself",
            bucket_arn: service_bucket,
            name: TABLE.to_string(),
            renamed_to: "ledger_service_moved",
            arn: service_arn,
            expected_type: "aws",
            managed_by: Some(PROVISIONING_PRINCIPAL.to_string()),
        },
        Subject {
            label: "the replica of the table that service provisioned",
            bucket_arn: service_destination,
            name: TABLE.to_string(),
            renamed_to: "ledger_service_replica_moved",
            arn: service_replica_arn,
            expected_type: "aws",
            // The copy is replication's to maintain, whoever provisioned the table it copies.
            managed_by: Some(REPLICATION_PRINCIPAL.to_string()),
        },
    ]
}

/// RULE: every read reports the `type` the table was created with, before any write and after
/// each one.
#[tokio::test]
async fn no_write_to_a_table_moves_the_type_it_was_created_with() {
    let emulator = Emulator::new();
    for mut subject in subjects(&emulator).await {
        let label = subject.label;
        assert_reads(&emulator, &subject, &format!("{label} as created")).await;
        for write in WRITES.iter().copied() {
            if !write.applies_to(&subject) {
                continue;
            }
            apply(&emulator, &mut subject, write).await;
            assert_reads(
                &emulator,
                &subject,
                &format!("{label} after {write}", write = write.label()),
            )
            .await;
        }
    }
}
