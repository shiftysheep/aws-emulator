// SPDX-License-Identifier: CC0-1.0

//! The refusal a user pool's CUSTOM ATTRIBUTE quota is reported with, over the
//! wire (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE: a user pool holds at most 50 custom attributes (Amazon Cognito
//! Developer Guide, "Quotas in Amazon Cognito"), and a write that would take it
//! past that quota is refused 400 `InvalidParameterException` with
//! [`QUOTA_MESSAGE`] — fixed text whose only variable part is the quota, and
//! which names neither the pool nor the attributes the request carried.
//!
//! `AddCustomAttributes` is the write that reaches it: the `Schema` of a create
//! is itself `@length 0..50`
//! (`smithy_query(query="operation",operation="CreateUserPool")`), so a longer
//! schema is refused for that bound before any handler sees it.
//!
//! The rows span what the rule generalises over, so no row is the rule: how FULL
//! the pool already is (empty, one short of the quota, exactly at it), how far
//! past the quota the request reaches (one attribute and a whole request of
//! them), and how many requests the attributes arrive in.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_wire::{call, error_code, ok, router, REFUSED};

/// The quota and the sentence it is reported with.
const CUSTOM_ATTRIBUTE_QUOTA: usize = 50;
const QUOTA_MESSAGE: &str = "Cannot have more than 50 custom attributes defined in schema";

/// The most attributes one `AddCustomAttributes` request may carry:
/// `CustomAttributesListType` is `@length 1..25`
/// (`smithy_query(query="operation",operation="AddCustomAttributes")`).
const LARGEST_ADD: usize = 25;

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A pool holding `custom` custom attributes already, added in requests of at
/// most [`LARGEST_ADD`]. Answers its minted `UserPoolId`.
async fn pool_holding(router: &MultiServiceRouter, name: &str, custom: usize) -> String {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let mut added = 0;
    while added < custom {
        let batch = LARGEST_ADD.min(custom - added);
        let requested: Vec<Value> = (added..added + batch)
            .map(|index| json!({ "Name": format!("held{index}") }))
            .collect();
        ok(
            router,
            "AddCustomAttributes",
            &json!({ "UserPoolId": &user_pool_id, "CustomAttributes": requested }),
        )
        .await;
        added += batch;
    }
    user_pool_id
}

#[tokio::test]
async fn the_custom_attribute_quota_is_reported_with_one_sentence_by_every_write() {
    let router = router();

    // (case, how many custom attributes the pool already holds, how many the
    // request adds, whether it fits)
    let rows: [(&str, usize, usize, bool); 5] = [
        ("an empty pool taking the whole quota", 0, CUSTOM_ATTRIBUTE_QUOTA, true),
        (
            "one short of the quota, taking the last slot",
            CUSTOM_ATTRIBUTE_QUOTA - 1,
            1,
            true,
        ),
        (
            "one short of the quota, taking two",
            CUSTOM_ATTRIBUTE_QUOTA - 1,
            2,
            false,
        ),
        ("a full pool taking one more", CUSTOM_ATTRIBUTE_QUOTA, 1, false),
        (
            "a full pool taking a whole request more",
            CUSTOM_ATTRIBUTE_QUOTA,
            LARGEST_ADD,
            false,
        ),
    ];

    for (index, (case, held, adding, fits)) in rows.into_iter().enumerate() {
        let user_pool_id = pool_holding(&router, &format!("quota-message-{index}"), held).await;
        // The add is split into requests of at most the modelled maximum, and the
        // LAST one is the one the quota judges.
        let mut appended = 0;
        while appended < adding {
            let batch = LARGEST_ADD.min(adding - appended);
            let requested: Vec<Value> = (appended..appended + batch)
                .map(|slot| json!({ "Name": format!("new{index}x{slot}") }))
                .collect();
            appended += batch;
            let answered = call(
                &router,
                "AddCustomAttributes",
                &json!({ "UserPoolId": &user_pool_id, "CustomAttributes": requested }),
            )
            .await;
            if fits {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?}: an add that fits the quota is served, got {} with {}",
                    answered.status, answered.payload
                );
            } else {
                assert_eq!(
                    (
                        answered.status,
                        error_code(&answered.payload),
                        error_message(&answered.payload)
                    ),
                    (REFUSED, "InvalidParameterException", QUOTA_MESSAGE),
                    "case {case:?}: expected the quota sentence, got {} with {}",
                    answered.status,
                    answered.payload
                );
            }
        }
    }
}
