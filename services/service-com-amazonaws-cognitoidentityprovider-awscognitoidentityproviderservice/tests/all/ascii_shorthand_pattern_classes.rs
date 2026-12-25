// SPDX-License-Identifier: CC0-1.0

//! The SHORTHAND character classes of a modelled `@pattern` are the ASCII sets Amazon
//! Cognito's own validation layer means by them, over the wire.
//!
//! One rule, asserted over a set of inputs rather than over one request: `\w`, `\d` and `\s`
//! in a declared expression name the ASCII word characters, digits and spaces, so a value
//! carrying a character outside ASCII at a member whose expression admits it only through one
//! of them is refused as invalid input — HTTP 400, `InvalidParameterException`, the framework
//! validation clause naming the member (lowerCamel) and quoting the expression Amazon Cognito
//! publishes for it — rather than stored. A value the ASCII sets DO admit is served exactly as
//! before, and a member whose expression states the characters it admits itself (a `\p{…}`
//! property class) is untouched.
//!
//! The rows span the members this class reaches: the name a pool is created under, the name an
//! app client is created under (whose published expression admits a parenthesis as well), the
//! id a request addresses a pool by, and a member whose expression is a property class. The
//! refusals are asserted to leave NOTHING behind: the listings answer with the resources the
//! admitted creates made and no others.
//!
//! Each assertion names its case and reports the value it saw.

use serde_json::{json, Value};

use super::log_delivery_configuration::{call, error_code, error_message, ok, router};

/// The envelope and clause a refusal of ONE broken constraint states.
fn one_validation_error(value: &str, path: &str, pattern: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {pattern}"
    )
}

/// The expression a clause about a pool's NAME quotes: `UserPoolNameType`'s declared text
/// without the whole-value anchors (`smithy_query(query="shape",shape="UserPoolNameType")`).
const POOL_NAME_PATTERN: &str = r"[\w\s+=,.@-]+";

/// The expression a clause about an app client's NAME quotes on the create: the word,
/// whitespace and punctuation characters `ClientNameType` declares
/// (`smithy_query(query="shape",shape="ClientNameType")`) and the parentheses Amazon Cognito's
/// recorded refusal of that member publishes beside them.
const CLIENT_NAME_PATTERN: &str = r"[\w\s+=,.@()-]+";

/// The expression a clause about a pool's ID quotes: `UserPoolIdType`'s declared text without
/// the anchors (`smithy_query(query="shape",shape="UserPoolIdType")`).
const POOL_ID_PATTERN: &str = r"[\w-]+_[0-9a-zA-Z]+";

/// One row of the refusal table: the case, the operation, the request, the member a clause
/// names and the value it quotes, and the expression it states.
struct RefusedRow {
    case: &'static str,
    operation: &'static str,
    body: Value,
    member: &'static str,
    value: &'static str,
    pattern: &'static str,
}

#[tokio::test]
async fn a_value_outside_the_ascii_shorthand_classes_is_refused() {
    let router = router();
    let rows = vec![
        RefusedRow {
            case: "a pool name of ideographs, which only the Unicode reading of `\\w` admits",
            operation: "CreateUserPool",
            body: json!({ "PoolName": "テスト用" }),
            member: "poolName",
            value: "テスト用",
            pattern: POOL_NAME_PATTERN,
        },
        RefusedRow {
            case: "a pool name of Latin letters carrying diacritics",
            operation: "CreateUserPool",
            body: json!({ "PoolName": "Ünïcödé" }),
            member: "poolName",
            value: "Ünïcödé",
            pattern: POOL_NAME_PATTERN,
        },
        RefusedRow {
            case: "a pool name spaced with an ideographic space, no ASCII space",
            operation: "CreateUserPool",
            body: json!({ "PoolName": "pool\u{3000}name" }),
            member: "poolName",
            value: "pool\u{3000}name",
            pattern: POOL_NAME_PATTERN,
        },
        RefusedRow {
            case: "a pool name of digits outside ASCII",
            operation: "CreateUserPool",
            body: json!({ "PoolName": "pool١٢٣" }),
            member: "poolName",
            value: "pool١٢٣",
            pattern: POOL_NAME_PATTERN,
        },
        RefusedRow {
            case: "a pool name of ASCII characters the class excludes, refused as before",
            operation: "CreateUserPool",
            body: json!({ "PoolName": "bad/pool*name!" }),
            member: "poolName",
            value: "bad/pool*name!",
            pattern: POOL_NAME_PATTERN,
        },
        RefusedRow {
            case: "a pool id whose suffix carries ideographs, on a read of one pool",
            operation: "DescribeUserPool",
            body: json!({ "UserPoolId": "us-east-1_あいう" }),
            member: "userPoolId",
            value: "us-east-1_あいう",
            pattern: POOL_ID_PATTERN,
        },
        RefusedRow {
            case: "a pool id whose prefix carries ideographs, on a delete",
            operation: "DeleteUserPool",
            body: json!({ "UserPoolId": "ユーザー_abc123" }),
            member: "userPoolId",
            value: "ユーザー_abc123",
            pattern: POOL_ID_PATTERN,
        },
    ];

    for row in rows {
        let (status, payload) = call(&router, row.operation, &row.body).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status} with {payload}",
            row.case
        );
        assert_eq!(
            error_code(&payload),
            "InvalidParameterException",
            "case {:?}: expected InvalidParameterException, got {payload}",
            row.case
        );
        let expected = one_validation_error(row.value, row.member, row.pattern);
        assert_eq!(
            error_message(&payload),
            expected,
            "case {:?}: expected {expected:?}, got {:?}",
            row.case,
            error_message(&payload)
        );
    }
}

#[tokio::test]
async fn a_value_the_ascii_shorthand_classes_admit_is_served() {
    let router = router();
    // Every character class `UserPoolNameType` states, read as ASCII: a word character, an
    // ASCII space, and each of `+=,.@-`.
    let names = [
        ("word characters", "pool_name1"),
        ("an ASCII space", "my pool"),
        ("the punctuation the class states", "a+b=c,d.e@f-g"),
    ];
    let mut minted = Vec::new();
    for (case, name) in names {
        let created = ok(&router, "CreateUserPool", &json!({ "PoolName": name })).await;
        let id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id: {created}"))
            .to_string();
        // The pool is READ BACK through the describe, so the create is backed by state rather
        // than by its own answer.
        let read = ok(&router, "DescribeUserPool", &json!({ "UserPoolId": id })).await;
        assert_eq!(
            read["UserPool"]["Name"].as_str(),
            Some(name),
            "case {case:?}: the stored pool carries the name it was created under, got {read}"
        );
        minted.push(id);
    }

    // A member whose expression states the characters it admits itself — `GroupNameType` is
    // `^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$`
    // (`smithy_query(query="shape",shape="GroupNameType")`) — is untouched by the ASCII
    // reading: a group named with ideographs is created.
    let user_pool_id = minted
        .first()
        .expect("the first pool was created")
        .to_string();
    let group = ok(
        &router,
        "CreateGroup",
        &json!({ "UserPoolId": user_pool_id, "GroupName": "テスト用" }),
    )
    .await;
    assert_eq!(
        group["Group"]["GroupName"].as_str(),
        Some("テスト用"),
        "a property class states the letters it admits itself, got {group}"
    );
}

#[tokio::test]
async fn a_refused_create_leaves_no_pool_and_no_app_client_behind() {
    let router = router();
    // The refused creates: a name outside the ASCII reading of each member's class.
    for name in ["テスト用", "Ünïcödé", "pool\u{3000}name"] {
        let (status, payload) = call(&router, "CreateUserPool", &json!({ "PoolName": name })).await;
        assert_eq!(
            status, 400,
            "case {name:?}: the create is refused, got {status} with {payload}"
        );
    }
    let admitted = ok(&router, "CreateUserPool", &json!({ "PoolName": "kept-pool" })).await;
    let user_pool_id = admitted["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {admitted}"))
        .to_string();

    let listed = ok(&router, "ListUserPools", &json!({ "MaxResults": 60 })).await;
    let pools: Vec<&str> = listed["UserPools"]
        .as_array()
        .map(|pools| {
            pools
                .iter()
                .filter_map(|pool| pool["Name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        pools,
        vec!["kept-pool"],
        "the listing reports the pools the admitted creates made and no others, got {listed}"
    );

    for client_name in ["テスト", "クライアント名"] {
        let (status, payload) = call(
            &router,
            "CreateUserPoolClient",
            &json!({ "UserPoolId": user_pool_id, "ClientName": client_name }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {client_name:?}: the create is refused, got {status} with {payload}"
        );
        let expected = one_validation_error(client_name, "clientName", CLIENT_NAME_PATTERN);
        assert_eq!(
            error_message(&payload),
            expected,
            "case {client_name:?}: expected {expected:?}, got {:?}",
            error_message(&payload)
        );
    }

    // The parenthesis the create's published expression admits beside the word characters: a
    // name carrying one is created, so the published class decides the request as well as the
    // clause.
    let created = ok(
        &router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": "My (App)" }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted app client id: {created}"))
        .to_string();
    let read = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientId": client_id }),
    )
    .await;
    assert_eq!(
        read["UserPoolClient"]["ClientName"].as_str(),
        Some("My (App)"),
        "the stored app client carries the name it was created under, got {read}"
    );

    let clients = ok(
        &router,
        "ListUserPoolClients",
        &json!({ "UserPoolId": user_pool_id, "MaxResults": 60 }),
    )
    .await;
    let names: Vec<&str> = clients["UserPoolClients"]
        .as_array()
        .map(|listed| {
            listed
                .iter()
                .filter_map(|client| client["ClientName"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        names,
        vec!["My (App)"],
        "the listing reports the app clients the admitted create made and no others, got \
         {clients}"
    );
}
