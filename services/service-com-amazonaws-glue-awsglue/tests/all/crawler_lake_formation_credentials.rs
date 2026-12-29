// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a crawler that reads its data with LAKE FORMATION's credentials: the
//! grant such a crawler has to hold to be written at all, and what its crawl then reads.
//!
//! The rules under test:
//!
//! 1. **`LakeFormationConfiguration$UseLakeFormationCredentials` "specifies whether to use Lake
//!    Formation credentials for the crawler instead of the IAM role credentials", and Lake
//!    Formation vends those credentials for a registered location to a principal it grants
//!    `DATA_LOCATION_ACCESS` on that location — so a crawler written to use them is refused with
//!    `InvalidInputException`, and nothing stored, while Lake Formation grants its `Role` no such
//!    access over an Amazon S3 location the crawler targets. A grant covers the data UNDER the
//!    location it names, so one on the bucket or on a parent folder admits the target and one on
//!    a sibling or a deeper folder does not.** Sources: `LakeFormationConfiguration`, the
//!    `DATA_LOCATION_ACCESS` value of Lake Formation's `Permission` enum, and
//!    `Resource$DataLocation` ("the location of an Amazon S3 path where permissions are granted
//!    or revoked").
//!
//! 2. **That grant is then what authorizes the crawl's reads: the crawl of such a crawler reads
//!    the objects behind its target and registers the dataset it found as a table — named the
//!    crawler's `TablePrefix` followed by the dataset — even where the role's OWN identity
//!    policies do not admit the object read, because those credentials are not the ones the read
//!    is made with. An otherwise identical crawler that reads as its role is decided by those
//!    policies and registers nothing.** Sources: the same members, beside `CreateCrawler$Role`
//!    ("the IAM role ... used by the new crawler to access customer resources") and
//!    `Crawler$TablePrefix` ("the prefix added to the names of tables that are created").
//!
//! Glue, Amazon S3, IAM and Lake Formation are mounted on ONE shared engine and driven over the
//! wire, so the grant the decision reads is the one Lake Formation's own `GrantPermissions`
//! wrote and the data the crawl classifies is what Amazon S3's own `PutObject` stored. The due
//! instant the owed finish falls at is moved THROUGH THE STORE
//! ([`crate::crawler_runs::set_due_instant`]), so nothing here waits on the wall clock.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state::{
    name_key, ComAmazonawsIamAwsidentitymanagementv20100508State as IamState, InlinePolicy,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::crawler_role_trust::{glue_trust, seed_role};
use crate::crawler_runs::{already_past, set_due_instant};
use crate::lake_formation_database_reads::lake_formation_ok;
use crate::wire::{call, error_code, error_message, ok, s3_client, table_names};

/// The role every crawler here runs as.
const ROLE_NAME: &str = "lf-crawl";

/// The database every crawl here writes its output into.
const DATABASE: &str = "lf_crawled";

/// The folder the crawl walks, which is the dataset's own name: a dataset is named after the
/// last folder level of the include path.
const DATASET: &str = "rows";

/// The object the dataset's schema is read from, and the bytes it holds.
const OBJECT_BODY: &str = "id,name\n1,alpha\n2,beta\n";

/// An emulator with Glue, Amazon S3, IAM and Lake Formation over ONE shared engine, plus that
/// engine so a test can make an owed crawl finish due.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lakeformation_awslakeformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

/// Record `document` as an inline policy of the crawl role — the record `PutRolePolicy` writes.
fn put_role_policy(engine: &Arc<engine::InMemoryEngine>, document: &str) {
    let state = engine.state::<IamState>();
    let mut store = state.lock();
    store
        .role_inline_policies
        .entry(name_key(ROLE_NAME))
        .or_default()
        .insert(
            name_key("crawl-read"),
            InlinePolicy {
                policy_name: "crawl-read".to_string(),
                policy_document: document.to_string(),
            },
        );
}

/// The document the crawl role carries: it may LIST the bucket and may not READ an object out
/// of it, which is what makes "who vended the credentials" the only thing that can decide the
/// crawl's object read.
fn listing_only(bucket: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["s3:ListBucket"],
            "Resource": format!("arn:aws:s3:::{bucket}"),
        }],
    })
    .to_string()
}

/// Stand up the shared engine: the crawl role (with the document above), the output database,
/// and `bucket` holding one object under [`DATASET`].
async fn given_a_crawl_target(case: &str, bucket: &str) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, String) {
    let (router, engine) = emulator();
    let role_arn = seed_role(&engine, ROLE_NAME, Some(glue_trust()));
    put_role_policy(&engine, &listing_only(bucket));

    let (status, body) = call(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: creating the database must answer 200, got {status} with {body}"
    );

    let client = s3_client(&router);
    client
        .create_bucket()
        .bucket(bucket)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the bucket must be created, got {error:?}"));
    client
        .put_object()
        .bucket(bucket)
        .key(format!("{DATASET}/people.csv"))
        .body(aws_sdk_s3::primitives::ByteStream::from(
            OBJECT_BODY.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the object must be stored, got {error:?}"));
    (router, engine, role_arn)
}

/// Grant `DATA_LOCATION_ACCESS` on `location` to the crawl role, through Lake Formation's own
/// API.
async fn grant_data_location(
    router: &MultiServiceRouter,
    case: &str,
    role_arn: &str,
    location: &str,
) {
    lake_formation_ok(
        router,
        case,
        "GrantPermissions",
        &json!({
            "Principal": { "DataLakePrincipalIdentifier": role_arn },
            "Resource": { "DataLocation": { "ResourceArn": location } },
            "Permissions": ["DATA_LOCATION_ACCESS"],
        }),
    )
    .await;
}

/// A `CreateCrawler` body over the `DATASET` folder of `bucket`, with `prefix` as its
/// `TablePrefix` and `lake_formation` deciding whether it reads with Lake Formation's
/// credentials.
fn crawler_body(name: &str, role_arn: &str, bucket: &str, prefix: &str, lake_formation: bool) -> Value {
    let mut body = json!({
        "Name": name,
        "Role": role_arn,
        "DatabaseName": DATABASE,
        "TablePrefix": prefix,
        "Targets": { "S3Targets": [{ "Path": format!("s3://{bucket}/{DATASET}/") }] },
    });
    if lake_formation {
        body["LakeFormationConfiguration"] = json!({ "UseLakeFormationCredentials": true });
    }
    body
}

/// What a row grants before it writes its crawler.
enum Granted {
    /// Nothing at all.
    Nothing,
    /// `DATA_LOCATION_ACCESS` on the location the closure names for the row's bucket.
    Location(fn(&str) -> String),
}

#[tokio::test]
async fn a_crawler_reading_with_lake_formation_credentials_needs_the_data_location_grant() {
    // The rows differ along what the rule generalises over: whether the crawler asks for those
    // credentials at all, and WHERE the grant it holds sits relative to the location it targets
    // — nothing, another bucket, a sibling folder, a folder below the target, the target
    // itself, a parent folder of it, and the bucket as a whole.
    let cases: Vec<(&str, &str, bool, Granted, bool)> = vec![
        (
            "no grant at all",
            "lf-crawl-none",
            true,
            Granted::Nothing,
            false,
        ),
        (
            "a grant on another bucket",
            "lf-crawl-elsewhere",
            true,
            Granted::Location(|_bucket| "arn:aws:s3:::lf-crawl-somewhere-else".to_string()),
            false,
        ),
        (
            "a grant on a sibling folder",
            "lf-crawl-sibling",
            true,
            Granted::Location(|bucket| format!("arn:aws:s3:::{bucket}/rowsy")),
            false,
        ),
        (
            "a grant on a folder BELOW the target",
            "lf-crawl-deeper",
            true,
            Granted::Location(|bucket| format!("arn:aws:s3:::{bucket}/{DATASET}/2024")),
            false,
        ),
        (
            "a grant on the target location itself",
            "lf-crawl-exact",
            true,
            Granted::Location(|bucket| format!("arn:aws:s3:::{bucket}/{DATASET}")),
            true,
        ),
        (
            "a grant on the bucket as a whole",
            "lf-crawl-bucket",
            true,
            Granted::Location(|bucket| format!("arn:aws:s3:::{bucket}")),
            true,
        ),
        (
            "a grant written as an Amazon S3 URI rather than an ARN",
            "lf-crawl-uri",
            true,
            Granted::Location(|bucket| format!("s3://{bucket}/{DATASET}/")),
            true,
        ),
        (
            "a crawler that does not ask for those credentials, holding nothing",
            "lf-crawl-as-its-role",
            false,
            Granted::Nothing,
            true,
        ),
    ];

    for (case, bucket, lake_formation, granted, served) in &cases {
        let (router, _engine, role_arn) = given_a_crawl_target(case, bucket).await;
        if let Granted::Location(location) = granted {
            grant_data_location(&router, case, &role_arn, &location(bucket)).await;
        }

        let crawler = format!("crawler-{bucket}");
        let (status, body) = call(
            &router,
            "CreateCrawler",
            &crawler_body(&crawler, &role_arn, bucket, "lf_", *lake_formation),
        )
        .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: the grant admits the target, so the create must be served, got \
                 {status} with {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: with no grant covering the target the create must be refused, got \
             {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidInputException",
            "case {case:?}: expected the operation's own input error, got {body}"
        );
        let expected = format!(
            "Insufficient Lake Formation permission(s): Required Data Location Access on \
             s3://{bucket}/{DATASET}/"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {body}"
        );
        // A refused create persists nothing: the crawler it named is not in the store.
        let (status, read) = call(&router, "GetCrawler", &json!({ "Name": crawler })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a refused create must store no crawler, got {status} with {read}"
        );
    }
}

#[tokio::test]
async fn the_grant_authorizes_the_crawl_a_role_document_does_not() {
    let case = "a crawl reading with Lake Formation's credentials";
    let bucket = "lf-crawl-reads";
    let (router, engine, role_arn) = given_a_crawl_target(case, bucket).await;
    grant_data_location(
        &router,
        case,
        &role_arn,
        &format!("arn:aws:s3:::{bucket}/{DATASET}"),
    )
    .await;

    // Two crawlers over the SAME data, differing only in whose credentials their crawl reads
    // with — and each writing under its own `TablePrefix`, so what each crawl registered is read
    // apart from the other.
    let cases: [(&str, &str, bool, Vec<String>); 2] = [
        (
            "reading with Lake Formation's credentials",
            "lf_",
            true,
            vec![format!("lf_{DATASET}")],
        ),
        (
            "reading as the role, whose documents do not admit the object read",
            "iam_",
            false,
            Vec::new(),
        ),
    ];
    for (case, prefix, lake_formation, expected) in &cases {
        let crawler = format!("crawler-{prefix}");
        ok(
            &router,
            "CreateCrawler",
            &crawler_body(&crawler, &role_arn, bucket, prefix, *lake_formation),
        )
        .await;
        ok(&router, "StartCrawler", &json!({ "Name": crawler })).await;
        set_due_instant(&engine, already_past());
        // The finish the clock now owes is materialised by a read of the crawler, which is where
        // a crawl writes what it found.
        ok(&router, "GetCrawler", &json!({ "Name": crawler })).await;

        let page = ok(
            &router,
            "GetTables",
            &json!({ "DatabaseName": DATABASE, "Expression": format!("{prefix}*") }),
        )
        .await;
        let names = table_names(&page);
        assert_eq!(
            &names, expected,
            "case {case:?}: expected the crawl to register {expected:?}, got {names:?}"
        );
    }

    // The table the permitted crawl registered describes the data it read: its columns are the
    // ones the object carries, so the crawl really classified those bytes.
    let table = ok(
        &router,
        "GetTable",
        &json!({ "DatabaseName": DATABASE, "Name": format!("lf_{DATASET}") }),
    )
    .await;
    let columns: Vec<(String, String)> = table
        .pointer("/Table/StorageDescriptor/Columns")
        .and_then(Value::as_array)
        .map(|columns| {
            columns
                .iter()
                .map(|column| {
                    (
                        column["Name"].as_str().unwrap_or_default().to_string(),
                        column["Type"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let expected = vec![
        ("id".to_string(), "bigint".to_string()),
        ("name".to_string(), "string".to_string()),
    ];
    assert_eq!(
        columns, expected,
        "case \"the registered table\": expected the columns {expected:?} read off the data, got \
         {columns:?}"
    );
}
