// SPDX-License-Identifier: CC0-1.0

//! The RESOURCE-OWNER SCOPE a read may be addressed at, end to end over HTTP through the same
//! router the emulator serves with.
//!
//! The rule under test, over every operation whose input binds the member rather than the one
//! recorded request: a read addressed at an owner account the caller is not entitled to is
//! refused by the door in FRONT of this service — HTTP 401, the wire code the door names in
//! `x-amzn-errortype`, and the one fixed sentence `Unauthorized` under the body's lowercase
//! `message` — rather than answered about the member's own form (400) or about the resource it
//! named (404). The scope is authorized AHEAD of member-level validation, so a request whose
//! other members are themselves malformed earns that same refusal and no constraint clause.
//!
//! This emulator presents one account, so that account's id is the one scope a caller may read
//! and every other value is refused.
//!
//! The rows differ along the FORM of the value (a twelve-digit account that is not this one, too
//! few digits, too many, characters that are not digits at all, no value at all), along the
//! operation (a product read, a page read, an API-page read and both listings beneath a product),
//! along where the rest of the request is well formed or not, and along whether the resource the
//! request names exists.

use serde_json::{json, Value};

use crate::product_harness::{encode, Answer, Emulator, ACCOUNT_ID};

/// The front door's refusal of a call it will not act for: the status, the wire code in the
/// header `restJson1` resolves an error shape from, and the one fixed sentence. No shape of this
/// model declares that code — the layer that states the refusal is not the service.
const UNAUTHORIZED: (u16, &str, &str) = (401, "UnauthorizedException", "Unauthorized");

/// Values `resourceOwnerAccountId` may carry that name no account this caller may read, each
/// differing in form. `AccountId` is `@pattern ^[0-9]{12}$`
/// (`smithy_query(query="shape", shape="AccountId")`), so the rows span both sides of it: ids the
/// pattern admits and values it does not.
const SCOPES_OF_ANOTHER_ACCOUNT: &[(&str, &str)] = &[
    ("another twelve-digit account", "111111111111"),
    ("the highest twelve-digit account", "999999999999"),
    ("this account's id but for its last digit", "000000000001"),
    ("one digit too few", "12345678901"),
    ("one digit too many", "1234567890123"),
    ("characters that are not digits", "not-an-account"),
    ("the member bound with no value at all", ""),
];

/// Assert `answer` is the door's refusal, and nothing of the service's own envelope.
fn assert_unauthorized(case: &str, answer: &Answer) {
    let (status, code, message) = UNAUTHORIZED;
    assert_eq!(
        (answer.status, answer.error_type.as_str(), answer.message()),
        (status, code, message),
        "case {case:?}: expected the front door's refusal, got {} {:?} with {:?}",
        answer.status,
        answer.error_type,
        answer.body
    );
    assert_eq!(
        answer.body,
        json!({"message": message}),
        "case {case:?}: the refusal carries the sentence and nothing else, got {:?}",
        answer.body
    );
}

/// Every operation whose input the model binds `resourceOwnerAccountId` on refuses a scope this
/// caller is not entitled to with the door's own 401, whatever form that value takes.
#[tokio::test]
async fn a_read_scoped_to_another_account_is_unauthorized() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Scoped reads").await;
    let (page_id, _page_arn) = emulator.page_with_title(&product_id, "Overview").await;

    // (operation, the path it is addressed at) — every route whose input declares the member
    // (`smithy_query(query="operation", operation="GetProduct,GetProductPage,GetProductApiPage,ListProductPages,ListProductApiPages")`).
    let routes: Vec<(&str, String)> = vec![
        ("GetProduct", format!("/products/{}", encode(&product_id))),
        (
            "GetProductPage",
            format!(
                "/products/{}/productpages/{}",
                encode(&product_id),
                encode(&page_id)
            ),
        ),
        (
            "GetProductApiPage",
            format!(
                "/products/{}/apipages/{}",
                encode(&product_id),
                encode("ap00000001")
            ),
        ),
        (
            "ListProductPages",
            format!("/products/{}/productpages", encode(&product_id)),
        ),
        (
            "ListProductApiPages",
            format!("/products/{}/apipages", encode(&product_id)),
        ),
    ];

    for (operation, path) in &routes {
        for (form, scope) in SCOPES_OF_ANOTHER_ACCOUNT {
            let case = format!("{operation} scoped to {form}");
            let answer = emulator
                .call(
                    "GET",
                    &format!("{path}?resourceOwnerAccountId={}", encode(scope)),
                    &Value::Null,
                )
                .await;
            assert_unauthorized(&case, &answer);
        }
    }

    // Refusing wrote nothing: the product and its page still read exactly as before.
    let read = emulator.get_product(&product_id).await;
    assert_eq!(
        (read.status, read.string("productId")),
        (200, product_id.as_str()),
        "the product must still read after the refusals, got {} with {:?}",
        read.status,
        read.body
    );
    let page = emulator.get_product_page(&product_id, &page_id).await;
    assert_eq!(
        (page.status, page.string("productPageId")),
        (200, page_id.as_str()),
        "the page must still read after the refusals, got {} with {:?}",
        page.status,
        page.body
    );
}

/// The scope is authorized AHEAD of every member-level requirement: a read whose other members
/// break the constraints the model declares on them is still the door's 401, never a constraint
/// clause.
#[tokio::test]
async fn an_unauthorized_scope_is_refused_ahead_of_member_validation() {
    let emulator = Emulator::new();

    // (case, the path, whose own members break a constraint the model declares)
    let malformed: Vec<(&str, String)> = vec![
        (
            "a productId outside its pattern",
            format!("/products/{}", encode("ABCDEFGHIJ")),
        ),
        (
            "a productId below its length floor",
            format!("/products/{}", encode("abc")),
        ),
        (
            "a productPageId outside its pattern",
            format!("/products/aaaaaaaaaa/productpages/{}", encode("PAGE_ID")),
        ),
        (
            "a maxResults past its range ceiling",
            "/products/aaaaaaaaaa/productpages?maxResults=101".to_string(),
        ),
    ];

    for (case, path) in &malformed {
        let joiner = if path.contains('?') { '&' } else { '?' };
        let answer = emulator
            .call(
                "GET",
                &format!("{path}{joiner}resourceOwnerAccountId=111111111111"),
                &Value::Null,
            )
            .await;
        assert_unauthorized(case, &answer);
        assert!(
            !answer.message().contains("validation error"),
            "case {case:?}: the door states no constraint clause, got {:?}",
            answer.message()
        );
    }

    // Without the unauthorized scope the very same requests are refused on their own members, so
    // what the rows above assert is the ORDER of the two stages and not a blanket 401.
    for (case, path) in &malformed {
        let answer = emulator.call("GET", path, &Value::Null).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: without a scope the member's own requirement is refused, got {} \
             with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "BadRequestException",
            "case {case:?}: expected the modelled client-input error, got {:?}",
            answer.body
        );
    }
}

/// The other side of the rule: the account this emulator presents is a scope its caller may
/// read, and an operation whose input binds no such member is not scoped at all.
#[tokio::test]
async fn the_callers_own_scope_is_read_and_an_unbound_parameter_is_not_a_scope() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Own scope").await;
    let (page_id, _page_arn) = emulator.page_with_title(&product_id, "Overview").await;

    // (case, the path, the member a served answer reports — `None` where the answer is not a
    // 200: `ListProductPages` is still a scaffold (501) and no operation mints a product API
    // page yet (404), and what this row asserts is that the DOOR did not refuse the call.)
    let own: Vec<(&str, String, Option<&str>)> = vec![
        (
            "GetProduct",
            format!("/products/{}", encode(&product_id)),
            Some("productId"),
        ),
        (
            "GetProductPage",
            format!(
                "/products/{}/productpages/{}",
                encode(&product_id),
                encode(&page_id)
            ),
            Some("productPageId"),
        ),
        (
            "ListProductApiPages",
            format!("/products/{}/apipages", encode(&product_id)),
            Some("items"),
        ),
        (
            "ListProductPages",
            format!("/products/{}/productpages", encode(&product_id)),
            None,
        ),
        (
            "GetProductApiPage",
            format!(
                "/products/{}/apipages/{}",
                encode(&product_id),
                encode("ap00000001")
            ),
            None,
        ),
    ];

    for (case, path, member) in &own {
        let answer = emulator
            .call(
                "GET",
                &format!("{path}?resourceOwnerAccountId={ACCOUNT_ID}"),
                &Value::Null,
            )
            .await;
        match member {
            Some(member) => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: this account's own scope must be read, got {} with {:?}",
                    answer.status, answer.body
                );
                assert!(
                    !answer.body[*member].is_null(),
                    "case {case:?}: the answer must report {member}, got {:?}",
                    answer.body
                );
            }
            None => {
                let (status, code, _message) = UNAUTHORIZED;
                assert_ne!(
                    (answer.status, answer.error_type.as_str()),
                    (status, code),
                    "case {case:?}: this account's own scope must reach the service, got {:?}",
                    answer.body
                );
            }
        }
    }

    // `ListProducts` scopes by `resourceOwner`, not by an account id: the model binds no
    // `resourceOwnerAccountId` on it, so a parameter of that name is no scope and is ignored
    // exactly as the protocol ignores it.
    let listed = emulator
        .list_products("resourceOwnerAccountId=111111111111")
        .await;
    assert_eq!(
        listed.status, 200,
        "a parameter the operation's input does not bind is not a scope, got {} with {:?}",
        listed.status, listed.body
    );
    assert_eq!(
        listed.item_ids(),
        vec![product_id],
        "the listing must still report this account's products, got {:?}",
        listed.body
    );
}
