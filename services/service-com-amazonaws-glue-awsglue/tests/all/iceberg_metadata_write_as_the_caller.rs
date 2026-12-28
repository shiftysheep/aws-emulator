// SPDX-License-Identifier: CC0-1.0

//! WHOSE credentials the Iceberg METADATA FILE of an open-table-format catalog write is written
//! with, driven over the wire with Glue, IAM, STS and Amazon S3 mounted on one shared engine.
//!
//! RULE: an Iceberg table IS the object its `metadata_location` points at, and that object is
//! written as part of the catalog write that mints or advances the table — with the CALLER's own
//! credentials. So the object store authorizes the write like any other signed `PutObject` of that
//! principal, and a caller the policies in force do not permit it to cannot have the file written:
//! what the catalog write failed on is an AUTHORIZATION decision, so it is refused as one — HTTP
//! 400 `AccessDeniedException` whose message is the fixed sentence `Access denied while creating
//! metadata file in s3`, with no principal, bucket, key, request id or store name interpolated
//! into it — and registers NOTHING, while a caller they permit is served and the object the
//! catalog points at is really there. Granting the write makes the identical request succeed.
//!
//! IAM and STS are mounted beside the two services because the policies the decision is taken from
//! are the records `iam:CreateRole` / `iam:PutRolePolicy` wrote and the principal a request speaks
//! for is the session `sts:AssumeRole` minted: what a row is judged against is what those services
//! persisted, never anything this suite handed Glue or Amazon S3.
//!
//! The rows differ along what the rule generalises over: WHICH statement decides the object write
//! (a grant over every object of the bucket, one narrowed to another prefix, an action wildcard, an
//! explicit deny over a grant of everything, no statement at all, and a grant written for another
//! bucket) and WHO calls (a session of each of those roles, and the account's own credential, which
//! holds no IAM policies at all). The same rule is then shown on the COMMIT an `UpdateTable` makes,
//! and on the differential the whole issue is about: one role, refused and then served once the
//! write is granted.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_identity_authorization::{glue_as, query, session_of, ACCOUNT_KEY};
use crate::wire::{error_code, error_message, s3_client};

/// The bucket every table of this suite is located in.
const BUCKET: &str = "iceberg-caller-write-bucket";

/// A bucket nothing of this suite writes into, named by the grant of a row whose statement is
/// written for another bucket's objects.
const OTHER_BUCKET: &str = "iceberg-caller-write-elsewhere";

/// The database every table is created in.
const DATABASE: &str = "iceberg_caller_db";

/// The Amazon S3 action an object write performs: "you must have the `s3:PutObject` permission"
/// to add an object to a bucket.
const PUT_OBJECT: &str = "s3:PutObject";

/// The error the catalog states for a metadata file the object store did not permit the caller to
/// write: the authorization class, and the whole fixed sentence it carries.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_SENTENCE: &str = "Access denied while creating metadata file in s3";

/// Assert the refusal of a write the object store did not permit: the authorization class, the
/// fixed sentence exactly, and nothing of the run's own values interpolated into it — neither the
/// principal, the bucket, the key, a status nor the store's own diagnostic clause.
fn assert_access_denied(case: &str, status: u16, answered: &Value, table: &str, prefix: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: the write must be refused with HTTP 400, got {status} with {answered}"
    );
    assert!(
        error_code(answered).ends_with(ACCESS_DENIED),
        "case {case:?}: expected {ACCESS_DENIED}, got {status} with {answered}"
    );
    let refusal = error_message(answered);
    assert_eq!(
        refusal, ACCESS_DENIED_SENTENCE,
        "case {case:?}: expected the fixed sentence, got {refusal:?}"
    );
    for part in [
        table,
        prefix,
        BUCKET,
        PUT_OBJECT,
        "arn:aws:",
        "metadata.json",
        "Service:",
        "Status Code:",
        "Error Code:",
        "Request ID:",
    ] {
        assert!(
            !refusal.contains(part),
            "case {case:?}: the sentence interpolates nothing of the run, got {part:?} in \
             {refusal:?}"
        );
    }
}

/// One emulator carrying Glue, IAM, STS and Amazon S3 over ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// Create one bucket of this suite.
async fn create_bucket(router: &MultiServiceRouter, bucket: &str) {
    s3_client(router)
        .create_bucket()
        .bucket(bucket)
        .send()
        .await
        .unwrap_or_else(|error| panic!("the bucket {bucket} must be created: {error:?}"));
}

/// The ARN of every object under `prefix` of this suite's bucket, as a statement names them.
fn objects_under(prefix: &str) -> String {
    format!("arn:aws:s3:::{BUCKET}/{prefix}*")
}

/// A policy document carrying `statements`, beside the grant of every Glue action every row needs
/// to reach the catalog at all: the subject here is the OBJECT write, so the catalog's own
/// decision is never what refuses a row.
fn document(statements: Vec<Value>) -> Value {
    let mut all = vec![json!({ "Effect": "Allow", "Action": "glue:*", "Resource": "*" })];
    all.extend(statements);
    json!({ "Version": "2012-10-17", "Statement": all })
}

/// One statement.
fn statement(effect: &str, action: Value, resource: &str) -> Value {
    json!({ "Effect": effect, "Action": action, "Resource": resource })
}

/// The `CreateTable` body one row sends: an open-table-format create of `table` located under
/// `prefix` of this suite's bucket.
fn create_body(table: &str, prefix: &str) -> Value {
    json!({
        "DatabaseName": DATABASE,
        "TableInput": {
            "Name": table,
            "TableType": "EXTERNAL_TABLE",
            "StorageDescriptor": {
                "Columns": [{ "Name": "id", "Type": "string" }],
                "Location": format!("s3://{BUCKET}/{prefix}"),
            },
        },
        "OpenTableFormatInput": { "IcebergInput": { "MetadataOperation": "CREATE" } },
    })
}

/// The keys the object store holds under `prefix` of this suite's bucket — read through Amazon
/// S3's own listing, so what a row asserts about the metadata file is what that store really
/// holds.
async fn keys_under(router: &MultiServiceRouter, case: &str, prefix: &str) -> Vec<String> {
    let listed = s3_client(router)
        .list_objects_v2()
        .bucket(BUCKET)
        .prefix(prefix)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the listing must be served: {error:?}"));
    listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .collect()
}

/// The `metadata_location` parameter of the table `table`, as `GetTable` reports it, or `None`
/// when this account holds no such table.
async fn metadata_location(router: &MultiServiceRouter, table: &str) -> Option<String> {
    let (status, answered) = glue_as(
        router,
        ACCOUNT_KEY,
        "GetTable",
        &json!({ "DatabaseName": DATABASE, "Name": table }),
    )
    .await;
    (status == 200)
        .then(|| {
            answered["Table"]["Parameters"]["metadata_location"]
                .as_str()
                .map(str::to_string)
        })
        .flatten()
}

/// One row: whose policy decides, the statements it carries beyond the catalog grant, and whether
/// the object store permits the metadata write it makes.
struct Row {
    case: &'static str,
    role: &'static str,
    /// The prefix the row's table is located under, which is also what its grant is written over
    /// where the grant is prefix-scoped.
    prefix: &'static str,
    /// The S3 statements the role carries beside the catalog grant.
    statements: Vec<Value>,
    /// Whether the write — and so the create — is permitted.
    permitted: bool,
}

/// The rows, one per shape of statement the decision generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a grant of the write over every object of the bucket",
            role: "iceberg-writes-every-object",
            prefix: "every/",
            statements: vec![statement(
                "Allow",
                json!(PUT_OBJECT),
                &format!("arn:aws:s3:::{BUCKET}/*"),
            )],
            permitted: true,
        },
        Row {
            case: "a grant of every S3 action over the table's own prefix",
            role: "iceberg-writes-its-prefix",
            prefix: "own-prefix/",
            statements: vec![statement("Allow", json!("s3:*"), &objects_under("own-prefix/"))],
            permitted: true,
        },
        Row {
            case: "a grant narrowed to ANOTHER prefix of the same bucket",
            role: "iceberg-writes-another-prefix",
            prefix: "refused-prefix/",
            statements: vec![statement(
                "Allow",
                json!(PUT_OBJECT),
                &objects_under("granted-prefix/"),
            )],
            permitted: false,
        },
        Row {
            case: "a grant of everything with an explicit deny of the write",
            role: "iceberg-denied-the-write",
            prefix: "denied/",
            statements: vec![
                statement("Allow", json!("s3:*"), "*"),
                statement(
                    "Deny",
                    json!(PUT_OBJECT),
                    &format!("arn:aws:s3:::{BUCKET}/*"),
                ),
            ],
            permitted: false,
        },
        Row {
            case: "no S3 statement at all",
            role: "iceberg-no-object-statement",
            prefix: "no-statement/",
            statements: Vec::new(),
            permitted: false,
        },
        Row {
            case: "a grant written for another bucket's objects",
            role: "iceberg-writes-another-bucket",
            prefix: "other-bucket/",
            statements: vec![statement(
                "Allow",
                json!(PUT_OBJECT),
                &format!("arn:aws:s3:::{OTHER_BUCKET}/*"),
            )],
            permitted: false,
        },
    ]
}

/// RULE: the Iceberg metadata file of an open-table-format create is written with the CALLER's own
/// credentials, so a caller the object store's policies do not permit that write is refused
/// `AccessDeniedException` with the fixed sentence for a metadata file access was denied it, and
/// registers no table and no object, while one they permit is served and the object the catalog
/// points at is really there.
#[tokio::test]
async fn an_iceberg_create_writes_its_metadata_file_as_the_caller() {
    let router = emulator();
    create_bucket(&router, BUCKET).await;
    create_bucket(&router, OTHER_BUCKET).await;
    let (status, answered) = glue_as(
        &router,
        ACCOUNT_KEY,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the database must be created, got {status} with {answered}"
    );

    for row in rows() {
        let key = session_of(&router, row.role, Some(document(row.statements.clone()))).await;
        let table = row.role.replace('-', "_");
        let (status, answered) =
            glue_as(&router, &key, "CreateTable", &create_body(&table, row.prefix)).await;
        let written = keys_under(&router, row.case, row.prefix).await;
        let stored = metadata_location(&router, &table).await;
        if row.permitted {
            assert_eq!(
                status, 200,
                "case {:?}: the create must be served, got {status} with {answered}",
                row.case
            );
            let Some(stored) = stored else {
                panic!(
                    "case {:?}: a served create must register the table with its metadata \
                     location, got none",
                    row.case
                )
            };
            assert!(
                written.iter().any(|held| stored.ends_with(held.as_str())),
                "case {:?}: the object the catalog points at ({stored}) must be one the store \
                 holds, got {written:?}",
                row.case
            );
            continue;
        }
        assert_access_denied(row.case, status, &answered, &table, row.prefix);
        assert_eq!(
            stored, None,
            "case {:?}: a refused create registers no table, got {stored:?}",
            row.case
        );
        assert!(
            written.is_empty(),
            "case {:?}: a refused create writes no object, got {written:?}",
            row.case
        );
    }

    // The account's own published credential holds no IAM policies at all, so nothing
    // identity-based bounds its write: its create is served and its metadata file is there.
    let prefix = "account-credential/";
    let (status, answered) = glue_as(
        &router,
        ACCOUNT_KEY,
        "CreateTable",
        &create_body("by_the_account", prefix),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the account's own credential\": the create must be served, got {status} with \
         {answered}"
    );
    let written = keys_under(&router, "the account's own credential", prefix).await;
    assert_eq!(
        written.len(),
        1,
        "case \"the account's own credential\": the create must write its metadata file, got \
         {written:?}"
    );
}

/// RULE (the differential this issue is about): the identical create is refused while the caller
/// may not write the metadata file and served once `s3:PutObject` on that prefix is granted — and
/// the refused attempt left nothing behind for the granted one to collide with.
#[tokio::test]
async fn the_same_create_is_refused_until_the_object_write_is_granted() {
    let router = emulator();
    create_bucket(&router, BUCKET).await;
    let (status, answered) = glue_as(
        &router,
        ACCOUNT_KEY,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the database must be created, got {status} with {answered}"
    );

    let role = "iceberg-writer-granted-later";
    let key = session_of(&router, role, Some(document(Vec::new()))).await;
    let prefix = "granted-later/";
    let table = "granted_later";
    let body = create_body(table, prefix);

    let (status, answered) = glue_as(&router, &key, "CreateTable", &body).await;
    assert_access_denied("before the grant", status, &answered, table, prefix);
    assert_eq!(
        metadata_location(&router, table).await,
        None,
        "before the grant: the refused create must register no table"
    );
    assert!(
        keys_under(&router, "before the grant", prefix)
            .await
            .is_empty(),
        "before the grant: the refused create must write no object"
    );
    // The catalog holds NO row for the refused create, which is what the read of it answers: the
    // service's absent-entity refusal for a table it holds nothing for.
    let (status, missed) = glue_as(
        &router,
        ACCOUNT_KEY,
        "GetTable",
        &json!({ "DatabaseName": DATABASE, "Name": table }),
    )
    .await;
    assert!(
        error_code(&missed).ends_with("EntityNotFoundException"),
        "before the grant: the read of the unregistered table must miss, got {status} with \
         {missed}"
    );
    assert_eq!(
        error_message(&missed),
        "Entity Not Found",
        "before the grant: unexpected miss wording, got {missed}"
    );

    // The grant the writer was missing, written onto the SAME role through IAM's own API, so what
    // the next create is decided against is a document that service persisted.
    query(
        &router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", role.to_string()),
            ("PolicyName", format!("{role}-policy")),
            (
                "PolicyDocument",
                document(vec![statement(
                    "Allow",
                    json!(PUT_OBJECT),
                    &objects_under(prefix),
                )])
                .to_string(),
            ),
        ],
    )
    .await;

    let (status, answered) = glue_as(&router, &key, "CreateTable", &body).await;
    assert_eq!(
        status, 200,
        "after the grant: the identical create must be served, got {status} with {answered}"
    );
    let stored = metadata_location(&router, table)
        .await
        .unwrap_or_else(|| panic!("after the grant: the table must be registered"));
    let written = keys_under(&router, "after the grant", prefix).await;
    assert!(
        written.iter().any(|held| stored.ends_with(held.as_str())),
        "after the grant: the object the catalog points at ({stored}) must be one the store \
         holds, got {written:?}"
    );
    // An Iceberg table's metadata files live in the `metadata` directory of the table's own
    // location, which is where the served create named this one.
    assert!(
        stored.starts_with(&format!("s3://{BUCKET}/{prefix}metadata/")),
        "after the grant: the metadata file must be named under the table's own metadata \
         directory, got {stored:?}"
    );
}

/// RULE: the commit an `UpdateTable` makes writes the table's NEXT metadata file as the caller
/// too, so a caller that may not write it is refused the same way — `AccessDeniedException` with
/// the fixed sentence — and the catalog still points at the file the table stood in.
#[tokio::test]
async fn an_iceberg_commit_writes_its_metadata_file_as_the_caller() {
    let router = emulator();
    create_bucket(&router, BUCKET).await;
    let (status, answered) = glue_as(
        &router,
        ACCOUNT_KEY,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the database must be created, got {status} with {answered}"
    );
    let prefix = "committed/";
    let table = "committed_table";
    let (status, answered) = glue_as(
        &router,
        ACCOUNT_KEY,
        "CreateTable",
        &create_body(table, prefix),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the Iceberg table must be created, got {status} with {answered}"
    );
    let first = metadata_location(&router, table)
        .await
        .unwrap_or_else(|| panic!("setup: the created table must carry a metadata location"));

    let update = json!({
        "DatabaseName": DATABASE,
        "Name": table,
        "UpdateOpenTableFormatInput": {
            "UpdateIcebergInput": {
                "UpdateIcebergTableInput": {
                    "Updates": [{
                        "Action": "add-schema",
                        "Location": format!("s3://{BUCKET}/{prefix}"),
                        "Schema": {
                            "Type": "struct",
                            "SchemaId": 0,
                            "Fields": [
                                { "Id": 1, "Name": "id", "Type": "string", "Required": false },
                                { "Id": 2, "Name": "seen", "Type": "long", "Required": false },
                            ],
                        },
                    }],
                },
            },
        },
    });

    // (case, the role that commits, the statements it carries, whether the commit is permitted)
    let rows: Vec<(&str, &str, Vec<Value>, bool)> = vec![
        (
            "a committer with no S3 statement at all",
            "iceberg-committer-unpermitted",
            Vec::new(),
            false,
        ),
        (
            "a committer granted the write under the table's prefix",
            "iceberg-committer-permitted",
            vec![statement("Allow", json!(PUT_OBJECT), &objects_under(prefix))],
            true,
        ),
    ];
    for (case, role, statements, permitted) in rows {
        let key = session_of(&router, role, Some(document(statements))).await;
        let (status, answered) = glue_as(&router, &key, "UpdateTable", &update).await;
        let now = metadata_location(&router, table).await;
        if permitted {
            assert_eq!(
                status, 200,
                "case {case:?}: the commit must be served, got {status} with {answered}"
            );
            assert!(
                now.as_deref().is_some_and(|held| held != first),
                "case {case:?}: a served commit repoints the table at the file it wrote, got \
                 {now:?}"
            );
            continue;
        }
        assert_access_denied(case, status, &answered, table, prefix);
        assert_eq!(
            now.as_deref(),
            Some(first.as_str()),
            "case {case:?}: a refused commit leaves the table pointing at the file it stood in"
        );
    }
}

/// RULE: a create the CATALOG itself refuses writes no metadata object either — the catalog's own
/// pre-conditions are settled before the caller's write is made, so a refused create leaves
/// nothing behind in the caller's bucket.
///
/// The rows differ along which pre-condition refuses the create: a database this catalog holds no
/// record of, and a table name the database already holds.
#[tokio::test]
async fn a_create_the_catalog_refuses_writes_no_metadata_object() {
    let router = emulator();
    create_bucket(&router, BUCKET).await;
    let (status, answered) = glue_as(
        &router,
        ACCOUNT_KEY,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the database must be created, got {status} with {answered}"
    );
    // The table whose name the duplicate row below takes, created where the catalog takes it.
    let (status, answered) = glue_as(
        &router,
        ACCOUNT_KEY,
        "CreateTable",
        &create_body("already_held", "taken/first/"),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the first create must be served, got {status} with {answered}"
    );

    // (case, the database the create addresses, the table it would take, its own prefix, the
    //  refusal the catalog earns it)
    let rows: &[(&str, &str, &str, &str, &str)] = &[
        (
            "a database this catalog holds no record of",
            "no_such_database",
            "into_a_missing_database",
            "missing-database/",
            "EntityNotFoundException",
        ),
        (
            "a table name the database already holds",
            DATABASE,
            "already_held",
            "taken/second/",
            "AlreadyExistsException",
        ),
    ];
    for (case, database, table, prefix, expected) in rows {
        let mut body = create_body(table, prefix);
        body["DatabaseName"] = json!(database);
        let (status, answered) = glue_as(&router, ACCOUNT_KEY, "CreateTable", &body).await;
        assert_eq!(
            error_code(&answered),
            *expected,
            "case {case:?}: expected {expected}, got {status} with {answered}"
        );
        let written = keys_under(&router, case, prefix).await;
        assert!(
            written.is_empty(),
            "case {case:?}: a create the catalog refuses writes no object, got {written:?}"
        );
    }
}
