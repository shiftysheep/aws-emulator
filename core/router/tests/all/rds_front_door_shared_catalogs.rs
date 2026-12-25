// SPDX-License-Identifier: CC0-1.0

//! One front door, ONE published catalog: the read-only catalog reports of the shared `rds`
//! query API answer the same rows, in the same order and with the same per-row member set,
//! whichever of that door's service views a request is addressed at — and the classes they
//! publish for an engine are that engine's own control plane's, every one of them orderable.
//!
//! Amazon RDS, Amazon DocumentDB and Amazon Neptune are three emulated views of one front
//! door. A client reaches it under the `rds` signing name every SDK sends — including an SDK
//! DocumentDB client, which signs `rds` and so lands on the Amazon RDS view — and under each
//! peer's own routing key. The catalog a view answers is therefore not that view's to invent:
//! `DescribeEventCategories`, `DescribeDBEngineVersions` and
//! `DescribeOrderableDBInstanceOptions` are reference reads of the door's own published
//! catalog, so the answer a client gets cannot depend on how it addressed the door.
//!
//! What a view answers is the members ITS OWN model declares PLUS the elements the door writes
//! on the record whichever view answers: the shared catalog is the rows, their order, the
//! members both models declare, and the door's own record elements
//! (`service_common::rds_front_door_catalog_elements`) — so a member only the Amazon RDS model
//! declares is still reported by the DocumentDB view, as an element of the door's record rather
//! than as a member that view's model has. A member the door writes on no record of this engine
//! at all is reported by the view whose model declares it and by no other — the per-member
//! tables below say which is which.
//!
//! The rules the tests in this file assert, all four over the same assembled router:
//!
//! * the event-category table, the engine-version rows and the orderable options are the
//!   door's own, published in the door's own order, with the members each view declares;
//! * an engine-version record and an orderable option carry the capability elements the
//!   recorded wire of such a read carries on EVERY record, with the engine-fixed values the
//!   one shared engine catalog holds (`service_common::docdb_engine_catalog`);
//! * the instance classes published for an engine are the ones that engine's own control-plane
//!   table names, crossed with the storage types it is ordered with, and no class of a
//!   generation it is not offered in;
//! * every class that table publishes is ORDERABLE: the option report offers it and a create
//!   of a cluster member in it is accepted and reads back in it.
//!
//! The expectations below are written out rather than read back from the catalog the handlers
//! answer from, so a change to that catalog has to be made here too. Their source is the
//! published Amazon DocumentDB engine catalog and the published Amazon RDS event-category
//! table, which the emulator holds in `service_common::docdb_engine_catalog` and
//! `service_common::rds_event_categories`; the rows cover entries the issues that prompted
//! these rules did not cite (`custom-engine-version`, the 4.0 engine versions, the
//! `db.r5.large` and `db.r8g.48xlarge` classes, the IO-optimized storage type).
//!
//! The four rules share one harness — one credential-scope builder, one XML reader and one
//! table of published values — because they read the same reports of the same door; a second
//! copy of that harness would let them drift, and this target's compiled code has to stay
//! inside the link budget.
//!
//! Assembling the router costs stack (see `boot_serve.rs`), so it is built — and the requests
//! driven — on an explicitly sized thread.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The awsQuery API version every view of this front door shares.
const API_VERSION: &str = "2014-10-31";

/// The region every request below is signed for. Its published zone list is longer than the
/// three zones one cluster spreads itself over, which is what the option report must carry.
const REGION: &str = "us-west-2";

/// The Availability Zones AWS publishes for [`REGION`].
const REGION_ZONES: [&str; 4] = ["us-west-2a", "us-west-2b", "us-west-2c", "us-west-2d"];

/// The engine whose own control plane publishes the capability and class tables these reads
/// are read against, as its `Engine` member spells it ("Valid values: docdb").
const DOCUMENT_ENGINE: &str = "docdb";

/// The signing name every AWS SDK client of this front door sends, DocumentDB's included,
/// and so the routing key its catalog reads resolve to.
const SHARED_SIGNING_NAME: &str = "rds";

/// The release the option rows are read for: the version a cluster created without an
/// `EngineVersion` runs, which the engine's catalog designates as its default.
const DOCUMENT_VERSION: &str = "5.0.0";

/// The serverless capacity class, which a cluster member of any cluster engine of this door is
/// ordered with — the document engine's included, whose control plane publishes serverless
/// platform versions of its own. It is not a `db.<family>.<size>` class.
const SERVERLESS_CLASS: &str = "db.serverless";

/// The storage types an option of this engine is offered with, in the order its own
/// `CreateDBCluster$StorageType` publishes them ("standard | iopt1"): the class is offered
/// once per type, because the type is part of what an order picks.
const STORAGE_TYPES: [&str; 2] = ["standard", "iopt1"];

/// The event source types the front door publishes a category map for, in the order it
/// publishes them — which is NOT alphabetical — each with the categories of that source type
/// in their published order.
const EVENT_CATEGORIES: &[(&str, &[&str])] = &[
    (
        "db-snapshot",
        &["notification", "creation", "deletion", "restoration"],
    ),
    ("db-parameter-group", &["configuration change"]),
    (
        "db-instance",
        &[
            "backup",
            "deletion",
            "availability",
            "creation",
            "low storage",
            "restoration",
            "configuration change",
            "failover",
            "maintenance",
            "failure",
            "notification",
            "read replica",
            "recovery",
            "security",
            "backtrack",
            "security patching",
        ],
    ),
    ("db-security-group", &["configuration change", "failure"]),
    ("db-cluster-snapshot", &["backup", "notification"]),
    (
        "db-cluster",
        &[
            "failover",
            "migration",
            "failure",
            "notification",
            "serverless",
            "creation",
            "deletion",
            "maintenance",
            "configuration change",
            "global-failover",
        ],
    ),
    ("custom-engine-version", &["failure"]),
    (
        "db-proxy",
        &["creation", "configuration change", "deletion", "failure"],
    ),
    (
        "blue-green-deployment",
        &["creation", "failure", "deletion", "notification"],
    ),
    (
        "db-shard-group",
        &[
            "creation",
            "deletion",
            "availability",
            "maintenance",
            "failure",
            "notification",
        ],
    ),
    (
        "zero-etl",
        &["creation", "deletion", "failure", "notification"],
    ),
    // The source types the front door has grown since those: a DB cluster parameter group,
    // an Amazon S3 Tables integration, and a snapshot of a DB cluster parameter group.
    ("db-cluster-group", &["notification", "failure", "backup"]),
    (
        "integration-s3tables",
        &["creation", "deletion", "failure", "notification"],
    ),
    ("db-cluster-group-snapshot", &["backup", "failure"]),
];

/// One published Amazon DocumentDB engine version: the version, its major line, its
/// parameter-group family, and the versions it can be upgraded to in place.
struct DocdbVersion {
    version: &'static str,
    major: &'static str,
    family: &'static str,
    upgrade_targets: &'static [&'static str],
}

/// The engine versions the front door publishes for Amazon DocumentDB, oldest first, with
/// the upgrade path each one has: a later release of its own line, and a release of a later
/// major line from the first line this engine upgrades in place to (5.0) — so a 3.6 row's
/// targets skip the 4.0 one.
const DOCDB_VERSIONS: &[DocdbVersion] = &[
    DocdbVersion {
        version: "3.6.0",
        major: "3.6",
        family: "docdb3.6",
        upgrade_targets: &["5.0.0", "5.0.1", "5.0.2", "8.0.0"],
    },
    DocdbVersion {
        version: "4.0.0",
        major: "4.0",
        family: "docdb4.0",
        upgrade_targets: &["4.0.1", "4.0.2", "4.0.3", "5.0.0", "5.0.1", "5.0.2", "8.0.0"],
    },
    DocdbVersion {
        version: "4.0.1",
        major: "4.0",
        family: "docdb4.0",
        upgrade_targets: &["4.0.2", "4.0.3", "5.0.0", "5.0.1", "5.0.2", "8.0.0"],
    },
    DocdbVersion {
        version: "4.0.2",
        major: "4.0",
        family: "docdb4.0",
        upgrade_targets: &["4.0.3", "5.0.0", "5.0.1", "5.0.2", "8.0.0"],
    },
    DocdbVersion {
        version: "4.0.3",
        major: "4.0",
        family: "docdb4.0",
        upgrade_targets: &["5.0.0", "5.0.1", "5.0.2", "8.0.0"],
    },
    DocdbVersion {
        version: "5.0.0",
        major: "5.0",
        family: "docdb5.0",
        upgrade_targets: &["5.0.1", "5.0.2", "8.0.0"],
    },
    DocdbVersion {
        version: "5.0.1",
        major: "5.0",
        family: "docdb5.0",
        upgrade_targets: &["5.0.2", "8.0.0"],
    },
    DocdbVersion {
        version: "5.0.2",
        major: "5.0",
        family: "docdb5.0",
        upgrade_targets: &["8.0.0"],
    },
    DocdbVersion {
        version: "8.0.0",
        major: "8.0",
        family: "docdb8.0",
        upgrade_targets: &[],
    },
];

/// The description the front door reports for every version of this engine, and for every
/// upgrade target onto one: the product's own full name.
const DOCDB_DESCRIPTION: &str = "Amazon DocumentDB (with MongoDB compatibility)";

/// The capability flag BOTH views' models declare on an engine VERSION of this engine. A
/// DocumentDB cluster — not its member instance — owns the storage, the readers and the
/// Regions, and the Aurora and Amazon RDS features belong to other engines of the same door,
/// so the one capability a version of this engine publishes is the certificate rotation.
const SHARED_VERSION_CAPABILITIES: &[(&str, bool)] =
    &[("SupportsCertificateRotationWithoutRestart", true)];

/// The engine-version members the front door publishes on a record of this engine through EVERY
/// view of it, each with the value it reports for this engine.
///
/// The door answers a catalog read from its OWN record whichever view a client addressed: the
/// Amazon RDS view's model declares these members and that view projects them, the Amazon
/// DocumentDB view's model declares none of them, and the door writes them on that view's record
/// as elements of its own (`service_common::rds_front_door_catalog_elements`). A client reading
/// this engine's catalog therefore reads ONE record, whichever view it addressed.
const SHARED_VERSION_MEMBERS: &[(&str, &str)] = &[
    ("Status", "available"),
    ("SupportsReadReplica", "false"),
    ("SupportsGlobalDatabases", "false"),
    ("SupportsParallelQuery", "false"),
    ("SupportsBabelfish", "false"),
    ("SupportsLimitlessDatabase", "false"),
    ("SupportsDataGroups", "false"),
    ("SupportsIntegrations", "false"),
    ("SupportsLocalWriteForwarding", "false"),
    ("SupportsRDSProxy", "false"),
    ("SupportsCluster", "false"),
];

/// The capability members only the Amazon RDS view's model declares on an ORDERABLE OPTION
/// of this engine, each with the value that view reports: the instance takes no Multi-AZ
/// standby, no read replica and no Enhanced Monitoring of its own, while the cluster it joins
/// is what makes the class part of a cluster and able to join a global cluster. The Amazon
/// DocumentDB model's own `OrderableDBInstanceOption` declares none of them, and the door
/// publishes no element of its own for them, so that view reports none rather than inventing
/// one — unlike the elements the door DOES write on every view's option record
/// ([`OPTION_ELEMENTS`]).
const RDS_ONLY_OPTION_MEMBERS: &[(&str, bool)] = &[
    ("MultiAZCapable", false),
    ("ReadReplicaCapable", false),
    ("SupportsEnhancedMonitoring", false),
    ("SupportsClusters", true),
    ("SupportsGlobalDatabases", true),
    ("SupportsStorageEncryption", true),
    ("SupportsIops", false),
    ("SupportsStorageThroughput", false),
    ("SupportsHttpEndpoint", false),
    ("SupportsKerberosAuthentication", false),
    ("SupportsDedicatedLogVolume", false),
    ("SupportsAdditionalStorageVolumes", false),
    ("OutpostCapable", false),
];

/// The network types an option of this engine is offered with, in the order the report
/// publishes them, after the one capacity MODE it is ordered in. They are the unnamed
/// `<member>` lists an option of this engine carries: `SupportedNetworkTypes` and
/// `SupportedEngineModes` are members only the Amazon RDS view's model declares (see
/// [`RDS_ONLY_OPTION_MEMBERS`]), and the mode is the one this engine's own catalog publishes
/// for a cluster member of it (`provisioned`).
const OPTION_LIST_MEMBERS: [&str; 3] = ["provisioned", "IPV4", "DUAL"];

/// The elements the front door publishes on an engine-version record of that engine, each
/// with the value the engine's capability set holds.
const VERSION_ELEMENTS: [(&str, &str); 2] =
    [("SupportsRDSProxy", "false"), ("SupportsCluster", "false")];

/// The element published on each upgrade target of such a record.
const TARGET_ELEMENTS: [(&str, &str); 1] = [("SupportsSnapshotUpgrade", "false")];

/// The elements published on an orderable option of that engine.
const OPTION_ELEMENTS: [(&str, &str); 3] = [
    ("SupportsOptimizedReads", "false"),
    ("SupportsOptimizedWrites", "false"),
    ("RequiresCustomProcessorFeatures", "false"),
];

/// One instance class per family the document engine is offered in, so an option's elements
/// are read in each of them rather than in one.
const OPTION_CLASSES: [&str; 6] = [
    "db.r5.large",
    "db.r6g.8xlarge",
    "db.r6gd.16xlarge",
    "db.r8g.xlarge",
    "db.t3.medium",
    "db.r5.24xlarge",
];

/// The classes the document engine's own instance-class table publishes, which is the one
/// table both views of this door read for it.
///
/// Source: the "Amazon DocumentDB instance classes" section of the Amazon DocumentDB
/// Developer Guide, which the emulator holds in
/// `service_common::docdb_engine_catalog::INSTANCE_FAMILIES` — the two burstable `medium`
/// classes, the memory-optimised `r5` line up to `24xlarge`, the Graviton `r6g` line up to
/// `16xlarge`, the NVMe-backed `r6gd` line from `xlarge` up to `16xlarge` and the current
/// `r8g` line in the whole of its own range. They are written out here rather than read back
/// from that table, so a change to it has to be made here too.
const DOCUMENT_CLASSES: &[&str] = &[
    "db.t3.medium",
    "db.t4g.medium",
    "db.r5.large",
    "db.r5.xlarge",
    "db.r5.2xlarge",
    "db.r5.4xlarge",
    "db.r5.8xlarge",
    "db.r5.12xlarge",
    "db.r5.16xlarge",
    "db.r5.24xlarge",
    "db.r6g.large",
    "db.r6g.xlarge",
    "db.r6g.2xlarge",
    "db.r6g.4xlarge",
    "db.r6g.8xlarge",
    "db.r6g.12xlarge",
    "db.r6g.16xlarge",
    "db.r6gd.xlarge",
    "db.r6gd.2xlarge",
    "db.r6gd.4xlarge",
    "db.r6gd.8xlarge",
    "db.r6gd.12xlarge",
    "db.r6gd.16xlarge",
    "db.r8g.large",
    "db.r8g.xlarge",
    "db.r8g.2xlarge",
    "db.r8g.4xlarge",
    "db.r8g.8xlarge",
    "db.r8g.12xlarge",
    "db.r8g.16xlarge",
    "db.r8g.24xlarge",
    "db.r8g.48xlarge",
    SERVERLESS_CLASS,
];

/// One engine the door serves, and the classes its report must and must not name.
struct EngineRow {
    /// The `Engine` the report is read for.
    engine: &'static str,
    /// A class the engine's own published table names.
    offered: &'static str,
    /// A class of a generation this engine is NOT offered in, which another engine of the same
    /// door IS: a report that named it would tell a caller to order what the engine cannot be.
    not_offered: &'static str,
}

/// The engines under test. `db.r6i.*` is in the door's own Aurora list and in the graph
/// engine's; `db.r7g.*` is in the door's own list and the graph engine's and in neither the
/// document engine's; the NVMe-backed `db.r6gd.*` classes and the current `db.r8g.*` ones are
/// the document engine's and neither of the other two's.
const ENGINE_ROWS: &[EngineRow] = &[
    EngineRow {
        engine: DOCUMENT_ENGINE,
        offered: "db.r5.24xlarge",
        not_offered: "db.r6i.large",
    },
    EngineRow {
        engine: DOCUMENT_ENGINE,
        offered: "db.r6gd.12xlarge",
        not_offered: "db.r6gd.32xlarge",
    },
    EngineRow {
        engine: DOCUMENT_ENGINE,
        offered: "db.r8g.48xlarge",
        not_offered: "db.r7g.large",
    },
    EngineRow {
        engine: "aurora-postgresql",
        offered: "db.r6i.large",
        not_offered: "db.r5.24xlarge",
    },
    EngineRow {
        engine: "neptune",
        offered: "db.r5.24xlarge",
        not_offered: "db.t3.large",
    },
];

/// The class whose own option members are read, one of the NVMe-backed classes the engine's
/// table publishes: which classes are offered at all is asserted over the whole published
/// list ([`DOCUMENT_CLASSES`]), so what is read here is what ONE option of an offered class
/// reports about the order it describes.
const OPTION_MEMBER_CLASS: &str = "db.r6gd.12xlarge";

/// The class a cluster member is created in, to prove the published table and the create
/// agree: one of the NVMe-backed classes, which no create of this engine could name before the
/// table published the family.
const ORDERED_CLASS: &str = "db.r6gd.4xlarge";

/// POST one awsQuery action to the router under `signing_name`'s routing key and hand back
/// the body, which a catalog read is answered 200 with.
fn call(
    router: &smithy_server_runtime::MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    signing_name: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version={API_VERSION}");
    for (name, value) in params {
        body.push_str(&format!("&{name}={value}"));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("http://localhost/")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("host", "localhost")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {signing_name:?} {action}: a catalog read is answered 200, got {status} with \
         {body}"
    );
    body
}

/// A router carrying every service, and a runtime to drive it with: the assembly each rule
/// below reads the one front door's reports through.
fn assembled() -> (
    smithy_server_runtime::MultiServiceRouter,
    tokio::runtime::Runtime,
) {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = build_router(engine);
    router.set_request_authentication(false);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a current-thread runtime");
    (router, runtime)
}

/// Every text carried by `<tag>` elements of `xml`, in document order.
fn texts(xml: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else { break };
        found.push(after[..end].to_string());
        rest = &after[end + close.len()..];
    }
    found
}

/// The first text carried by a `<tag>` element of `xml`, if any.
fn text(xml: &str, tag: &str) -> Option<String> {
    texts(xml, tag).into_iter().next()
}

/// The `<tag>…</tag>` subtrees of `xml`, in document order. The reports below nest no tag
/// inside another of the same name, so the first closing tag ends the subtree.
fn subtrees(xml: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start..];
        let Some(end) = after.find(&close) else { break };
        found.push(after[..end + close.len()].to_string());
        rest = &after[end + close.len()..];
    }
    found
}

/// `record` with its `<tag>…</tag>` subtree cut out, so a record's OWN elements are read
/// without the ones of a record nested inside it: an engine-version record carries its
/// upgrade targets, and a target reports two of the same element names.
fn without(record: &str, tag: &str) -> String {
    let close = format!("</{tag}>");
    match (record.find(&format!("<{tag}")), record.find(&close)) {
        (Some(start), Some(end)) => {
            format!("{}{}", &record[..start], &record[end + close.len()..])
        }
        _ => record.to_string(),
    }
}

/// The classes an option report NAMES, without repeats and in the order it reports them.
fn reported_classes(xml: &str) -> Vec<String> {
    let mut classes: Vec<String> = Vec::new();
    for class in texts(xml, "DBInstanceClass") {
        if !classes.contains(&class) {
            classes.push(class);
        }
    }
    classes
}

#[test]
fn every_view_of_the_rds_front_door_publishes_one_catalog() {
    std::thread::Builder::new()
        .name("rds-shared-catalogs".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let (router, runtime) = assembled();

            // ---------------------------------------------------------------
            // The event-category catalog: one table, published order, unsorted
            // ---------------------------------------------------------------
            let published: Vec<String> = EVENT_CATEGORIES
                .iter()
                .map(|(source_type, _)| (*source_type).to_string())
                .collect();
            let mut alphabetical = published.clone();
            alphabetical.sort_unstable();
            // The Amazon Neptune view's own `DescribeEventCategories` is still scaffolded
            // (its own stub issue), so the two views that answer it are the ones compared.
            for key in [SHARED_SIGNING_NAME, DOCUMENT_ENGINE] {
                let body = call(&router, &runtime, key, "DescribeEventCategories", &[]);
                let reported = texts(&body, "SourceType");
                assert_eq!(
                    reported, published,
                    "case {key:?}: every view publishes the front door's source types in its \
                     own order, got {reported:?}"
                );
                assert_ne!(
                    reported, alphabetical,
                    "case {key:?}: the published sequence is the catalog's own, not a sort, \
                     got {reported:?}"
                );
                // Each map's categories keep the published order too, which is what a client
                // that renders or diffs the table positionally reads.
                for (source_type, categories) in EVENT_CATEGORIES {
                    let one = call(
                        &router,
                        &runtime,
                        key,
                        "DescribeEventCategories",
                        &[("SourceType", source_type)],
                    );
                    let expected: Vec<String> = categories
                        .iter()
                        .map(|category| (*category).to_string())
                        .collect();
                    let got = (texts(&one, "SourceType"), texts(&one, "EventCategory"));
                    assert_eq!(
                        got,
                        (vec![(*source_type).to_string()], expected),
                        "case {key:?} {source_type:?}: expected that source type's published \
                         categories in their published order, got {got:?}"
                    );
                }
            }

            // ---------------------------------------------------------------
            // The engine-version catalog of the `docdb` engine
            // ---------------------------------------------------------------
            let published_versions: Vec<String> = DOCDB_VERSIONS
                .iter()
                .map(|row| row.version.to_string())
                .collect();
            for key in [SHARED_SIGNING_NAME, DOCUMENT_ENGINE] {
                // The Amazon RDS view reports every engine of the door, so its answer is
                // narrowed to this engine and read with the deprecated rows included; the
                // DocumentDB view publishes this engine only.
                let narrowed: &[(&str, &str)] = match key == SHARED_SIGNING_NAME {
                    true => &[("Engine", DOCUMENT_ENGINE), ("IncludeAll", "true")],
                    false => &[("Engine", DOCUMENT_ENGINE)],
                };
                let body = call(
                    &router,
                    &runtime,
                    key,
                    "DescribeDBEngineVersions",
                    narrowed,
                );
                let rows = subtrees(&body, "DBEngineVersion");
                let reported: Vec<String> = rows
                    .iter()
                    .filter_map(|row| text(row, "EngineVersion"))
                    .collect();
                assert_eq!(
                    reported, published_versions,
                    "case {key:?}: every view reports the engine's published versions, oldest \
                     first, got {reported:?}"
                );
                for (row, expected) in rows.iter().zip(DOCDB_VERSIONS) {
                    let case = format!("{key} {}", expected.version);
                    // The record's OWN members, read with its upgrade-target list cut out: a
                    // target carries members of the same names, and the door writes the elements
                    // of a record after the members that view's model declares.
                    let own = without(row, "ValidUpgradeTarget");
                    let got = (
                        text(&own, "Engine"),
                        text(&own, "DBParameterGroupFamily"),
                        text(&own, "DBEngineVersionDescription"),
                    );
                    assert_eq!(
                        got,
                        (
                            Some(DOCUMENT_ENGINE.to_string()),
                            Some(expected.family.to_string()),
                            Some(DOCDB_DESCRIPTION.to_string()),
                        ),
                        "case {case:?}: expected the published family and description, got \
                         {got:?}"
                    );
                    // The line the release belongs to and the release within that line: two
                    // members of the door's record that the Amazon DocumentDB model declares
                    // nowhere and that every view of the door publishes all the same; see
                    // [`SHARED_VERSION_MEMBERS`].
                    let minor = expected
                        .version
                        .strip_prefix(&format!("{}.", expected.major))
                        .unwrap_or_default();
                    let components = (
                        text(&own, "MajorEngineVersion"),
                        text(&own, "MinorEngineVersion"),
                    );
                    assert_eq!(
                        components,
                        (
                            Some(expected.major.to_string()),
                            Some(minor.to_string()),
                        ),
                        "case {case:?}: expected the line and the release within it, got \
                         {components:?}"
                    );
                    for (member, flag) in SHARED_VERSION_CAPABILITIES {
                        let got = text(&own, member);
                        assert_eq!(
                            got,
                            Some(flag.to_string()),
                            "case {case:?}: expected {member} {flag}, got {got:?}"
                        );
                    }
                    for (member, value) in SHARED_VERSION_MEMBERS {
                        let got = text(&own, member);
                        assert_eq!(
                            got,
                            Some((*value).to_string()),
                            "case {case:?}: expected {member} {value:?}, got {got:?}"
                        );
                    }
                    let targets = subtrees(row, "UpgradeTarget");
                    let named: Vec<String> = targets
                        .iter()
                        .filter_map(|target| text(target, "EngineVersion"))
                        .collect();
                    assert_eq!(
                        named,
                        expected
                            .upgrade_targets
                            .iter()
                            .map(|target| (*target).to_string())
                            .collect::<Vec<_>>(),
                        "case {case:?}: expected the published upgrade targets, got {named:?}"
                    );
                    for target in &targets {
                        let version = text(target, "EngineVersion").unwrap_or_default();
                        let crosses_a_line = !version.starts_with(&format!("{}.", expected.major));
                        let got = (
                            text(target, "IsMajorVersionUpgrade"),
                            text(target, "Description"),
                        );
                        assert_eq!(
                            got,
                            (
                                Some(crosses_a_line.to_string()),
                                Some(DOCDB_DESCRIPTION.to_string()),
                            ),
                            "case {case:?} -> {version}: a target that leaves the version's \
                             line is a major-version upgrade, got {got:?}"
                        );
                    }
                }
            }

            // ---------------------------------------------------------------
            // The orderable-option catalog of the `docdb` engine
            // ---------------------------------------------------------------
            for key in [SHARED_SIGNING_NAME, DOCUMENT_ENGINE] {
                let body = call(
                    &router,
                    &runtime,
                    key,
                    "DescribeOrderableDBInstanceOptions",
                    &[
                        ("Engine", DOCUMENT_ENGINE),
                        ("EngineVersion", DOCUMENT_VERSION),
                        ("DBInstanceClass", "db.r5.large"),
                    ],
                );
                let options = subtrees(&body, "OrderableDBInstanceOption");
                let storage_types: Vec<String> = options
                    .iter()
                    .filter_map(|option| text(option, "StorageType"))
                    .collect();
                assert_eq!(
                    storage_types,
                    STORAGE_TYPES
                        .iter()
                        .map(|storage_type| (*storage_type).to_string())
                        .collect::<Vec<_>>(),
                    "case {key:?}: one option per (version, class, storage type) this engine \
                     offers, got {body}"
                );
                for option in &options {
                    let zones = texts(option, "Name");
                    assert_eq!(
                        zones,
                        REGION_ZONES
                            .iter()
                            .map(|zone| (*zone).to_string())
                            .collect::<Vec<_>>(),
                        "case {key:?}: an option is offered in the Region's published zones, \
                         got {zones:?}"
                    );
                    for (member, flag) in RDS_ONLY_OPTION_MEMBERS {
                        let got = text(option, member);
                        let want = (key == SHARED_SIGNING_NAME).then(|| flag.to_string());
                        assert_eq!(
                            got, want,
                            "case {key:?}: expected {member} {want:?}, got {got:?}"
                        );
                    }
                    let list_members = texts(option, "member");
                    let want: Vec<String> = match key == SHARED_SIGNING_NAME {
                        true => OPTION_LIST_MEMBERS
                            .iter()
                            .map(|value| (*value).to_string())
                            .collect(),
                        false => Vec::new(),
                    };
                    assert_eq!(
                        list_members, want,
                        "case {key:?}: expected {want:?}, got {list_members:?}"
                    );
                }
            }
        })
        .expect("the catalog thread starts")
        .join()
        .expect("the catalog thread finishes");
}

#[test]
fn the_view_an_sdk_document_client_reaches_publishes_the_front_door_catalog_elements() {
    std::thread::Builder::new()
        .name("rds-front-door-catalog-elements".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let (router, runtime) = assembled();

            // ---------------------------------------------------------------
            // The engine-version catalog, and the upgrade targets inside it
            // ---------------------------------------------------------------
            let body = call(
                &router,
                &runtime,
                SHARED_SIGNING_NAME,
                "DescribeDBEngineVersions",
                &[("Engine", DOCUMENT_ENGINE), ("MaxRecords", "100")],
            );
            let records = subtrees(&body, "DBEngineVersion");
            assert!(
                records.len() > 1,
                "the front door publishes several releases of this engine, got {} in {body}",
                records.len()
            );
            let mut targets_read = 0usize;
            for record in &records {
                // The record's own elements, read with its upgrade-target list cut out: a
                // target reports two of the same element names.
                let own = without(record, "ValidUpgradeTarget");
                let version = text(&own, "EngineVersion").expect("a record names its release");
                let case = format!("{DOCUMENT_ENGINE} {version}");
                // The release's own minor component, read off the release number itself.
                let minor = version
                    .rsplit('.')
                    .next()
                    .expect("a release carries a minor component");
                let reported = text(&own, "MinorEngineVersion");
                assert_eq!(
                    reported,
                    Some(minor.to_string()),
                    "case {case:?}: expected MinorEngineVersion {minor:?}, got {reported:?} \
                     in {record}"
                );
                for (name, value) in VERSION_ELEMENTS {
                    let reported = text(&own, name);
                    assert_eq!(
                        reported,
                        Some(value.to_string()),
                        "case {case:?}: expected {name} {value:?}, got {reported:?} in \
                         {record}"
                    );
                }
                for target in subtrees(record, "UpgradeTarget") {
                    let onto =
                        text(&target, "EngineVersion").expect("a target names the release it leads to");
                    let case = format!("{case} -> {onto}");
                    // A target's two version components are the TARGET's own.
                    let (line, minor) = onto
                        .rsplit_once('.')
                        .expect("a release carries a line and a minor component");
                    let reported = (
                        text(&target, "MajorEngineVersion"),
                        text(&target, "MinorEngineVersion"),
                    );
                    assert_eq!(
                        reported,
                        (Some(line.to_string()), Some(minor.to_string())),
                        "case {case:?}: a target reports its own release components, got \
                         {reported:?} in {target}"
                    );
                    for (name, value) in TARGET_ELEMENTS {
                        let reported = text(&target, name);
                        assert_eq!(
                            reported,
                            Some(value.to_string()),
                            "case {case:?}: expected {name} {value:?}, got {reported:?} \
                             in {target}"
                        );
                    }
                    targets_read += 1;
                }
            }
            assert!(
                targets_read > 0,
                "the published releases have upgrade paths, so some target must have been \
                 read, read {targets_read}"
            );

            // ---------------------------------------------------------------
            // The orderable-option catalog
            // ---------------------------------------------------------------
            for class in OPTION_CLASSES {
                let body = call(
                    &router,
                    &runtime,
                    SHARED_SIGNING_NAME,
                    "DescribeOrderableDBInstanceOptions",
                    &[
                        ("Engine", DOCUMENT_ENGINE),
                        ("DBInstanceClass", class),
                        ("MaxRecords", "100"),
                    ],
                );
                let options = subtrees(&body, "OrderableDBInstanceOption");
                assert!(
                    !options.is_empty(),
                    "case {class:?}: this engine is offered on that class, so the report \
                     must carry its options, got {body}"
                );
                for option in &options {
                    let storage = text(option, "StorageType").unwrap_or_default();
                    let case = format!("{DOCUMENT_ENGINE} {class} {storage}");
                    for (name, value) in OPTION_ELEMENTS {
                        let reported = text(option, name);
                        assert_eq!(
                            reported,
                            Some(value.to_string()),
                            "case {case:?}: expected {name} {value:?}, got {reported:?} \
                             in {option}"
                        );
                    }
                }
            }

            // ---------------------------------------------------------------
            // The peer view, which the door writes the same elements on
            // ---------------------------------------------------------------
            let body = call(
                &router,
                &runtime,
                DOCUMENT_ENGINE,
                "DescribeOrderableDBInstanceOptions",
                &[
                    ("Engine", DOCUMENT_ENGINE),
                    ("DBInstanceClass", OPTION_CLASSES[0]),
                ],
            );
            let options = subtrees(&body, "OrderableDBInstanceOption");
            assert!(
                !options.is_empty(),
                "the DocumentDB view answers this read too, got {body}"
            );
            for option in &options {
                for (name, value) in OPTION_ELEMENTS {
                    let reported = text(option, name);
                    assert_eq!(
                        reported,
                        Some(value.to_string()),
                        "the door publishes its own elements on the option record of every view \
                         that answers for this engine, so {name} is reported here too, got \
                         {reported:?} in {option}"
                    );
                }
            }
        })
        .expect("the catalog-element thread starts")
        .join()
        .expect("the catalog-element thread finishes");
}

#[test]
fn the_document_engines_own_instance_classes_are_published_by_every_view() {
    std::thread::Builder::new()
        .name("rds-document-classes".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let (router, runtime) = assembled();

            // The classes the document engine's own catalog publishes, which is the ONE
            // table both views of this door read ([`DOCUMENT_CLASSES`]).
            let published: Vec<String> = DOCUMENT_CLASSES
                .iter()
                .map(|class| (*class).to_string())
                .collect();

            // Both views of the door answer the same class list for that engine, and it is
            // the catalog's own: a client that enumerates options to pick a class reads the
            // same answer however it addressed the door.
            for key in [SHARED_SIGNING_NAME, DOCUMENT_ENGINE] {
                let body = call(
                    &router,
                    &runtime,
                    key,
                    "DescribeOrderableDBInstanceOptions",
                    &[
                        ("Engine", DOCUMENT_ENGINE),
                        ("EngineVersion", DOCUMENT_VERSION),
                        ("MaxRecords", "100"),
                    ],
                );
                let mut reported = reported_classes(&body);
                reported.sort_unstable();
                let mut expected = published.clone();
                expected.sort_unstable();
                assert_eq!(
                    reported, expected,
                    "case {key:?}: every view publishes the engine's own class list, got \
                     {reported:?}"
                );
                // Each class is offered once per storage type the engine is ordered with,
                // so the option count is the whole matrix of one release.
                let options = texts(&body, "DBInstanceClass").len();
                assert_eq!(
                    options,
                    published.len() * STORAGE_TYPES.len(),
                    "case {key:?}: expected {} class(es) crossed with {} storage type(s), got \
                     {options}",
                    published.len(),
                    STORAGE_TYPES.len()
                );
                // The options of a release are published grouped by instance class, so the
                // NVMe-backed family is published as a block of its own between the Graviton
                // line it follows and the current one it precedes — a client that pages or
                // indexes into the report reads the option metadata of the class at that
                // position.
                let class_order = texts(&body, "DBInstanceClass");
                let position = |family: &str, last: bool| {
                    let mut found = class_order
                        .iter()
                        .enumerate()
                        .filter(|(_, class)| class.starts_with(&format!("db.{family}.")))
                        .map(|(index, _)| index);
                    match last {
                        true => found.next_back(),
                        false => found.next(),
                    }
                };
                let order = (
                    position("r6g", true),
                    position("r6gd", false),
                    position("r6gd", true),
                    position("r8g", false),
                );
                let (last_r6g, first_r6gd, last_r6gd, first_r8g) = order;
                assert!(
                    [last_r6g, first_r6gd, last_r6gd, first_r8g]
                        .iter()
                        .all(Option::is_some)
                        && last_r6g < first_r6gd
                        && last_r6gd < first_r8g,
                    "case {key:?}: expected the NVMe family between the two Graviton lines, \
                     got {order:?} in {class_order:?}"
                );
                // The storage types reported for ONE class are the engine's own, in the order
                // its own value list publishes them, and what such an option reports about the
                // order it describes: the engine and the release it is orderable with, and the
                // engine's licence setting.
                let one = call(
                    &router,
                    &runtime,
                    key,
                    "DescribeOrderableDBInstanceOptions",
                    &[
                        ("Engine", DOCUMENT_ENGINE),
                        ("EngineVersion", DOCUMENT_VERSION),
                        ("DBInstanceClass", OPTION_MEMBER_CLASS),
                    ],
                );
                let per_option = |value: &str| {
                    STORAGE_TYPES
                        .iter()
                        .map(|_| value.to_string())
                        .collect::<Vec<_>>()
                };
                let reported = (
                    texts(&one, "Engine"),
                    texts(&one, "EngineVersion"),
                    texts(&one, "LicenseModel"),
                    texts(&one, "StorageType"),
                );
                assert_eq!(
                    reported,
                    (
                        per_option(DOCUMENT_ENGINE),
                        per_option(DOCUMENT_VERSION),
                        per_option("na"),
                        STORAGE_TYPES
                            .iter()
                            .map(|storage_type| (*storage_type).to_string())
                            .collect::<Vec<_>>(),
                    ),
                    "case {key:?}: expected the engine's published option members, got \
                     {reported:?}"
                );
                // The zones a HOST class of this engine is offered in, read off the report
                // itself: the Region's own zone list, which is what the capacity class below
                // must be offered in too.
                let host_zones = texts(&one, "Name");
                assert!(
                    !host_zones.is_empty(),
                    "case {key:?}: an option names the zones of the Region the request was \
                     signed for, got {one}"
                );
                // The serverless capacity class IS one of this engine's: its control plane
                // publishes serverless platform versions of its own, and the option of that
                // class is offered per storage type like every other — and in the Region's
                // zones, because which zones a class may be ordered in is the Region's fact
                // rather than the form the class name takes.
                let serverless = call(
                    &router,
                    &runtime,
                    key,
                    "DescribeOrderableDBInstanceOptions",
                    &[
                        ("Engine", DOCUMENT_ENGINE),
                        ("EngineVersion", DOCUMENT_VERSION),
                        ("DBInstanceClass", SERVERLESS_CLASS),
                    ],
                );
                let named = texts(&serverless, "DBInstanceClass");
                assert_eq!(
                    named,
                    vec![SERVERLESS_CLASS.to_string(); STORAGE_TYPES.len()],
                    "case {key:?}: the engine publishes the serverless capacity class once per \
                     storage type, got {serverless}"
                );
                assert_eq!(
                    texts(&serverless, "Name"),
                    host_zones,
                    "case {key:?}: an option of the serverless capacity class names the same \
                     Availability Zones of the Region as a host class of the engine, got \
                     {serverless}"
                );
            }

            // Each control plane the door serves publishes its OWN table, so a class one
            // engine is offered in is not reported for an engine that is not.
            for row in ENGINE_ROWS {
                for (class, expected) in [(row.offered, 1_usize), (row.not_offered, 0)] {
                    let body = call(
                        &router,
                        &runtime,
                        SHARED_SIGNING_NAME,
                        "DescribeOrderableDBInstanceOptions",
                        &[
                            ("Engine", row.engine),
                            ("DBInstanceClass", class),
                            ("MaxRecords", "100"),
                        ],
                    );
                    let named = reported_classes(&body);
                    assert_eq!(
                        named.len(),
                        expected,
                        "case {:?} {class:?}: expected {} class(es) named, got {named:?}",
                        row.engine,
                        expected
                    );
                }
            }
        })
        .expect("the catalog thread starts")
        .join()
        .expect("the catalog thread finishes");
}

#[test]
fn every_class_the_document_engines_table_publishes_is_orderable() {
    std::thread::Builder::new()
        .name("rds-document-orderable".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let (router, runtime) = assembled();

            // The report is what a client pre-flights a create against, so a class it offers
            // is a class a member can be ordered in — read back through the describe, not only
            // off the create's own answer. Both views read the one shared class table, so the
            // order is placed through each of them.
            for key in [SHARED_SIGNING_NAME, DOCUMENT_ENGINE] {
                let cluster = format!("orderable-{key}");
                let instance = format!("orderable-{key}-member");
                let case = format!("{ORDERED_CLASS} ordered via {key}");
                let offered = call(
                    &router,
                    &runtime,
                    key,
                    "DescribeOrderableDBInstanceOptions",
                    &[
                        ("Engine", DOCUMENT_ENGINE),
                        ("EngineVersion", DOCUMENT_VERSION),
                        ("DBInstanceClass", ORDERED_CLASS),
                    ],
                );
                assert_eq!(
                    texts(&offered, "DBInstanceClass"),
                    vec![ORDERED_CLASS.to_string(); STORAGE_TYPES.len()],
                    "case {case:?}: the report offers the class once per storage type before \
                     anything is ordered in it, got {offered}"
                );
                call(
                    &router,
                    &runtime,
                    key,
                    "CreateDBCluster",
                    &[
                        ("DBClusterIdentifier", &cluster),
                        ("Engine", DOCUMENT_ENGINE),
                        ("MasterUsername", "docdbroot"),
                        ("MasterUserPassword", "a-secret-no-one-reads"),
                    ],
                );
                let created = call(
                    &router,
                    &runtime,
                    key,
                    "CreateDBInstance",
                    &[
                        ("DBInstanceIdentifier", &instance),
                        ("DBInstanceClass", ORDERED_CLASS),
                        ("Engine", DOCUMENT_ENGINE),
                        ("DBClusterIdentifier", &cluster),
                    ],
                );
                let minted = texts(&created, "DBInstanceClass");
                assert_eq!(
                    minted,
                    vec![ORDERED_CLASS.to_string()],
                    "case {case:?}: the create answers the class it was given, got {minted:?}"
                );
                let described = call(
                    &router,
                    &runtime,
                    key,
                    "DescribeDBInstances",
                    &[("DBInstanceIdentifier", &instance)],
                );
                let stored = texts(&described, "DBInstanceClass");
                assert_eq!(
                    stored,
                    vec![ORDERED_CLASS.to_string()],
                    "case {case:?}: the stored member is the class it was ordered in, got \
                     {stored:?}"
                );
            }
        })
        .expect("the orderable-class thread starts")
        .join()
        .expect("the orderable-class thread finishes");
}
