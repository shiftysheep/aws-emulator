// SPDX-License-Identifier: CC0-1.0

//! The CONTINUATION TOKEN the Data Catalog's DATABASE listing hands out.
//!
//! RULE: a paginated listing of this Data Catalog serves at most `MaxResults` records in one
//! response and hands back a `NextToken` exactly while the set it pages holds a record after
//! that response — and that token is an OPAQUE handle this store minted for THAT listing: it
//! discloses none of the names being paged, it resumes only the listing it was minted for (so a
//! value this store did not mint, one minted for another listing, another database or another
//! Region, names no position and is refused with `InvalidInputException` and the catalog's own
//! sentence `Invalid token value`), and a continuation that hands it back without naming a
//! `MaxResults` of its own is served pages of the size the listing was started with.
//!
//! That rule is the CATALOG's, not one operation's: `GetDatabases` and `GetTables` are both
//! `@paginated` with `inputToken`/`outputToken` `NextToken` and `pageSize` `MaxResults`
//! (`smithy_query(query="operation",operation="GetDatabases,GetTables")`), and `NextToken`
//! targets `Token`, a plain string the model constrains in no way, so what a token carries is
//! the store's business and never the client's. The TABLE listing's side of it is pinned by
//! `crate::pagination_tokens` and `crate::get_tables_page_size_continuation`; this suite pins
//! the DATABASE listing's, and the cursors neither listing honours from the other.
//!
//! The rows differ along what the rule generalises over: how many databases the catalog holds,
//! the page size asked for (the smallest page, a size that divides the listing, one that does
//! not, one as large as it and one past it), whether the continuation names a size of its own,
//! and — for the refusals — what kind of value is offered as a cursor (a stored name, an empty
//! value, a mangled handle, a handle minted for the table listing, for another database and in
//! another Region).
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    call, call_in_region, emulator, error_code, error_message, names_in, ok, ACCOUNT_ID, REGION,
};

/// The sentence a Data Catalog getter refuses a `NextToken` it did not issue for the listing
/// with (`service_com_amazonaws_glue_awsglue::state::messages::INVALID_TOKEN_VALUE`): entirely
/// fixed text, with nothing of the offered value echoed.
const INVALID_TOKEN_VALUE: &str = "Invalid token value";

/// The database whose tables stand in for "another listing" below.
const DATABASE: &str = "cursor_warehouse";

/// A second database, so a row can offer a token minted for one database's table listing to
/// another's.
const OTHER_DATABASE: &str = "cursor_annex";

/// The tables each of those databases holds, in the catalog's own name order.
const TABLES: [&str; 3] = ["cloudfront_access_logs", "elb_logs", "flow_logs"];

/// The database every account's Data Catalog holds from the moment it exists, which no
/// `CreateDatabase` wrote and which is listed beside the created ones
/// (`service_com_amazonaws_glue_awsglue::state::CATALOG_DEFAULT_DATABASE`).
const CARRIED_DATABASE: &str = "default";

/// Another Region's endpoint: the databases of a Data Catalog are the Region's own, so the
/// listing served there pages a different set.
const OTHER_REGION: &str = "us-west-2";

/// Create `name` as a database of this account's catalog.
async fn given_database(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": name } }),
    )
    .await;
}

/// The catalog the table-listing rows borrow: two databases, each holding every table of
/// [`TABLES`].
async fn given_databases_of_tables(router: &MultiServiceRouter) {
    for database in [DATABASE, OTHER_DATABASE] {
        given_database(router, database).await;
        for table in TABLES {
            ok(
                router,
                "CreateTable",
                &json!({ "DatabaseName": database, "TableInput": { "Name": table } }),
            )
            .await;
        }
    }
}

/// The names one page of the database listing reports and the token it hands back, for
/// `request` continued from `token` where one is given.
async fn page(
    router: &MultiServiceRouter,
    request: &Value,
    token: Option<&str>,
) -> (Vec<String>, Option<String>) {
    let mut body = request.clone();
    if let Some(token) = token {
        body["NextToken"] = json!(token);
    }
    let answered = ok(router, "GetDatabases", &body).await;
    let next = answered
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (names_in(&answered, "DatabaseList"), next)
}

/// The token a listing hands back for its first page of one record.
async fn first_token(router: &MultiServiceRouter, operation: &str, request: &Value) -> String {
    let mut body = request.clone();
    body["MaxResults"] = json!(1);
    let answered = ok(router, operation, &body).await;
    answered
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{operation} over several records must hand back a token"))
        .to_string()
}

/// The whole listing of a catalog holding `created`: those databases and the one the catalog
/// carries, in the folded-name order `GetDatabases` pages over.
fn whole_listing(created: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = created.iter().map(|name| (*name).to_string()).collect();
    names.push(CARRIED_DATABASE.to_string());
    names.sort();
    names
}

/// Every page of the database listing is bounded by the size asked for, carries a token exactly
/// while a database remains, and the pages concatenate to the whole listing exactly once.
#[tokio::test]
async fn a_bounded_page_carries_a_token_exactly_while_a_database_remains() {
    // (case, the databases created). Created out of name order, so the listing's own order is
    // what the walk asserts.
    let catalogs: &[(&str, &[&str])] = &[
        ("only the database the catalog carries", &[]),
        ("one created database", &["alpha_db"]),
        ("three created databases", &["beta_db", "alpha_db", "charlie_db"]),
    ];

    for (catalog, created) in catalogs {
        let records = whole_listing(created);
        // The page sizes a row varies over: the smallest page the model accepts, one that
        // divides the listing, one that does not, one as large as it and one past it.
        for page_size in [1_usize, 2, 3, records.len(), records.len() + 2] {
            let case = format!("{catalog} at MaxResults {page_size}");
            let router = emulator();
            for name in created.iter().rev() {
                given_database(&router, name).await;
            }

            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            loop {
                let (served, next) = page(
                    &router,
                    &json!({ "MaxResults": page_size }),
                    token.as_deref(),
                )
                .await;
                assert!(
                    served.len() <= page_size,
                    "case {case}: a response must carry at most {page_size} database(s), got \
                     {served:?}"
                );
                walked.extend(served);
                let remaining = records.len().saturating_sub(walked.len());
                assert_eq!(
                    next.is_some(),
                    remaining > 0,
                    "case {case}: a token comes back exactly while a database remains; \
                     {remaining} remain after {walked:?}, got {next:?}"
                );
                match next {
                    Some(next) => token = Some(next),
                    None => break,
                }
                assert!(
                    walked.len() <= records.len(),
                    "case {case}: the walk must terminate, listed {walked:?} so far"
                );
            }
            assert_eq!(
                walked, records,
                "case {case}: the pages must concatenate to the whole listing exactly once, got \
                 {walked:?}"
            );
        }
    }
}

/// The token is an opaque handle: it is none of the names being paged, and it discloses neither
/// the databases nor the catalog or Region the listing was made in.
#[tokio::test]
async fn a_token_discloses_nothing_of_the_listing_it_continues() {
    let router = emulator();
    let created = ["alpha_db", "beta_db", "charlie_db"];
    for name in created {
        given_database(&router, name).await;
    }

    let token = first_token(&router, "GetDatabases", &json!({})).await;
    // What a cursor spelled as catalog content would disclose: the databases, the catalog the
    // listing addressed, the Region it was served in and the listing's own name.
    let mut secrets: Vec<String> = whole_listing(&created);
    secrets.extend([
        ACCOUNT_ID.to_string(),
        REGION.to_string(),
        "GetDatabases".to_string(),
    ]);
    for secret in secrets {
        assert!(
            !token.contains(&secret),
            "a token must disclose nothing of the listing, but {token:?} carries {secret:?}"
        );
    }
}

/// A continuation that hands the token back and names no page size of its own is served pages of
/// the size the listing was started with — the size belongs to the position the token names,
/// exactly as it does for the table listing.
#[tokio::test]
async fn a_continuation_keeps_the_page_size_the_listing_was_started_with() {
    let created = ["alpha_db", "beta_db", "charlie_db"];
    let records = whole_listing(&created);

    for page_size in [1_usize, 2] {
        let case = format!("started at MaxResults {page_size}");
        let router = emulator();
        for name in created {
            given_database(&router, name).await;
        }

        let (first, mut token) = page(&router, &json!({ "MaxResults": page_size }), None).await;
        let mut walked = first.len();
        while let Some(cursor) = token.clone() {
            // The continuation carries the token and NOTHING else of the paging.
            let (served, next) = page(&router, &json!({}), Some(&cursor)).await;
            let expected = page_size.min(records.len().saturating_sub(walked));
            assert_eq!(
                served.len(),
                expected,
                "case {case}: a continuation naming no size must be served {expected} \
                 database(s), got {served:?}"
            );
            walked += served.len();
            token = next;
        }
        assert_eq!(
            walked,
            records.len(),
            "case {case}: the walk must report every database once"
        );
    }
}

/// A value this store did not mint for THIS listing names no position, and is refused with the
/// catalog's own sentence rather than resolved against a name that happens to sort somewhere.
#[tokio::test]
async fn a_cursor_this_store_did_not_mint_for_the_listing_is_refused() {
    let router = emulator();
    given_databases_of_tables(&router).await;

    let minted = first_token(&router, "GetDatabases", &json!({})).await;
    // A token the TABLE listing minted, and one it minted for another database: a cursor
    // spelled as a plain name would be portable across every listing that holds that name.
    let table_token = first_token(
        &router,
        "GetTables",
        &json!({ "DatabaseName": DATABASE }),
    )
    .await;
    let other_database_token = first_token(
        &router,
        "GetTables",
        &json!({ "DatabaseName": OTHER_DATABASE }),
    )
    .await;

    // (case, the value offered as a cursor)
    let refused: Vec<(&str, String)> = vec![
        ("the name of a stored database", DATABASE.to_string()),
        ("a name no database carries", "zzz_nothing".to_string()),
        ("the empty value", String::new()),
        ("not a handle at all", "!!!!".to_string()),
        (
            "an issued handle with its last character dropped",
            minted[..minted.len().saturating_sub(1)].to_string(),
        ),
        (
            "a handle of the same width, all zero",
            "0".repeat(minted.chars().count()),
        ),
        ("a handle minted by the table listing", table_token),
        (
            "a handle the table listing minted for another database",
            other_database_token,
        ),
    ];

    for (case, cursor) in refused {
        let (status, answered) = call(
            &router,
            "GetDatabases",
            &json!({ "MaxResults": 1, "NextToken": cursor }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: a cursor this store did not mint must be refused, got {status} with \
             {answered}"
        );
        assert!(
            error_code(&answered).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {} in {answered}",
            error_code(&answered)
        );
        assert_eq!(
            error_message(&answered),
            INVALID_TOKEN_VALUE,
            "case {case}: expected the catalog's own sentence, got {answered}"
        );
    }

    // Positive control: the handle this listing DID mint resumes it, strictly after the database
    // the previous page ended at.
    let (first, token) = page(&router, &json!({ "MaxResults": 1 }), None).await;
    let (resumed, _) = page(
        &router,
        &json!({ "MaxResults": 1 }),
        Some(&token.expect("a listing with databases left over hands out a token")),
    )
    .await;
    assert_eq!(
        (first, resumed),
        (
            vec![OTHER_DATABASE.to_string()],
            vec![DATABASE.to_string()]
        ),
        "the listing's own token must resume it after the first name"
    );
}

/// The databases of a Data Catalog are the REGION's own, so a token minted while listing them in
/// one Region names no position in another — and the catalog served there refuses it.
#[tokio::test]
async fn a_database_cursor_does_not_cross_regions() {
    let router = emulator();
    for name in ["alpha_db", "beta_db"] {
        given_database(&router, name).await;
    }

    let minted = first_token(&router, "GetDatabases", &json!({})).await;
    let (status, answered) = call_in_region(
        &router,
        OTHER_REGION,
        "GetDatabases",
        &json!({ "MaxResults": 1, "NextToken": minted }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a token minted in {REGION} must name no position in {OTHER_REGION}, got {status} with \
         {answered}"
    );
    assert_eq!(
        error_message(&answered),
        INVALID_TOKEN_VALUE,
        "expected the catalog's own sentence, got {answered}"
    );
}
