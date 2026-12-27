// SPDX-License-Identifier: CC0-1.0

//! A table whose objects are files of the columnar Apache ORC format, read through a query.
//!
//! THE RULE UNDER TEST: a Data Catalog table says how the objects at its location are written
//! (`StorageDescriptor$SerdeInfo` and `StorageDescriptor$InputFormat`), and a table whose
//! descriptor names a COLUMNAR format holds files of that format, not lines of text — so a
//! read of one decodes the records the format's own reader decodes out of it, each record's
//! values taken BY NAME against the table's columns, with a column the file carries no value
//! for reading as NULL. That holds for the ORC format exactly as it does for Parquet: the one
//! this emulator also WRITES, in a Firehose destination whose data format conversion names an
//! `OrcSerDe` serializer.
//!
//! The rows differ along what the rule generalises over: the TYPE of each column (text, each
//! integer width, the two approximate numbers, a boolean, a calendar date and an instant), the
//! presence of a value (a record holding a null in every column but one), and a column the
//! table declares that the file does not carry.
//!
//! Athena, Glue and Amazon S3 are mounted on ONE shared engine, the way the router mounts
//! every service: the object is written through Amazon S3's own wire, the table is registered
//! through Glue's, and the rows are read through Athena's.

use std::sync::Arc;

use orc_arrow::array::{
    ArrayRef, BooleanArray, Date32Array, Float32Array, Float64Array, Int8Array, Int16Array,
    Int32Array, Int64Array, RecordBatch, StringArray, TimestampMillisecondArray,
};
use orc_arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use orc_rust::ArrowWriterBuilder;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, settled, start};

/// The bucket the object below is written into, which is also where the query writes its
/// results.
const BUCKET: &str = "athena-orc-objects";

/// The database the table is registered in.
const DATABASE: &str = "orc_scan_db";

/// The table whose location holds the ORC object.
const TABLE: &str = "readings";

/// Where the queries write their results.
const OUTPUT_LOCATION: &str = "s3://athena-orc-objects/results/";

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The columns the table declares, as `(Name, Type)` with Hive's own data type names — the
/// types a Glue column's `Type` carries. The last one is declared but written by no column of
/// the file.
const COLUMNS: &[(&str, &str)] = &[
    ("id", "string"),
    ("flag", "boolean"),
    ("tiny", "tinyint"),
    ("small", "smallint"),
    ("whole", "int"),
    ("big", "bigint"),
    ("single", "float"),
    ("wide", "double"),
    ("day", "date"),
    ("seen", "timestamp"),
    ("absent", "string"),
];

/// Athena, Glue and Amazon S3 on ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// One path-style write to the emulator's Amazon S3 front door; a bare bucket name creates
/// the bucket.
async fn s3_put(router: &MultiServiceRouter, path: &str, body: Vec<u8>) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert!(
        response.status().is_success(),
        "setup: writing s3:/{path} must succeed, got {}",
        response.status()
    );
}

/// One Glue call that must answer 200.
async fn glue_ok(router: &MultiServiceRouter, operation: &str, body: serde_json::Value) {
    let request = crate::harness::aws_json_request("glue", "AWSGlue", operation, &body);
    let response = router.dispatch(request).await;
    assert!(
        response.status().is_success(),
        "setup: Glue {operation} must succeed, got {} with {:?}",
        response.status(),
        String::from_utf8_lossy(response.body())
    );
}

/// The ORC object the table's location holds: one batch of three records over the columns
/// above, written by the maintained implementation of the format.
fn orc_object() -> Vec<u8> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Utf8, true),
        Field::new("flag", DataType::Boolean, true),
        Field::new("tiny", DataType::Int8, true),
        Field::new("small", DataType::Int16, true),
        Field::new("whole", DataType::Int32, true),
        Field::new("big", DataType::Int64, true),
        Field::new("single", DataType::Float32, true),
        Field::new("wide", DataType::Float64, true),
        Field::new("day", DataType::Date32, true),
        Field::new(
            "seen",
            DataType::Timestamp(TimeUnit::Millisecond, None),
            true,
        ),
    ]));
    let columns: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(vec![
            Some("first"),
            Some("second"),
            Some("sparse"),
        ])),
        Arc::new(BooleanArray::from(vec![Some(true), Some(false), None])),
        Arc::new(Int8Array::from(vec![Some(127), Some(-128), None])),
        Arc::new(Int16Array::from(vec![Some(32767), Some(-32768), None])),
        Arc::new(Int32Array::from(vec![
            Some(2_147_483_647),
            Some(-2_147_483_648),
            None,
        ])),
        Arc::new(Int64Array::from(vec![Some(9_007_199_254_740_991), Some(-1), None])),
        Arc::new(Float32Array::from(vec![Some(1.5), Some(-0.5), None])),
        Arc::new(Float64Array::from(vec![Some(2.25), Some(-0.25), None])),
        // Days from the epoch: the day after it, the day before it, and no day at all.
        Arc::new(Date32Array::from(vec![Some(19_724), Some(-1), None])),
        Arc::new(TimestampMillisecondArray::from(vec![
            Some(1_704_164_645_123),
            Some(0),
            None,
        ])),
    ];
    let batch = RecordBatch::try_new(Arc::clone(&schema), columns).expect("the batch builds");
    // The writer takes the sink BY VALUE and does not hand it back when it closes the file, so
    // the bytes are written into a buffer of this test's own: an ORC file in memory.
    let mut held = Vec::new();
    {
        let mut writer = ArrowWriterBuilder::new(&mut held, schema)
            .try_build()
            .expect("the ORC writer builds");
        writer.write(&batch).expect("the batch is written");
        writer.close().expect("the file is closed");
    }
    held
}

/// RULE: the rows a query over an ORC-stored table reads are the records the format's own
/// reader decoded out of the object, each value under the column that names it.
#[tokio::test]
async fn an_orc_stored_table_reads_the_records_of_its_objects() {
    let router = emulator();
    s3_put(&router, &format!("/{BUCKET}"), Vec::new()).await;
    s3_put(&router, &format!("/{BUCKET}/readings/part-0.orc"), orc_object()).await;

    glue_ok(
        &router,
        "CreateDatabase",
        json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    let declared: Vec<serde_json::Value> = COLUMNS
        .iter()
        .map(|(name, declared)| json!({ "Name": name, "Type": declared }))
        .collect();
    glue_ok(
        &router,
        "CreateTable",
        json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": TABLE,
                "StorageDescriptor": {
                    "Columns": declared,
                    "Location": format!("s3://{BUCKET}/readings/"),
                    "InputFormat": "org.apache.hadoop.hive.ql.io.orc.OrcInputFormat",
                    "OutputFormat": "org.apache.hadoop.hive.ql.io.orc.OrcOutputFormat",
                    "SerdeInfo": {
                        "SerializationLibrary":
                            "org.apache.hadoop.hive.ql.io.orc.OrcSerde",
                    },
                },
            },
        }),
    )
    .await;

    let id = start(
        &router,
        &json!({
            "QueryString": format!(
                "SELECT id, flag, tiny, small, whole, big, single, wide, day, seen, absent \
                 FROM \"{DATABASE}\".\"{TABLE}\" ORDER BY id"
            ),
            "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
        }),
    )
    .await;
    let execution = settled(&router, &id).await;
    assert_eq!(
        execution["Status"]["State"].as_str(),
        Some("SUCCEEDED"),
        "the read of the ORC-stored table must succeed, got {execution}"
    );

    let (status, body) = call(&router, "GetQueryResults", &json!({ "QueryExecutionId": id })).await;
    assert_eq!(status, 200, "GetQueryResults must answer 200, got {body}");
    let rows: Vec<Vec<Option<String>>> = body["ResultSet"]["Rows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .skip(1)
        .map(|row| {
            row["Data"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|datum| datum["VarCharValue"].as_str().map(str::to_string))
                .collect()
        })
        .collect();

    // (case, the row the record must read as). A column the file carries no value for, and
    // one the table declares that the file does not carry at all, both read as NULL.
    let expected: Vec<(&str, Vec<Option<&str>>)> = vec![
        (
            "the record whose every column carries a value",
            vec![
                Some("first"),
                Some("true"),
                Some("127"),
                Some("32767"),
                Some("2147483647"),
                Some("9007199254740991"),
                Some("1.5"),
                Some("2.25"),
                Some("2024-01-02"),
                Some("2024-01-02 03:04:05.123"),
                None,
            ],
        ),
        (
            "the record carrying the other end of each range",
            vec![
                Some("second"),
                Some("false"),
                Some("-128"),
                Some("-32768"),
                Some("-2147483648"),
                Some("-1"),
                Some("-0.5"),
                Some("-0.25"),
                Some("1969-12-31"),
                Some("1970-01-01 00:00:00.000"),
                None,
            ],
        ),
        (
            "the record holding a null in every column but its id",
            vec![
                Some("sparse"),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            ],
        ),
    ];
    assert_eq!(
        rows.len(),
        expected.len(),
        "expected one row per record of the object, got {rows:?}"
    );
    for (held, (case, want)) in rows.iter().zip(&expected) {
        let want: Vec<Option<String>> = want
            .iter()
            .map(|value| value.map(str::to_string))
            .collect();
        assert_eq!(
            held, &want,
            "case {case:?}: expected {want:?}, got {held:?}"
        );
    }
}
