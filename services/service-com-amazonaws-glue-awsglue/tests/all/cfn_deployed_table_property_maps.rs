// SPDX-License-Identifier: CC0-1.0

//! What a CloudFormation-deployed `AWS::Glue::Table` carries in the Data Catalog that a table
//! written through AWS Glue's OWN API does not: the key-value property maps of the definition.
//!
//! The rule under test: the Data Catalog serves a table definition as it was WRITTEN — a
//! `Parameters` map on the table, on its storage descriptor or on that descriptor's SerDe is
//! reported where the write supplied it and absent where it did not — and CloudFormation
//! resolves a declared `AWS::Glue::Table` into a WHOLE `TableInput`, stating those maps (empty
//! where the declaration states no property) when it submits the create. So a client that reads
//! a stack-deployed table back through `GetTable` finds all three present, while the same
//! definition submitted through `CreateTable` carries only what the caller sent.
//!
//! Sources: `Table$Parameters` "these key-value pairs define properties associated with the
//! table", `StorageDescriptor$Parameters` "the user-supplied properties in key-value form" and
//! `SerDeInfo$Parameters` — none of the three `@required` or `@default`
//! (`smithy_query(query="shape",shape="Table,StorageDescriptor,SerDeInfo")`).
//!
//! The rows differ along what the declaration states: nothing at all beyond the storage it
//! locates, a serde named but no properties anywhere, and properties declared at every level
//! (the control, where the deployment adds nothing and drops nothing).
//!
//! Both writers of the catalog are mounted on ONE engine here — CloudFormation provisioning the
//! table and a client calling AWS Glue directly — through the same two-service emulator the
//! sibling retention suite stands up ([`crate::cloudformation_retained_glue_table_outlives_its_replacement`]),
//! whose request helpers and stack clock this suite reuses rather than copying: the router's own
//! test target links every service crate, so a suite the services of this crate's closure can
//! state end to end belongs here.
//!
//! The stack's own clock is driven THROUGH THE STORE rather than waited for, so nothing here
//! races the host.

use serde_json::{json, Value};

use crate::cloudformation_retained_glue_table_outlives_its_replacement::{
    cloudformation, emulator, glue, member, settled_status,
};

/// The status a stack that provisioned everything it declares settles on.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The logical ids every row's template uses.
const DATABASE_LOGICAL_ID: &str = "PropertyMapDatabase";
const TABLE_LOGICAL_ID: &str = "PropertyMapTable";

/// One row: what the declaration states, and what the deployed table must then report for the
/// three property maps.
struct Row {
    case: &'static str,
    /// The `TableInput` the template declares, under the table's own name.
    declared: Value,
    /// `Table.Parameters`, `StorageDescriptor.Parameters` and `SerdeInfo.Parameters` as the read
    /// must report them for the DEPLOYED table.
    deployed: [Value; 3],
}

/// The rows of the table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a declaration stating no property anywhere",
            declared: json!({
                "TableType": "EXTERNAL_TABLE",
                "StorageDescriptor": {
                    "Location": "s3://sim2real-lake/deployed/",
                    "Columns": [ { "Name": "id", "Type": "bigint" } ],
                    "SerdeInfo": {
                        "SerializationLibrary":
                            "org.apache.hadoop.hive.serde2.lazy.LazySimpleSerDe"
                    }
                }
            }),
            deployed: [json!({}), json!({}), json!({})],
        },
        Row {
            case: "a declaration whose serde states only its name",
            declared: json!({
                "TableType": "EXTERNAL_TABLE",
                "StorageDescriptor": {
                    "Location": "s3://sim2real-lake/deployed-serde/",
                    "SerdeInfo": { "Name": "csv" }
                }
            }),
            deployed: [json!({}), json!({}), json!({})],
        },
        Row {
            // The control: a declaration that states properties everywhere, where the deployment
            // neither adds nor drops one.
            case: "a declaration stating properties at every level",
            declared: json!({
                "TableType": "EXTERNAL_TABLE",
                "Parameters": { "classification": "csv" },
                "StorageDescriptor": {
                    "Location": "s3://sim2real-lake/deployed-full/",
                    "Parameters": { "skip.header.line.count": "1" },
                    "SerdeInfo": { "Parameters": { "field.delim": "," } }
                }
            }),
            deployed: [
                json!({ "classification": "csv" }),
                json!({ "skip.header.line.count": "1" }),
                json!({ "field.delim": "," }),
            ],
        },
    ]
}

/// The template one row deploys: the database that holds the table, and the table itself.
fn template(database: &str, table: &str, declared: &Value) -> String {
    let mut input = declared.clone();
    input["Name"] = json!(table);
    json!({
        "Description": "a Glue table whose property maps the deployment states",
        "Resources": {
            DATABASE_LOGICAL_ID: {
                "Type": "AWS::Glue::Database",
                "Properties": { "DatabaseInput": { "Name": database } }
            },
            TABLE_LOGICAL_ID: {
                "Type": "AWS::Glue::Table",
                "Properties": {
                    "DatabaseName": { "Ref": DATABASE_LOGICAL_ID },
                    "TableInput": input
                }
            }
        }
    })
    .to_string()
}

/// The three property maps of one reported table, as `Option` so an ABSENT member is told apart
/// from an empty one.
fn property_maps(table: &Value) -> [Option<Value>; 3] {
    [
        table.get("Parameters").cloned(),
        table.pointer("/StorageDescriptor/Parameters").cloned(),
        table
            .pointer("/StorageDescriptor/SerdeInfo/Parameters")
            .cloned(),
    ]
}

/// The map of `declared` each slot of [`property_maps`] stands for, so the client-written half
/// is compared against the declaration itself.
fn declared_map(declared: &Value, slot: usize) -> Option<Value> {
    match slot {
        0 => declared.get("Parameters").cloned(),
        1 => declared.pointer("/StorageDescriptor/Parameters").cloned(),
        _ => declared
            .pointer("/StorageDescriptor/SerdeInfo/Parameters")
            .cloned(),
    }
}

/// The member each slot of [`property_maps`] is, for an assertion that names it.
const MAP_NAMES: [&str; 3] = [
    "Table.Parameters",
    "StorageDescriptor.Parameters",
    "StorageDescriptor.SerdeInfo.Parameters",
];

/// What `GetTable` reports for one table, which must be answered.
async fn read_table(case: &str, router: &smithy_server_runtime::MultiServiceRouter, database: &str, name: &str) -> Value {
    let (status, read) = glue(
        router,
        "GetTable",
        &json!({ "DatabaseName": database, "Name": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetTable({name}) must answer 200, got {status} with {read}"
    );
    read["Table"].clone()
}

/// A stack-deployed table carries the property maps its deployment stated, while the SAME
/// definition submitted through AWS Glue's own `CreateTable` carries only what the caller sent.
#[tokio::test]
async fn a_deployed_table_states_its_property_maps_and_a_client_written_one_does_not() {
    let (router, engine) = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let stack_name = format!("glue-table-property-maps-{index}");
        let database = format!("prop_map_db_{index}");
        let table = format!("prop_map_table_{index}");
        let body = template(&database, &table, &row.declared);

        let (status, answer) = cloudformation(
            &router,
            "CreateStack",
            &[member("StackName", &stack_name), member("TemplateBody", &body)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} with {answer}"
        );
        assert_eq!(
            settled_status(case, &router, &engine, &stack_name).await,
            CREATE_COMPLETE,
            "case {case:?}: the stack must provision everything it declares"
        );

        let deployed = property_maps(&read_table(case, &router, &database, &table).await);
        for (slot, name) in MAP_NAMES.iter().enumerate() {
            assert_eq!(
                deployed[slot].as_ref(),
                Some(&row.deployed[slot]),
                "case {case:?}: the deployed table must report {name} {}, got {:?}",
                row.deployed[slot],
                deployed[slot]
            );
        }

        // The same definition, written through AWS Glue's own API in the same catalog: the maps
        // the client did not send are the ones the read withholds.
        let client_table = format!("{table}_client");
        let mut input = row.declared.clone();
        input["Name"] = json!(client_table);
        let (status, answer) = glue(
            &router,
            "CreateTable",
            &json!({ "DatabaseName": database, "TableInput": input }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateTable must answer 200, got {status} with {answer}"
        );
        let written = property_maps(&read_table(case, &router, &database, &client_table).await);
        for (slot, name) in MAP_NAMES.iter().enumerate() {
            let declared = declared_map(&row.declared, slot);
            assert_eq!(
                written[slot], declared,
                "case {case:?}: a client-written table must report {name} exactly as the write \
                 supplied it ({declared:?}), got {:?}",
                written[slot]
            );
        }
    }
}
