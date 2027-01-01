// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHO a Data Catalog resource records as its creator, and what that
//! creator therefore holds on it.
//!
//! RULE: the Data Catalog records as a table's creator (`Table$CreatedBy`, "the person or
//! entity who created the table") the IAM entity the create was made as — the role behind an
//! assumed-role session, the user behind a long-term key — and Lake Formation renders that
//! creator's creation-time permissions on the resource from exactly that record. So the
//! principal that created a table may read its own table's metadata back with no grant of its
//! own, while a principal that created nothing and holds nothing is refused.
//!
//! Lake Formation OWNS those grants, so it is mounted beside Glue on the SAME engine and the
//! database each row creates hands the tables made in it NO default permissions
//! (`CreateTableDefaultPermissions: []`) — the state a client that has handed its catalog to
//! Lake Formation is in, which leaves the table to its creator alone. IAM and STS are mounted
//! too, because the creator of a row is a session of a role: that is what makes the recorded
//! creator anything other than the emulator's own long-term identity.
//!
//! The rows differ along what the rule generalises over: WHICH principal creates the table
//! (the account's own long-term credential, a session of one role, a session of another role
//! whose name and path differ) and which principal then reads it (the creator, and a principal
//! that created nothing).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::lake_formation_database_reads::{emulator_with_lake_formation, glue_as, query};
use crate::wire::{call, element, error_code, error_message, ACCOUNT_ID, AKID, CALLER_PRINCIPAL};

/// The database every row creates its table in.
const DATABASE: &str = "creator_lake";

/// The roles whose sessions create and read the rows' tables. The second carries a PATH, so a
/// row shows the creator recorded as the ARN the account holds the role under rather than as
/// the session ARN the credential presents.
const MAKER_ROLE: &str = "table-maker";
const PATHED_ROLE: &str = "pathed-maker";
const PATHED_ROLE_PATH: &str = "/service-role/";

/// A role that creates nothing: the reader a row refuses.
const BYSTANDER_ROLE: &str = "bystander";

/// The trust policy each of those roles carries, so `sts:AssumeRole` mints a session of it.
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{ACCOUNT_ID}:root") },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// Every Data Catalog action, in IAM, for every role here: a catalog call needs BOTH halves —
/// the caller's own identity-based grant and the Lake Formation permission on the resource —
/// and what these rows are about is the second, so the first is given to each of them.
fn catalog_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": ["glue:*"], "Resource": "*" }],
    })
    .to_string()
}

/// Create one role at `path` and hand it every Data Catalog action, answering the ARN the
/// account holds it under — which is the ARN a Lake Formation grant names it by.
async fn given_role(router: &MultiServiceRouter, name: &str, path: &str) -> String {
    let created = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("Path", path.to_string()),
            ("AssumeRolePolicyDocument", trust_policy()),
        ],
    )
    .await;
    let arn = element(&created, "Arn");
    query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", name.to_string()),
            ("PolicyName", format!("{name}-catalog")),
            ("PolicyDocument", catalog_policy()),
        ],
    )
    .await;
    arn
}

/// The access key id of a fresh session of `role_arn`.
async fn session_key(router: &MultiServiceRouter, role_arn: &str, session: &str) -> String {
    let assumed = query(
        router,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            ("RoleArn", role_arn.to_string()),
            ("RoleSessionName", session.to_string()),
        ],
    )
    .await;
    element(&assumed, "AccessKeyId")
}

/// One row: who creates the table, under which name, and the principal the catalog must
/// record as its creator.
struct Row {
    case: &'static str,
    table: &'static str,
    /// The access key id the create is signed with, or `None` for the account's own
    /// credential.
    creator_key: Option<String>,
    /// The IAM entity ARN the create must be recorded as having been made by.
    creator_principal: String,
}

/// RULE: see the module docs — a table's creator is the IAM entity the create was made as, and
/// that creator may read the table back while a principal holding nothing may not.
#[tokio::test]
async fn a_tables_creator_may_read_back_what_it_created() {
    let router = emulator_with_lake_formation();

    let maker = given_role(&router, MAKER_ROLE, "/").await;
    let pathed = given_role(&router, PATHED_ROLE, PATHED_ROLE_PATH).await;
    let bystander = given_role(&router, BYSTANDER_ROLE, "/").await;
    let maker_key = session_key(&router, &maker, "maker-session").await;
    let pathed_key = session_key(&router, &pathed, "pathed-session").await;
    let bystander_key = session_key(&router, &bystander, "bystander-session").await;

    // The database hands the tables created in it nothing, so what a table carries is its
    // creator's grant alone.
    let (status, body) = call(
        &router,
        "CreateDatabase",
        &json!({
            "DatabaseInput": { "Name": DATABASE, "CreateTableDefaultPermissions": [] },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the governed database must be created, got {status} with {body}"
    );

    let rows = vec![
        Row {
            case: "the account's own long-term credential",
            table: "made_by_the_account",
            creator_key: None,
            creator_principal: CALLER_PRINCIPAL.to_string(),
        },
        Row {
            case: "a session of a role at the account root",
            table: "made_by_the_maker",
            creator_key: Some(maker_key.clone()),
            creator_principal: maker.clone(),
        },
        Row {
            case: "a session of a role held under a path",
            table: "made_by_the_pathed_role",
            creator_key: Some(pathed_key.clone()),
            creator_principal: pathed.clone(),
        },
    ];

    for row in &rows {
        let created = create_table(&router, row.creator_key.as_deref(), row.table).await;
        assert_eq!(
            created.0, 200,
            "case {}: the create must answer 200, got {} with {}",
            row.case, created.0, created.1
        );

        // The creator reads its own table back: no grant was ever made on it, so what
        // authorizes the read is the permission the act of creating it conferred.
        let (status, read) = read_table(&router, row.creator_key.as_deref(), row.table).await;
        assert_eq!(
            status, 200,
            "case {}: the creator's own read must be served, got {status} with {read}",
            row.case
        );
        assert_eq!(
            read["Table"]["CreatedBy"].as_str().unwrap_or_default(),
            row.creator_principal,
            "case {}: expected the creator {:?}, got {:?}",
            row.case,
            row.creator_principal,
            read["Table"]["CreatedBy"]
        );

        // ... and a principal that created nothing and holds nothing is refused, in the
        // sentence a metadata read of a table Lake Formation grants it nothing on is refused
        // with.
        let (status, refused) = read_table(&router, Some(&bystander_key), row.table).await;
        assert_eq!(
            status, 400,
            "case {}: a principal holding nothing must be refused, got {status} with {refused}",
            row.case
        );
        assert_eq!(
            error_code(&refused),
            "AccessDeniedException",
            "case {}: expected the access-denied class, got {refused}",
            row.case
        );
        assert_eq!(
            error_message(&refused),
            format!(
                "Insufficient Lake Formation permission(s): Required Describe on {}",
                row.table
            ),
            "case {}: expected the recorded refusal sentence, got {refused}",
            row.case
        );
    }

    // The permission the act of creating conferred is held on WHAT WAS CREATED and nothing
    // else: the role that made one table may not read a table another principal made.
    let case = "a creator reading another principal's table";
    let (status, refused) = read_table(&router, Some(&maker_key), "made_by_the_pathed_role").await;
    assert_eq!(
        status, 400,
        "case {case}: expected a refusal, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "AccessDeniedException",
        "case {case}: expected the access-denied class, got {refused}"
    );
    assert_eq!(
        error_message(&refused),
        "Insufficient Lake Formation permission(s): Required Describe on made_by_the_pathed_role",
        "case {case}: expected the recorded refusal sentence, got {refused}"
    );
}

/// `CreateTable` for `table`, signed as `key` or as the account's own credential.
async fn create_table(
    router: &MultiServiceRouter,
    key: Option<&str>,
    table: &str,
) -> (u16, Value) {
    let body = json!({ "DatabaseName": DATABASE, "TableInput": { "Name": table } });
    glue_as(router, key.unwrap_or(AKID), "CreateTable", &body).await
}

/// `GetTable` for `table`, signed as `key` or as the account's own credential.
async fn read_table(router: &MultiServiceRouter, key: Option<&str>, table: &str) -> (u16, Value) {
    let body = json!({ "DatabaseName": DATABASE, "Name": table });
    glue_as(router, key.unwrap_or(AKID), "GetTable", &body).await
}
