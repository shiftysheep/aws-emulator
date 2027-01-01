// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the options the SPARK compute environment's own configuration publishes
//! for a relational source.
//!
//! The rule under test: a compute environment's configuration publishes the options THAT
//! environment's driver takes, and the Spark driver of a relational source runs the statement a
//! read is addressed by — so the catalog publishes the QUERY option as due of the read it is
//! scoped to, whether the option is the one every connector reached that way publishes or the
//! one a connector's own row records for that environment, while the TABLE a job names instead
//! stays optional. Every option that environment's driver names is presented at the position
//! the catalog lists it at.
//!
//! The rows differ along what the rule generalises over: which connector is read (a relational
//! engine the catalog records no Spark options of its own for, and a warehouse whose own row
//! records that environment's option set), and which option is read (the statement a read runs
//! and the table it names instead).
//!
//! The members read are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="ComputeEnvironmentConfiguration,Property")`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok};

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// The option the Spark environment's own configuration publishes under `option`, which must be
/// published at all.
fn spark_option<'a>(read: &'a Value, option: &str, case: &str) -> &'a Value {
    read["ComputeEnvironmentConfigurations"]["SPARK"]["ConnectionOptions"]
        .get(option)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the Spark configuration must publish {option}, got {}",
                read["ComputeEnvironmentConfigurations"]["SPARK"]
            )
        })
}

/// The statement a Spark read of a relational source is addressed by is published as due of
/// that read, and the TABLE a job addresses instead is published as the catalog records it —
/// due of the job, under the catalog's own label and in the template its value is written in —
/// for a connector whose options are the ones every source reached that way publishes and for
/// one whose own row records that environment's option set alike.
#[tokio::test]
async fn the_spark_read_of_a_relational_source_requires_the_statement_it_runs() {
    let router = emulator();

    for (case, connection_type) in [
        (
            "an engine the catalog records no Spark options of its own for",
            "DB2",
        ),
        (
            "a warehouse whose own row records that environment's options",
            "VERTICA",
        ),
    ] {
        let read = describe(&router, connection_type).await;
        let query = spark_option(&read, "query", case);
        assert_eq!(
            query.get("Required").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: the statement the read runs is due of it, got {query}"
        );
        assert_eq!(
            query.get("DataOperationScopes").and_then(Value::as_array),
            Some(&vec![json!("READ")]),
            "case {case:?}: it applies to the read alone, got {query}"
        );
        assert!(
            query.get("Order").and_then(Value::as_i64).is_some(),
            "case {case:?}: an option that environment's driver names is presented at a \
             position of its own, got {query}"
        );

        // RECORDED: the TABLE such a driver reads or writes is published as due of the job and
        // written in the template the catalog publishes for it, which is what a client composes
        // the value from.
        let table = spark_option(&read, "dbtable", case);
        assert_eq!(
            table.get("Required").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: the table the driver addresses is due of the job, got {table}"
        );
        assert_eq!(
            table.get("Format").and_then(Value::as_str),
            Some("${schema}.${table}"),
            "case {case:?}: it is written in the template the catalog publishes, got {table}"
        );
        assert_eq!(
            table.get("DisplayName").and_then(Value::as_str),
            Some("Table"),
            "case {case:?}: published under the label the catalog records, got {table}"
        );
    }
}
