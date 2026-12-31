// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for RESOURCE LINKS: the Data Catalog objects that are a POINTER to
//! another database or table.
//!
//! Every call goes over the wire the way a client makes it, through the shared
//! [`crate::wire`] harness.
//!
//! The rule under test: a database created with a `TargetDatabase`, and a table created with a
//! `TargetTable`, hold no contents of their own, so a call addressed to one acts ON THE TARGET
//! — the tables of a database link are the target database's, and the partitions and the
//! partition keys of a table link are the target table's — followed exactly ONE hop, refused
//! with the catalog's own miss while the target does not exist, and served the moment it does.
//! A create that states both a `TargetTable` and a `StorageDescriptor` describes two objects at
//! once and is refused.
//!
//! The suites are tables whose rows differ along what the rule generalises over: which kind of
//! link a call is addressed to, which operation reaches the contents (a read, a listing, a
//! single write and a batch write), how many hops a chain of links is, and whether the target
//! exists yet.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID};

/// The partition keys every table this suite seeds is partitioned by.
const PARTITION_KEYS: [&str; 2] = ["region", "day"];

/// Create a database, optionally as a resource link to `target`.
async fn given_database(router: &MultiServiceRouter, name: &str, target: Option<&str>) {
    let mut input = json!({ "Name": name });
    if let Some(target) = target {
        input["TargetDatabase"] = json!({ "CatalogId": ACCOUNT_ID, "DatabaseName": target });
    }
    ok(router, "CreateDatabase", &json!({ "DatabaseInput": input })).await;
}

/// Create a partitioned table in `database`.
async fn given_table(router: &MultiServiceRouter, database: &str, name: &str) {
    let keys: Vec<Value> = PARTITION_KEYS
        .iter()
        .map(|key| json!({ "Name": key, "Type": "string" }))
        .collect();
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": database,
            "TableInput": {
                "Name": name,
                "PartitionKeys": keys,
                "StorageDescriptor": { "Location": format!("s3://bucket/{database}/{name}/") },
            }
        }),
    )
    .await;
}

/// Create a table resource link in `database` pointing at `target_database`/`target_table`.
async fn given_table_link(
    router: &MultiServiceRouter,
    database: &str,
    name: &str,
    target_database: &str,
    target_table: &str,
) -> (u16, Value) {
    call(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": database,
            "TableInput": {
                "Name": name,
                "TargetTable": {
                    "CatalogId": ACCOUNT_ID,
                    "DatabaseName": target_database,
                    "Name": target_table,
                },
            }
        }),
    )
    .await
}

/// `GetPartitions` for one table, as a client reads them.
async fn get_partitions(
    router: &MultiServiceRouter,
    database: &str,
    table: &str,
) -> (u16, Value) {
    call(
        router,
        "GetPartitions",
        &json!({ "DatabaseName": database, "TableName": table }),
    )
    .await
}

/// The `Values` of every partition one answer carries, in the order it carried them.
fn partition_values(answer: &Value) -> Vec<Vec<String>> {
    answer["Partitions"]
        .as_array()
        .map(|partitions| {
            partitions
                .iter()
                .map(|partition| {
                    partition["Values"]
                        .as_array()
                        .map(|values| {
                            values
                                .iter()
                                .map(|value| value.as_str().unwrap_or_default().to_string())
                                .collect()
                        })
                        .unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The partition keys one `Table` declares, by name.
fn partition_key_names(table: &Value) -> Vec<String> {
    table["PartitionKeys"]
        .as_array()
        .map(|keys| {
            keys.iter()
                .map(|key| key["Name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// A read through a TABLE resource link is served from the target: the link exposes the
/// target's partition keys and storage, and every partition operation reaches the target's
/// partitions — the single read, the listing, the single write and the batch write alike.
///
/// The rows differ along the operation the contents are reached through.
#[tokio::test]
async fn a_table_link_reads_and_writes_the_targets_partitions() {
    let router = emulator();
    given_database(&router, "link_home", None).await;
    given_table(&router, "link_home", "orders").await;
    let (status, body) =
        given_table_link(&router, "link_home", "orders_link", "link_home", "orders").await;
    assert_eq!(
        status, 200,
        "a resource link naming an existing table is created, got {status} with {body}"
    );

    // The link exposes the TARGET's definition: its partition keys are the target's, so a
    // client can address a partition through the link at all.
    let read = ok(
        &router,
        "GetTable",
        &json!({ "DatabaseName": "link_home", "Name": "orders_link" }),
    )
    .await;
    assert_eq!(
        partition_key_names(&read["Table"]),
        PARTITION_KEYS.to_vec(),
        "the link must expose the target's partition keys, got {read}"
    );
    assert_eq!(
        read["Table"]["StorageDescriptor"]["Location"].as_str(),
        Some("s3://bucket/link_home/orders/"),
        "the link must expose the target's storage, got {read}"
    );
    assert_eq!(
        read["Table"]["Name"].as_str(),
        Some("orders_link"),
        "the answer names the object the read addressed, got {read}"
    );

    // A partition created THROUGH the link is a partition of the target, read back through
    // the target and through the link alike.
    let created = call(
        &router,
        "CreatePartition",
        &json!({
            "DatabaseName": "link_home",
            "TableName": "orders_link",
            "PartitionInput": { "Values": ["eu-west-1", "2026-01-01"] },
        }),
    )
    .await;
    assert_eq!(
        created.0, 200,
        "a create through the link writes to the target, got {} with {}",
        created.0, created.1
    );
    for (case, database, table) in [
        ("through the link", "link_home", "orders_link"),
        ("on the target itself", "link_home", "orders"),
    ] {
        let (status, listed) = get_partitions(&router, database, table).await;
        assert_eq!(
            status, 200,
            "case {case}: the listing is served, got {status} with {listed}"
        );
        assert_eq!(
            partition_values(&listed),
            vec![vec!["eu-west-1".to_string(), "2026-01-01".to_string()]],
            "case {case}: the partition written through the link must be the target's, got \
             {listed}"
        );
    }

    // And the single read of that partition, addressed through the link, serves it too.
    let (status, through_link) = call(
        &router,
        "GetPartition",
        &json!({
            "DatabaseName": "link_home",
            "TableName": "orders_link",
            "PartitionValues": ["eu-west-1", "2026-01-01"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the single read through the link serves the target's partition, got {status} with \
         {through_link}"
    );

    // A batch write through the link lands on the target as well.
    let batch = ok(
        &router,
        "BatchCreatePartition",
        &json!({
            "DatabaseName": "link_home",
            "TableName": "orders_link",
            "PartitionInputList": [{ "Values": ["us-east-1", "2026-01-02"] }],
        }),
    )
    .await;
    assert!(
        batch["Errors"].as_array().is_none_or(|errors| errors.is_empty()),
        "the batch write through the link reports no per-item error, got {batch}"
    );
    let (_, after_batch) = get_partitions(&router, "link_home", "orders").await;
    assert_eq!(
        partition_values(&after_batch).len(),
        2,
        "both partitions written through the link must be the target's, got {after_batch}"
    );
}

/// A read or a create addressed to a DATABASE resource link is served from the target
/// database: the listing answers the target's tables, and a table created through the link is
/// created in the target.
#[tokio::test]
async fn a_database_link_routes_table_reads_and_creates_to_the_target() {
    let router = emulator();
    given_database(&router, "home_db", None).await;
    given_database(&router, "link_db", Some("home_db")).await;

    // A table created THROUGH the link is created in the target database.
    given_table(&router, "link_db", "catalogue").await;
    let home = ok(
        &router,
        "GetTables",
        &json!({ "DatabaseName": "home_db" }),
    )
    .await;
    assert_eq!(
        crate::wire::table_names(&home),
        vec!["catalogue".to_string()],
        "the create through the link must land in the target database, got {home}"
    );

    // And the listing through the link answers the target's tables, each attributed to the
    // database that really holds it.
    let through_link = ok(
        &router,
        "GetTables",
        &json!({ "DatabaseName": "link_db" }),
    )
    .await;
    assert_eq!(
        crate::wire::table_names(&through_link),
        vec!["catalogue".to_string()],
        "the listing through the database link must answer the target's tables, got \
         {through_link}"
    );
    assert_eq!(
        through_link["TableList"][0]["DatabaseName"].as_str(),
        Some("home_db"),
        "a table listed through the link belongs to the target database, got {through_link}"
    );

    // A read of ONE table through the link is served from the target too.
    let read = ok(
        &router,
        "GetTable",
        &json!({ "DatabaseName": "link_db", "Name": "catalogue" }),
    )
    .await;
    assert_eq!(
        read["Table"]["Name"].as_str(),
        Some("catalogue"),
        "the single read through the database link serves the target's table, got {read}"
    );
}

/// A link whose target the catalog does not hold resolves to NOTHING: a read of its contents
/// is refused with the catalog's own miss, and the same read is served once the target is
/// created — the link itself is never touched.
///
/// The rows differ along the operation the dangling link is reached through.
#[tokio::test]
async fn a_dangling_link_is_refused_until_its_target_exists() {
    let router = emulator();
    given_database(&router, "dangling_home", None).await;
    let (status, body) = given_table_link(
        &router,
        "dangling_home",
        "absent_link",
        "dangling_home",
        "not_created_yet",
    )
    .await;
    assert_eq!(
        status, 200,
        "a link may be created before its target exists, got {status} with {body}"
    );

    // (case, operation, body) — every way the contents of the dangling link are reached.
    let reads: Vec<(&str, &str, Value)> = vec![
        (
            "the partition listing",
            "GetPartitions",
            json!({ "DatabaseName": "dangling_home", "TableName": "absent_link" }),
        ),
        (
            "the single partition read",
            "GetPartition",
            json!({
                "DatabaseName": "dangling_home",
                "TableName": "absent_link",
                "PartitionValues": ["eu-west-1", "2026-01-01"],
            }),
        ),
        (
            "a partition create",
            "CreatePartition",
            json!({
                "DatabaseName": "dangling_home",
                "TableName": "absent_link",
                "PartitionInput": { "Values": ["eu-west-1", "2026-01-01"] },
            }),
        ),
    ];
    for (case, operation, body) in &reads {
        let (status, refused) = call(&router, operation, body).await;
        assert_eq!(
            status, 400,
            "case {case}: a read through a dangling link is refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "EntityNotFoundException",
            "case {case}: expected the catalog's own miss, got {refused}"
        );
        assert_eq!(
            error_message(&refused),
            "Table not_created_yet not found.",
            "case {case}: the miss must name the target that is missing, got {refused}"
        );
    }

    // The target appears, and the same reads are served — nothing about the link changed. A
    // read of the LINK itself answered all along: the link exists, and it is the contents
    // behind it that were unreachable.
    let link_read = ok(
        &router,
        "GetTable",
        &json!({ "DatabaseName": "dangling_home", "Name": "absent_link" }),
    )
    .await;
    assert_eq!(
        link_read["Table"]["TargetTable"]["Name"].as_str(),
        Some("not_created_yet"),
        "a read of a dangling link answers the link's own record, got {link_read}"
    );
    given_table(&router, "dangling_home", "not_created_yet").await;
    let (status, listed) = get_partitions(&router, "dangling_home", "absent_link").await;
    assert_eq!(
        status, 200,
        "once the target exists the read through the link is served, got {status} with {listed}"
    );
    assert_eq!(
        partition_values(&listed),
        Vec::<Vec<String>>::new(),
        "the target holds no partition yet, so the listing is empty, got {listed}"
    );
}

/// A link whose target is itself a link is followed exactly ONE hop: the call lands on the
/// second link's own record and is not chased further.
#[tokio::test]
async fn a_chain_of_links_is_followed_one_hop_only() {
    let router = emulator();
    given_database(&router, "chain_db", None).await;
    given_table(&router, "chain_db", "chain_target").await;
    given_table_link(&router, "chain_db", "hop_one", "chain_db", "chain_target").await;
    given_table_link(&router, "chain_db", "hop_two", "chain_db", "hop_one").await;

    // The read through the second link lands on the FIRST link's record, so what it reports
    // about where the data is is that link's own pointer — the chain is not walked to the end.
    let read = ok(
        &router,
        "GetTable",
        &json!({ "DatabaseName": "chain_db", "Name": "hop_two" }),
    )
    .await;
    assert_eq!(
        read["Table"]["TargetTable"]["Name"].as_str(),
        Some("chain_target"),
        "the second link resolves one hop, onto the first link's own record, got {read}"
    );

    // And the contents reached through the second link are the first link's own, which as a
    // link holds none: one hop does not reach the table at the end of the chain.
    ok(
        &router,
        "CreatePartition",
        &json!({
            "DatabaseName": "chain_db",
            "TableName": "chain_target",
            "PartitionInput": { "Values": ["eu-west-1", "2026-01-01"] },
        }),
    )
    .await;
    let (status, through_two) = get_partitions(&router, "chain_db", "hop_two").await;
    assert_eq!(
        status, 200,
        "the read through the chain is served, got {status} with {through_two}"
    );
    assert_eq!(
        partition_values(&through_two),
        Vec::<Vec<String>>::new(),
        "one hop lands on a link, which holds no partitions of its own, got {through_two}"
    );
}

/// The whole `Message` a `TableInput` stating both a `TargetTable` and a `StorageDescriptor`
/// is refused with: fixed text stating that the two cannot sit in one table, naming no value of
/// the request. Written out here rather than read from the crate's own constant so this suite
/// pins the wording.
const BOTH_IN_ONE_TABLE: &str =
    "Resource path / storage descriptor and resource link cannot exist together in a table!";

/// A `TableInput` that is a resource link AND carries a definition of its own is refused: the
/// storage of a link's rows is the target's, so an input stating both describes two objects.
///
/// The rows differ along the storage descriptor the input carries beside the `TargetTable`.
#[tokio::test]
async fn a_resource_link_carrying_a_storage_descriptor_is_refused() {
    let router = emulator();
    given_database(&router, "refused_home", None).await;
    given_table(&router, "refused_home", "refused_target").await;

    // (case, the StorageDescriptor the link carries beside its TargetTable)
    let rows: Vec<(&str, Value)> = vec![
        ("a bare location", json!({ "Location": "s3://bucket/elsewhere/" })),
        ("an empty descriptor", json!({})),
        (
            "columns and a location",
            json!({
                "Location": "s3://bucket/elsewhere/",
                "Columns": [{ "Name": "id", "Type": "string" }],
            }),
        ),
    ];
    for (case, storage_descriptor) in &rows {
        let (status, refused) = call(
            &router,
            "CreateTable",
            &json!({
                "DatabaseName": "refused_home",
                "TableInput": {
                    "Name": format!("link_with_storage_{}", case.len()),
                    "TargetTable": {
                        "CatalogId": ACCOUNT_ID,
                        "DatabaseName": "refused_home",
                        "Name": "refused_target",
                    },
                    "StorageDescriptor": storage_descriptor,
                }
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: a link carrying a storage descriptor is refused, got {status} with \
             {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "InvalidInputException",
            "case {case}: expected the catalog's own input refusal, got {refused}"
        );
        // The sentence is the catalog's one wording for this input, whichever storage
        // descriptor the link carried: it states the rule and names no value of the request.
        assert_eq!(
            error_message(&refused),
            BOTH_IN_ONE_TABLE,
            "case {case}: expected Message {BOTH_IN_ONE_TABLE:?}, got {:?}",
            error_message(&refused)
        );
        // Nothing was created: the name the refused create asked for is still free.
        let (read_status, read) = call(
            &router,
            "GetTable",
            &json!({
                "DatabaseName": "refused_home",
                "Name": format!("link_with_storage_{}", case.len()),
            }),
        )
        .await;
        assert_eq!(
            read_status, 400,
            "case {case}: the refused create stored nothing, got {read_status} with {read}"
        );
    }
}
