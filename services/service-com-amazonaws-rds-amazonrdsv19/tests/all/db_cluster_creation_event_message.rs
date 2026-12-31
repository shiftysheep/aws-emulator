// SPDX-License-Identifier: CC0-1.0

//! The MESSAGE the event a DB cluster's creation records carries.
//!
//! THE RULE under test: **the message of a recorded lifecycle event is the sentence Amazon RDS
//! publishes for that event, carried verbatim — fixed text, the same for every resource the
//! change is made to.** For the creation of a DB cluster that is the sentence
//! [`CREATION_SENTENCE`], which is what `DescribeEvents` reports as the row's `Event$Message`
//! and what an event notification subscription receives as the `Event Message` of its
//! notification document — the two are rendered from ONE record, so neither can word the
//! change its own way. A consumer tells one db-cluster event from another by that sentence
//! (or by the published event id together with it), so a shortened retelling makes such a
//! matcher miss.
//!
//! The rows span what the rule generalises over — what a cluster is and how it was asked for,
//! none of which is a variable part of the sentence: every `Engine` the create's published
//! value list admits (the two Aurora engines, both community engines in their Multi-AZ DB
//! cluster form, the document control plane's engine and the graph engine), the identifier
//! naming the cluster, the Region the call is signed for, and a create that asks for several
//! optional settings beside the identity. The sentence, the category and the source type are
//! spelled out in this file rather than read off the implementation's own table, so a row
//! whose published sentence was shortened there cannot make this suite pass.
//!
//! Every call goes over the wire as a real awsQuery form POST through this target's shared
//! harness, and the event is read back through `DescribeEvents`, so a create that recorded
//! nothing could not pass.

use crate::db_instances::{call_in, emulator, expect_ok, subtrees, text, texts, REGION};

/// The sentence the creation of a DB cluster is published with.
const CREATION_SENTENCE: &str = "DB cluster created as a new cluster";

/// The event source type a DB cluster's changes are recorded under, and the category the
/// creation of one is recorded in.
const CLUSTER_SOURCE_TYPE: &str = "db-cluster";
const CREATION_CATEGORY: &str = "creation";

/// The settings a Multi-AZ DB cluster is required to be created with ("AllocatedStorage,
/// DBClusterInstanceClass, Iops, StorageType are required"), with an `Iops` inside the
/// documented ratio of the allocated storage.
const MULTI_AZ_SETTINGS: &[(&str, &str)] = &[
    ("AllocatedStorage", "400"),
    ("DBClusterInstanceClass", "db.m5d.large"),
    ("Iops", "3000"),
    ("StorageType", "gp3"),
];

/// One cluster this suite creates.
struct Row {
    case: &'static str,
    /// The `Engine` the create names, one entry of the published value list.
    engine: &'static str,
    /// The `DBClusterIdentifier` the create names.
    identifier: &'static str,
    /// The Region the call is signed for.
    region: &'static str,
    /// Whether the create names a master user: "Not supported by Neptune"
    /// (`CreateDBClusterMessage$MasterUserPassword`), so the graph row names none.
    master_user: bool,
    /// What the create sends beyond the identity, the engine and the master user.
    extra: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        case: "an Aurora MySQL cluster",
        engine: "aurora-mysql",
        identifier: "emu-dccem-aurora-mysql",
        region: REGION,
        master_user: true,
        extra: &[],
    },
    Row {
        case: "an Aurora PostgreSQL cluster, asked for with several optional settings",
        engine: "aurora-postgresql",
        identifier: "emu-dccem-aurora-pg",
        region: REGION,
        master_user: true,
        extra: &[
            ("BackupRetentionPeriod", "7"),
            ("StorageEncrypted", "true"),
            ("DeletionProtection", "true"),
        ],
    },
    Row {
        case: "a Multi-AZ DB cluster of the community MySQL engine",
        engine: "mysql",
        identifier: "emu-dccem-multiaz-mysql",
        region: REGION,
        master_user: true,
        extra: MULTI_AZ_SETTINGS,
    },
    Row {
        case: "a Multi-AZ DB cluster of the community PostgreSQL engine, in another Region",
        engine: "postgres",
        identifier: "emu-dccem-multiaz-pg",
        region: "eu-west-1",
        master_user: true,
        extra: MULTI_AZ_SETTINGS,
    },
    Row {
        case: "a cluster of the document control plane's engine",
        engine: "docdb",
        identifier: "emu-dccem-docdb",
        region: REGION,
        master_user: true,
        extra: &[],
    },
    Row {
        case: "a cluster of the graph engine",
        engine: "neptune",
        identifier: "emu-dccem-neptune",
        region: REGION,
        master_user: false,
        extra: &[],
    },
];

/// One `<Event>` of a `DescribeEvents` answer, read out of the XML.
#[derive(Debug)]
struct ReportedEvent {
    source_identifier: String,
    source_type: String,
    category: String,
    message: String,
    source_arn: String,
}

/// Every `<Event>` the answer carries, in document order.
fn reported_events(case: &str, xml: &str) -> Vec<ReportedEvent> {
    subtrees(xml, "Event")
        .iter()
        .map(|event| {
            let categories = texts(event, "EventCategory");
            assert_eq!(
                categories.len(),
                1,
                "case {case:?}: an event reports the one category it was recorded under, got \
                 {categories:?} in {event}"
            );
            ReportedEvent {
                source_identifier: text(event, "SourceIdentifier"),
                source_type: text(event, "SourceType"),
                category: categories
                    .into_iter()
                    .next()
                    .expect("exactly one category, asserted above"),
                message: text(event, "Message"),
                source_arn: text(event, "SourceArn"),
            }
        })
        .collect()
}

/// Create the row's cluster.
async fn create_cluster(router: &smithy_server_runtime::MultiServiceRouter, row: &Row) -> String {
    let mut request: Vec<(&str, &str)> = vec![
        ("DBClusterIdentifier", row.identifier),
        ("Engine", row.engine),
    ];
    if row.master_user {
        request.extend([
            ("MasterUsername", "emuadmin"),
            ("MasterUserPassword", "emu-password-1"),
        ]);
    }
    request.extend(row.extra.iter().copied());
    expect_ok(
        row.case,
        call_in(router, row.region, "CreateDBCluster", &request).await,
    )
}

/// RULE: every engine the cluster create's published value list admits is a row of the table
/// above, so an engine added to that list is one this suite has nothing to say about until it
/// is given one.
#[test]
fn every_engine_the_create_admits_is_a_row_of_this_table() {
    for engine in service_com_amazonaws_rds_amazonrdsv19::state::DB_CLUSTER_ENGINES {
        assert!(
            ROWS.iter().any(|row| row.engine == engine),
            "case {engine:?}: every engine CreateDBCluster admits must be a row of this table, \
             and {engine:?} is not among {:?}",
            ROWS.iter().map(|row| row.engine).collect::<Vec<_>>()
        );
    }
}

/// RULE: the creation of a DB cluster records ONE event, under the db-cluster source type and
/// the creation category, whose message is the published sentence of that event — the same
/// sentence for every cluster, whatever engine it runs, whatever names it and whatever else
/// the create asked for.
#[tokio::test]
async fn a_db_cluster_creation_records_its_published_sentence() {
    let router = emulator();
    for row in ROWS {
        create_cluster(&router, row).await;

        // The log narrowed to this one cluster: the create recorded exactly one event there.
        let reported = expect_ok(
            row.case,
            call_in(
                &router,
                row.region,
                "DescribeEvents",
                &[
                    ("SourceType", CLUSTER_SOURCE_TYPE),
                    ("SourceIdentifier", row.identifier),
                ],
            )
            .await,
        );
        let events = reported_events(row.case, &reported);
        assert_eq!(
            events.len(),
            1,
            "case {:?}: the create records one event for {}, got {events:?} in {reported}",
            row.case,
            row.identifier
        );
        let event = &events[0];
        assert_eq!(
            event.message, CREATION_SENTENCE,
            "case {:?}: expected the published sentence {CREATION_SENTENCE:?}, got {:?} in \
             {reported}",
            row.case, event.message
        );
        assert_eq!(
            event.category, CREATION_CATEGORY,
            "case {:?}: expected the category {CREATION_CATEGORY:?}, got {:?} in {reported}",
            row.case, event.category
        );
        assert_eq!(
            event.source_type, CLUSTER_SOURCE_TYPE,
            "case {:?}: expected the source type {CLUSTER_SOURCE_TYPE:?}, got {:?} in {reported}",
            row.case, event.source_type
        );
        assert_eq!(
            event.source_identifier, row.identifier,
            "case {:?}: the event names the cluster it is about, got {:?} in {reported}",
            row.case, event.source_identifier
        );
        let expected_arn = format!(
            "arn:aws:rds:{}:{}:cluster:{}",
            row.region,
            engine::EMULATOR_ACCOUNT_ID,
            row.identifier
        );
        assert_eq!(
            event.source_arn, expected_arn,
            "case {:?}: the event names the cluster's own ARN, expected {expected_arn:?}, got \
             {:?} in {reported}",
            row.case, event.source_arn
        );
    }
}
