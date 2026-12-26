// SPDX-License-Identifier: CC0-1.0

//! How an OPEN-TABLE-FORMAT write of the Data Catalog words the two refusals it raises about
//! the table itself, driven over the wire with Glue and Amazon S3 mounted on one shared engine.
//!
//! The rules under test:
//!
//! * An Iceberg write whose METADATA FILE the object store cannot take is refused with the fixed
//!   sentence naming that write, followed by the object store's OWN answer quoted as that store
//!   worded it — its sentence and the diagnostic clause naming the store, the status it raised
//!   the miss with and its error code — and nothing of the object the write addressed.
//! * An Iceberg write addressing a table that is NOT an Iceberg table is refused naming the
//!   table the request addressed and the FORMAT the stored table declares, before any metadata
//!   filepath is looked up; a table that DOES declare the Iceberg format and carries no filepath
//!   keeps the refusal that states exactly that.
//!
//! Each suite is a TABLE whose rows differ along what the rules generalise over: what the
//! location names, and what format the addressed table declares.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_classification::without_diagnostic;
use crate::wire::{call, error_code, error_message, ok, s3_client};

/// The database every table here is created in.
const DATABASE: &str = "iceberg_wording_db";

/// The bucket the object store HOLDS, which a served create is located in.
const BUCKET: &str = "iceberg-wording-bucket";

/// The component the object store's own diagnostic clause names, the status it raises a missing
/// bucket with, and the code it raises it under.
const OBJECT_STORE: &str = "Amazon S3";
const NOT_FOUND: u16 = 404;
const NO_SUCH_BUCKET: &str = "NoSuchBucket";

/// The component this service's own clause names, the status a refused request is validated
/// with, and the code it is refused under.
const GLUE: &str = "glue";
const VALIDATION: u16 = 400;
const INVALID_INPUT: &str = "InvalidInputException";

/// An emulator with Glue AND Amazon S3 mounted on one shared engine: an Iceberg table's metadata
/// file is an object of the one store this emulator holds, so the store has to be there for a
/// create to reach anything.
fn emulator_with_s3() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// Stand the database and the one bucket the object store holds up.
async fn catalog_and_bucket() -> MultiServiceRouter {
    let router = emulator_with_s3();
    s3_client(&router)
        .create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the bucket {BUCKET} must be created: {error:?}"));
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    router
}

/// RULE: an Iceberg create whose first metadata file the object store cannot take is refused
/// with the fixed sentence naming that write and the store's own answer quoted after it.
#[tokio::test]
async fn a_metadata_write_the_object_store_cannot_take_quotes_that_store() {
    let router = catalog_and_bucket().await;

    // (case, the table's name, the location its create names, whether the store ANSWERS that it
    // holds no such bucket)
    let rows: &[(&str, &str, String, bool)] = &[
        (
            "a bucket nothing has created",
            "in_a_missing_bucket",
            "s3://iceberg-wording-missing/iceberg/absent".to_string(),
            true,
        ),
        (
            "another bucket nothing has created, at the bucket's root",
            "at_a_missing_root",
            "s3://iceberg-wording-also-missing/table".to_string(),
            true,
        ),
        (
            "a bucket whose name merely EXTENDS one the store holds",
            "under_a_longer_name",
            format!("s3://{BUCKET}-extended/iceberg/absent"),
            true,
        ),
        (
            "a location that names no Amazon S3 bucket at all",
            "at_no_bucket",
            "/tmp/iceberg/local".to_string(),
            false,
        ),
    ];
    for (case, table, location, answered_by_the_store) in rows {
        let (status, refused) = call(
            &router,
            "CreateTable",
            &json!({
                "DatabaseName": DATABASE,
                "TableInput": {
                    "Name": table,
                    "TableType": "EXTERNAL_TABLE",
                    "StorageDescriptor": {
                        "Columns": [{ "Name": "id", "Type": "string" }],
                        "Location": location,
                    },
                },
                "OpenTableFormatInput": {
                    "IcebergInput": { "MetadataOperation": "CREATE", "Version": "2" }
                },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the create must be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            INVALID_INPUT,
            "case {case:?}: expected {INVALID_INPUT}, got {refused}"
        );
        let message = error_message(&refused);
        if *answered_by_the_store {
            // The store ANSWERED that it holds no such bucket, so its sentence and its own
            // diagnostic clause are what the refusal quotes.
            assert_eq!(
                without_diagnostic(case, &message, OBJECT_STORE, NOT_FOUND, NO_SUCH_BUCKET),
                "Exception occurred while writing metadata file to S3: The specified bucket does \
                 not exist",
                "case {case:?}: unexpected refusal wording, got {refused}"
            );
        } else {
            // Nothing was asked of the store: the location names no bucket to ask about, so the
            // refusal is the fixed sentence alone.
            assert_eq!(
                message, "Exception occurred while writing metadata file to S3",
                "case {case:?}: unexpected refusal wording, got {refused}"
            );
        }
        // Neither the bucket, the table nor the metadata key appears in the sentence: the
        // refusal is the store's answer rather than a sentence composed about the address.
        for part in [table.to_string(), location.clone(), "metadata.json".to_string()] {
            assert!(
                !message.contains(&part),
                "case {case:?}: the refusal restates no part of the address, got {part:?} in \
                 {message:?}"
            );
        }
    }
}

/// One row of the addressed-table table: the parameters the stored table carries, and the
/// refusal an Iceberg schema update of it must answer with.
struct Addressed {
    case: &'static str,
    table: &'static str,
    /// `TableInput$Parameters` the table is created with, or `None` to create it with none at
    /// all.
    parameters: Option<Value>,
    /// The sentence the refusal states, in front of whatever clause it carries.
    sentence: String,
    /// The diagnostic clause the refusal carries, as `(component, status, code)` — `None` for a
    /// refusal stated without one.
    clause: Option<(&'static str, u16, &'static str)>,
}

/// The addressed-table rows: a table in no open table format at all, one in each of two OTHER
/// formats, one that carries a metadata filepath while declaring no format, and one that
/// declares the Iceberg format while carrying no filepath.
fn addressed_tables() -> Vec<Addressed> {
    let not_an_iceberg_table = |table: &str, declared: &str| {
        format!("Input table is not an iceberg table: {table} (type={declared})")
    };
    vec![
        Addressed {
            case: "a Hive table that declares no parameters at all",
            table: "hive_without_parameters",
            parameters: None,
            sentence: not_an_iceberg_table("hive_without_parameters", "null"),
            clause: None,
        },
        Addressed {
            case: "a Hive table whose parameters are empty",
            table: "hive_with_empty_parameters",
            parameters: Some(json!({})),
            sentence: not_an_iceberg_table("hive_with_empty_parameters", "null"),
            clause: None,
        },
        Addressed {
            case: "a table declaring another open table format",
            table: "delta_table",
            parameters: Some(json!({ "table_type": "DELTA" })),
            sentence: not_an_iceberg_table("delta_table", "DELTA"),
            clause: None,
        },
        Addressed {
            case: "a table declaring a third open table format",
            table: "hudi_table",
            parameters: Some(json!({ "table_type": "HUDI" })),
            sentence: not_an_iceberg_table("hudi_table", "HUDI"),
            clause: None,
        },
        Addressed {
            case: "a table carrying a metadata filepath while declaring no format",
            table: "filepath_without_format",
            parameters: Some(json!({
                "metadata_location":
                    format!("s3://{BUCKET}/iceberg/filepath_without_format/metadata/0.json"),
            })),
            sentence: not_an_iceberg_table("filepath_without_format", "null"),
            clause: None,
        },
        Addressed {
            case: "a table declaring the Iceberg format with no metadata filepath",
            table: "iceberg_without_filepath",
            parameters: Some(json!({ "table_type": "ICEBERG" })),
            sentence: "Glue table metadata filepath is null".to_string(),
            clause: Some((GLUE, VALIDATION, INVALID_INPUT)),
        },
    ]
}

/// RULE: an Iceberg schema update of a table that is not an Iceberg table is refused naming that
/// table and the format it declares, and a table that declares the format while carrying no
/// metadata filepath keeps the refusal stating exactly that.
#[tokio::test]
async fn an_iceberg_update_of_a_table_in_another_format_names_the_table_and_its_format() {
    let router = catalog_and_bucket().await;

    for row in addressed_tables() {
        let case = row.case;
        let location = format!("s3://{BUCKET}/iceberg/{}", row.table);
        let mut definition = json!({
            "Name": row.table,
            "TableType": "EXTERNAL_TABLE",
            "StorageDescriptor": {
                "Columns": [{ "Name": "id", "Type": "string" }],
                "Location": location,
            },
        });
        if let Some(parameters) = row.parameters.clone() {
            definition["Parameters"] = parameters;
        }
        ok(
            &router,
            "CreateTable",
            &json!({ "DatabaseName": DATABASE, "TableInput": definition }),
        )
        .await;

        let (status, refused) = call(
            &router,
            "UpdateTable",
            &json!({
                "DatabaseName": DATABASE,
                "Name": row.table,
                "UpdateOpenTableFormatInput": {
                    "UpdateIcebergInput": {
                        "UpdateIcebergTableInput": {
                            "Updates": [{
                                "Action": "add-schema",
                                "Location": location,
                                "Schema": {
                                    "Type": "struct",
                                    "SchemaId": 0,
                                    "Fields": [
                                        { "Id": 1, "Name": "id", "Type": "string",
                                          "Required": false },
                                        { "Id": 2, "Name": "amount", "Type": "long",
                                          "Required": false },
                                    ],
                                },
                            }],
                        }
                    }
                },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the update must be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            INVALID_INPUT,
            "case {case:?}: expected {INVALID_INPUT}, got {refused}"
        );
        let message = error_message(&refused);
        let stated = match row.clause {
            Some((component, status, code)) => {
                without_diagnostic(case, &message, component, status, code)
            }
            None => message.clone(),
        };
        assert_eq!(
            stated, row.sentence,
            "case {case:?}: unexpected refusal wording, got {refused}"
        );
    }
}
