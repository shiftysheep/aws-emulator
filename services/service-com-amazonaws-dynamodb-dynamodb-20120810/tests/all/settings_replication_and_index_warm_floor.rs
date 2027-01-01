// SPDX-License-Identifier: CC0-1.0

//! Two rules a table DECLARATION is held to, each over the member it is declared through.
//!
//! RULE 1 — `GlobalTableSettingsReplicationMode` is a setting a create or an update puts on a
//! table and every description reports back. The member takes `ENABLED`, `DISABLED` and
//! `ENABLED_WITH_OVERRIDES` (`smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#GlobalTableSettingsReplicationMode")`), and the overriding
//! mode is a mode of a REPLICATION GROUP: it lets a replica override a replicated setting,
//! which a table that is its own only regional table has no replica to do. So a Regional table
//! takes the two plain modes and is refused the overriding one, whichever call asks for it,
//! and `DISABLED` is the state of a table that replicates no settings — the state of every
//! table nobody configured — so a description carries the member for the tables that HAVE a
//! settings replication and for no other.
//!
//! RULE 2 — a `WarmThroughput` named for a resource of an ON-DEMAND table may not be below the
//! throughput such a resource starts with: "newly created on-demand tables can serve up to
//! 4,000 write request units and 12,000 read request units" (the Developer Guide page the
//! refusal links to), and the rule is the resource's rather than the table's — an index
//! declares the same member as its table and its capacity mode is its table's
//! (`GlobalSecondaryIndex$WarmThroughput`, `GlobalSecondaryIndex$ProvisionedThroughput`: "you
//! must use either OnDemandThroughput or ProvisionedThroughput based on your table's capacity
//! mode"), so a figure below that initial rate is refused for the index exactly as for the
//! table, and nothing is created.
//!
//! The rows span what each rule generalises over: every value the mode member takes plus one
//! outside its set, and both calls that carry it; and for the warm floor, which member is below
//! the rate, by how much, which resource it was named for, and the capacity mode the table is
//! in.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, index_named, message, ok};

/// The member both rules below are about, as every refusal names it.
const MODE_MEMBER: &str = "GlobalTableSettingsReplicationMode";

/// The initial throughput an ON-DEMAND resource serves from the moment it exists, which is the
/// floor a `WarmThroughput` named for one is held to (the Developer Guide, "On-demand capacity
/// mode": "newly created on-demand tables can serve up to 4,000 write request units and 12,000
/// read request units").
const INITIAL_READ_UNITS: i64 = 12_000;
const INITIAL_WRITE_UNITS: i64 = 4_000;

/// The documentation link AWS's refusal carries, whole.
const INITIAL_THROUGHPUT_DOC: &str = "https://docs.aws.amazon.com/amazondynamodb/latest/\
                                      developerguide/on-demand-capacity-mode.html\
                                      #on-demand-capacity-mode-initial";

/// The `CreateTable` body of a one-key table, with `extra` merged into it.
fn create_of(name: &str, extra: Value) -> Value {
    let mut body = json!({
        "TableName": name,
        "BillingMode": "PAY_PER_REQUEST",
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
    });
    for (member, value) in extra.as_object().expect("the extra members are a map") {
        body[member] = value.clone();
    }
    body
}

/// What `DescribeTable` reports for the settings-replication mode of `table`, or `Null` where
/// it reports no member at all.
async fn reported_mode(router: &MultiServiceRouter, case: &str, table: &str) -> Value {
    describe_when_active(router, case, table)
        .await
        .get(MODE_MEMBER)
        .cloned()
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn a_regional_table_takes_the_plain_settings_replication_modes_and_refuses_the_rest() {
    let router = emulator();

    // Rows differ along the whole of what the rule generalises over: each value the member
    // takes, and one outside its set. `reported` is what a description carries afterwards.
    let rows: [(&str, &str, bool, Value); 4] = [
        (
            "settings replication enabled",
            "ENABLED",
            true,
            json!("ENABLED"),
        ),
        (
            "settings replication disabled, which is the state of a table nobody configured",
            "DISABLED",
            true,
            Value::Null,
        ),
        (
            "settings replication with replica overrides, on a table with no replica",
            "ENABLED_WITH_OVERRIDES",
            false,
            Value::Null,
        ),
        (
            "a value the member does not take",
            "ON",
            false,
            Value::Null,
        ),
    ];

    for (row, (case, mode, accepted, reported)) in rows.into_iter().enumerate() {
        // The CREATE carries the mode: a created table is a regional table of its own, so the
        // overriding mode has no replica to override anything for.
        let table = format!("Replication{row}");
        let (status, answered) = call(
            &router,
            "CreateTable",
            create_of(&table, json!({MODE_MEMBER: mode})),
        )
        .await;
        if accepted {
            assert_eq!(
                (status, answered["TableDescription"][MODE_MEMBER].clone()),
                (200, reported.clone()),
                "case {case:?} on CreateTable: expected the create to report {reported}, got \
                 {status} with {answered}"
            );
            assert_eq!(
                reported_mode(&router, case, &table).await,
                reported,
                "case {case:?} on CreateTable: a later read reports {reported}"
            );
        } else {
            assert_eq!(
                (status, error_code(&answered)),
                (400, "ValidationException".to_string()),
                "case {case:?} on CreateTable: expected the mode refused, got {status} with \
                 {answered}"
            );
            // Refused, so no table was created at all.
            let (status, absent) = call(&router, "DescribeTable", json!({"TableName": table})).await;
            assert_eq!(
                (status, error_code(&absent)),
                (400, "ResourceNotFoundException".to_string()),
                "case {case:?} on CreateTable: a refused create leaves no table, got {status} \
                 with {absent}"
            );
        }

        // ...and the UPDATE carries it against a table that already exists, held to the same
        // rule, leaving the table's mode exactly as it was where it is refused.
        let updated_table = format!("ReplicationUpdate{row}");
        ok(&router, "CreateTable", create_of(&updated_table, json!({}))).await;
        describe_when_active(&router, case, &updated_table).await;
        let (status, answered) = call(
            &router,
            "UpdateTable",
            json!({"TableName": updated_table, MODE_MEMBER: mode}),
        )
        .await;
        if accepted {
            assert_eq!(
                (status, answered["TableDescription"][MODE_MEMBER].clone()),
                (200, reported.clone()),
                "case {case:?} on UpdateTable: expected the update to report {reported}, got \
                 {status} with {answered}"
            );
        } else {
            assert_eq!(
                (status, error_code(&answered)),
                (400, "ValidationException".to_string()),
                "case {case:?} on UpdateTable: expected the mode refused, got {status} with \
                 {answered}"
            );
        }
        assert_eq!(
            reported_mode(&router, case, &updated_table).await,
            reported,
            "case {case:?} on UpdateTable: a later read reports {reported}"
        );
    }
}

#[tokio::test]
async fn the_overriding_mode_is_refused_for_a_regional_table_in_aws_own_words() {
    let router = emulator();
    ok(&router, "CreateTable", create_of("RegionalOnly", json!({}))).await;
    describe_when_active(&router, "the regional table", "RegionalOnly").await;

    let (status, refused) = call(
        &router,
        "UpdateTable",
        json!({"TableName": "RegionalOnly", MODE_MEMBER: "ENABLED_WITH_OVERRIDES"}),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused), message(&refused)),
        (
            400,
            "ValidationException".to_string(),
            "Value 'ENABLED_WITH_OVERRIDES'  at 'GlobalTableSettingsReplicationMode' failed to \
             satisfy constraint: Only ENABLED and DISABLED settings replication are supported \
             for a Regional Table."
                .to_string()
        ),
        "case the overriding mode on a regional table: expected AWS's own clause, got {status} \
         with {refused}"
    );
    // The refusal left the table as it was: no mode, and no replica either.
    let described = describe_when_active(&router, "the refused table", "RegionalOnly").await;
    assert!(
        described.get(MODE_MEMBER).is_none() && described.get("Replicas").is_none(),
        "case the overriding mode on a regional table: the table keeps no mode and no replica, \
         got {described}"
    );

    // ...and a plain mode on the SAME table applies and is described back.
    let answered = ok(
        &router,
        "UpdateTable",
        json!({"TableName": "RegionalOnly", MODE_MEMBER: "ENABLED"}),
    )
    .await;
    assert_eq!(
        answered["TableDescription"][MODE_MEMBER],
        json!("ENABLED"),
        "case a plain mode after the refusal: the update reports it, got {answered}"
    );
    assert_eq!(
        reported_mode(&router, "the enabled table", "RegionalOnly").await,
        json!("ENABLED"),
        "case a plain mode after the refusal: a later read reports it"
    );
    // ...until an update disables it, which is the state of a table that replicates nothing.
    ok(
        &router,
        "UpdateTable",
        json!({"TableName": "RegionalOnly", MODE_MEMBER: "DISABLED"}),
    )
    .await;
    assert_eq!(
        reported_mode(&router, "the disabled table", "RegionalOnly").await,
        Value::Null,
        "case the mode disabled: a table that replicates no settings reports no member"
    );
}

/// One index declaration: the warm throughput it names and the capacity it carries.
fn index_of(warm: Value, provisioned: Option<Value>) -> Value {
    let mut index = json!({
        "IndexName": "by-region",
        "KeySchema": [{"AttributeName": "region", "KeyType": "HASH"}],
        "Projection": {"ProjectionType": "ALL"},
        "WarmThroughput": warm,
    });
    if let Some(provisioned) = provisioned {
        index["ProvisionedThroughput"] = provisioned;
    }
    index
}

/// The create of a table carrying that index, in `billing_mode`.
fn create_with_index(name: &str, billing_mode: &str, index: Value) -> Value {
    let mut body = json!({
        "TableName": name,
        "BillingMode": billing_mode,
        "KeySchema": [{"AttributeName": "sku", "KeyType": "HASH"}],
        "AttributeDefinitions": [
            {"AttributeName": "sku", "AttributeType": "S"},
            {"AttributeName": "region", "AttributeType": "S"},
        ],
        "GlobalSecondaryIndexes": [index],
    });
    if billing_mode == "PROVISIONED" {
        body["ProvisionedThroughput"] =
            json!({"ReadCapacityUnits": 5, "WriteCapacityUnits": 5});
    }
    body
}

/// One row of the warm-throughput table: the capacity mode the table is in, the pair its index
/// names, the capacity that index carries, and the member a refusal must name (`None` for a
/// create that lands).
struct WarmRow {
    case: &'static str,
    billing_mode: &'static str,
    warm: Value,
    provisioned: Option<Value>,
    refused: Option<&'static str>,
}

#[tokio::test]
async fn an_index_warm_throughput_below_the_on_demand_initial_rate_is_refused() {
    let router = emulator();

    // Rows differ along what the rule generalises over: which member is below the rate, by how
    // much, whether the pair sits AT the rate or above it, and the capacity mode the table is
    // in — a provisioned index keeps its own capacity warm and has no initial on-demand rate to
    // be held to.
    let rows: [WarmRow; 6] = [
        WarmRow {
            case: "one read unit below the initial rate",
            billing_mode: "PAY_PER_REQUEST",
            warm: json!({"ReadUnitsPerSecond": INITIAL_READ_UNITS - 1,
                   "WriteUnitsPerSecond": INITIAL_WRITE_UNITS}),
            provisioned: None,
            refused: Some("ReadUnitsPerSecond"),
        },
        WarmRow {
            case: "one write unit below the initial rate",
            billing_mode: "PAY_PER_REQUEST",
            warm: json!({"ReadUnitsPerSecond": INITIAL_READ_UNITS,
                   "WriteUnitsPerSecond": INITIAL_WRITE_UNITS - 1}),
            provisioned: None,
            refused: Some("WriteUnitsPerSecond"),
        },
        WarmRow {
            case: "far below the initial rate in both dimensions, reported over the first member",
            billing_mode: "PAY_PER_REQUEST",
            warm: json!({"ReadUnitsPerSecond": 1, "WriteUnitsPerSecond": 1}),
            provisioned: None,
            refused: Some("ReadUnitsPerSecond"),
        },
        WarmRow {
            case: "exactly the initial rate",
            billing_mode: "PAY_PER_REQUEST",
            warm: json!({"ReadUnitsPerSecond": INITIAL_READ_UNITS,
                   "WriteUnitsPerSecond": INITIAL_WRITE_UNITS}),
            provisioned: None,
            refused: None,
        },
        WarmRow {
            case: "above the initial rate",
            billing_mode: "PAY_PER_REQUEST",
            warm: json!({"ReadUnitsPerSecond": INITIAL_READ_UNITS * 2,
                   "WriteUnitsPerSecond": INITIAL_WRITE_UNITS * 2}),
            provisioned: None,
            refused: None,
        },
        WarmRow {
            case: "below that rate on a PROVISIONED table, which keeps its own capacity warm",
            billing_mode: "PROVISIONED",
            warm: json!({"ReadUnitsPerSecond": 10, "WriteUnitsPerSecond": 10}),
            provisioned: Some(json!({"ReadCapacityUnits": 2, "WriteCapacityUnits": 2})),
            refused: None,
        },
    ];

    for (
        row,
        WarmRow {
            case,
            billing_mode,
            warm,
            provisioned,
            refused,
        },
    ) in rows.into_iter().enumerate()
    {
        let table = format!("GsiWarm{row}");
        let (status, answered) = call(
            &router,
            "CreateTable",
            create_with_index(&table, billing_mode, index_of(warm.clone(), provisioned)),
        )
        .await;
        let Some(member) = refused else {
            assert_eq!(
                status, 200,
                "case {case:?}: a pair the rule admits is created, got {status} with {answered}"
            );
            let described = describe_when_active(&router, case, &table).await;
            let reported = index_named(&described, "by-region")["WarmThroughput"].clone();
            assert_eq!(
                (
                    reported["ReadUnitsPerSecond"].clone(),
                    reported["WriteUnitsPerSecond"].clone()
                ),
                (
                    warm["ReadUnitsPerSecond"].clone(),
                    warm["WriteUnitsPerSecond"].clone()
                ),
                "case {case:?}: the index keeps the pair it was created with, got {described}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&answered), message(&answered)),
            (
                400,
                "ValidationException".to_string(),
                format!(
                    "One or more parameter values were invalid: Requested {member} for \
                     WarmThroughput for index by-region is lower than initial throughput for \
                     OnDemand. See: {INITIAL_THROUGHPUT_DOC}"
                )
            ),
            "case {case:?}: expected the refusal naming {member} and the index, got {status} \
             with {answered}"
        );
        // Nothing was created: the name is free and the reader answers for a table that is not
        // there.
        let (status, absent) = call(&router, "DescribeTable", json!({"TableName": table})).await;
        assert_eq!(
            (status, error_code(&absent), message(&absent)),
            (
                400,
                "ResourceNotFoundException".to_string(),
                format!("Requested resource not found: Table: {table} not found")
            ),
            "case {case:?}: a refused create leaves no table, got {status} with {absent}"
        );
    }
}
