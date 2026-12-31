// SPDX-License-Identifier: CC0-1.0

//! WHERE a user pool's Lambda triggers may live, over the wire (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE: a user pool invokes its triggers in its OWN Region, so a pool write
//! naming a trigger function in any other Region is refused 400
//! `InvalidParameterException` with [`CROSS_REGION`] and nothing is written; a
//! function in the pool's own Region is stored and read back. The ARN itself is
//! bounded 20..2048 characters (`ArnType`,
//! `smithy_query(query="shape",shape="LambdaConfigType")`), so a value outside
//! that bound is refused for the bound it missed before any Region is read.
//!
//! The rows span what the rule generalises over, so no row is the rule: the
//! trigger MEMBER the ARN arrives in (a plain trigger and a versioned sender
//! configuration), the Region it names (the pool's own and three others), the
//! LENGTH of the value (one short of the minimum, the minimum itself, one past
//! the maximum), and the OPERATION the configuration arrives through (the pool's
//! create and its update).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::error_wire::{call, error_code, ok, router, REFUSED};

/// The sentence a pool write naming a function outside the pool's Region is
/// refused with.
const CROSS_REGION: &str = "Cross-region lambda functions are not supported";

/// The Region every call of this suite is made in, which is therefore the Region
/// of every pool it creates.
const REGION: &str = "us-east-1";

/// The shortest and the longest a trigger ARN may be: `ArnType` is
/// `@length 20..2048`.
const SHORTEST_ARN: usize = 20;
const LONGEST_ARN: usize = 2048;

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The one-clause validation refusal quoting `value` at `path`.
fn validation_refusal(value: &str, path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// A function ARN of `region`, in the form `ArnType`'s pattern admits.
fn function(region: &str) -> String {
    format!("arn:aws:lambda:{region}:123456789012:function:pool-trigger")
}

/// A function ARN of `region` padded to exactly `length` characters.
fn function_of_length(region: &str, length: usize) -> String {
    let head = format!("arn:aws:lambda:{region}:123456789012:function:");
    format!("{head}{}", "f".repeat(length - head.chars().count()))
}

/// How many pools this store holds.
async fn pool_count(router: &MultiServiceRouter) -> usize {
    let listed = ok(router, "ListUserPools", &json!({ "MaxResults": 60 })).await;
    listed["UserPools"].as_array().map_or(0, Vec::len)
}

/// The `LambdaConfig` `user_pool_id` reports.
async fn reported_triggers(router: &MultiServiceRouter, user_pool_id: &str) -> Value {
    let described = ok(
        router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    described["UserPool"]["LambdaConfig"].clone()
}

#[tokio::test]
async fn a_trigger_function_outside_the_pools_region_is_refused_by_every_pool_write() {
    let router = router();

    // (case, the `LambdaConfig` the write carries, whether it is admitted)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a trigger in the pool's own Region",
            json!({ "DefineAuthChallenge": function(REGION) }),
            true,
        ),
        (
            "a trigger in another Region",
            json!({ "DefineAuthChallenge": function("us-west-2") }),
            false,
        ),
        (
            "another trigger member, in another Region",
            json!({ "PreSignUp": function("eu-west-1") }),
            false,
        ),
        (
            "a versioned sender configuration, in another Region",
            json!({
                "CustomEmailSender": {
                    "LambdaVersion": "V1_0",
                    "LambdaArn": function("ap-northeast-1"),
                },
                "KMSKeyID": format!("arn:aws:kms:{REGION}:123456789012:key/11111111-1111-4111-8111-111111111111"),
            }),
            false,
        ),
        (
            "several triggers, all in the pool's own Region",
            json!({
                "PreSignUp": function(REGION),
                "PostConfirmation": function(REGION),
                "UserMigration": function(REGION),
            }),
            true,
        ),
        (
            "several triggers, one of them elsewhere",
            json!({
                "PreSignUp": function(REGION),
                "PostConfirmation": function("eu-central-1"),
            }),
            false,
        ),
        (
            // The shortest ARN the member admits, whose Region field names a
            // Region no pool of this suite is in.
            "the shortest ARN admitted, naming another Region",
            json!({ "DefineAuthChallenge": "arn:aws:lambda:x:1:f" }),
            false,
        ),
    ];

    for (index, (case, lambda_config, admitted)) in rows.into_iter().enumerate() {
        // The pool's CREATE carries it.
        let before = pool_count(&router).await;
        let answered = call(
            &router,
            "CreateUserPool",
            &json!({
                "PoolName": format!("trigger-region-{index}"),
                "LambdaConfig": lambda_config.clone(),
            }),
        )
        .await;
        if admitted {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: a trigger of the pool's own Region is served, got {} with {}",
                answered.status, answered.payload
            );
            let user_pool_id = answered.payload["UserPool"]["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {}", answered.payload))
                .to_string();
            let reported = reported_triggers(&router, &user_pool_id).await;
            assert_eq!(
                reported, lambda_config,
                "case {case:?}: the pool must report the configuration its create stored, got \
                 {reported}"
            );
        } else {
            assert_eq!(
                (
                    answered.status,
                    error_code(&answered.payload),
                    error_message(&answered.payload)
                ),
                (REFUSED, "InvalidParameterException", CROSS_REGION),
                "case {case:?}: expected the cross-Region refusal, got {} with {}",
                answered.status,
                answered.payload
            );
            assert_eq!(
                pool_count(&router).await,
                before,
                "case {case:?}: a refused create must store no pool"
            );
        }

        // The pool's UPDATE carries it, on a pool that already holds a trigger of
        // its own.
        let held = json!({ "PreSignUp": function(REGION) });
        let created = ok(
            &router,
            "CreateUserPool",
            &json!({
                "PoolName": format!("trigger-region-update-{index}"),
                "LambdaConfig": held.clone(),
            }),
        )
        .await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {created}"))
            .to_string();
        let answered = call(
            &router,
            "UpdateUserPool",
            &json!({ "UserPoolId": &user_pool_id, "LambdaConfig": lambda_config.clone() }),
        )
        .await;
        if admitted {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: the update must be served, got {} with {}",
                answered.status, answered.payload
            );
        } else {
            assert_eq!(
                (
                    answered.status,
                    error_code(&answered.payload),
                    error_message(&answered.payload)
                ),
                (REFUSED, "InvalidParameterException", CROSS_REGION),
                "case {case:?}: expected the cross-Region refusal, got {} with {}",
                answered.status,
                answered.payload
            );
            let reported = reported_triggers(&router, &user_pool_id).await;
            assert_eq!(
                reported, held,
                "case {case:?}: a refused update must leave the pool's triggers standing, got \
                 {reported}"
            );
        }
    }
}

#[tokio::test]
async fn a_trigger_arn_outside_its_modelled_length_is_refused_for_that_bound() {
    let router = router();

    // The rows sit on the published bounds and one step outside each of them.
    let rows: Vec<(&str, String, Option<String>)> = vec![
        (
            "one character short of the minimum",
            "arn:aws:lambda::1:f".to_string(),
            Some(format!(
                "Member must have length greater than or equal to {SHORTEST_ARN}"
            )),
        ),
        (
            "one character past the maximum",
            function_of_length(REGION, LONGEST_ARN + 1),
            Some(format!(
                "Member must have length less than or equal to {LONGEST_ARN}"
            )),
        ),
        (
            // At the maximum the length holds, so the Region is judged instead —
            // and this one is the pool's own, so the write is served.
            "the maximum itself, in the pool's own Region",
            function_of_length(REGION, LONGEST_ARN),
            None,
        ),
    ];

    for (index, (case, arn, requirement)) in rows.into_iter().enumerate() {
        let answered = call(
            &router,
            "CreateUserPool",
            &json!({
                "PoolName": format!("trigger-length-{index}"),
                "LambdaConfig": { "DefineAuthChallenge": &arn },
            }),
        )
        .await;
        match requirement {
            Some(requirement) => assert_eq!(
                (
                    answered.status,
                    error_code(&answered.payload),
                    error_message(&answered.payload)
                ),
                (
                    REFUSED,
                    "InvalidParameterException",
                    validation_refusal(&arn, "lambdaConfig.defineAuthChallenge", &requirement)
                        .as_str()
                ),
                "case {case:?}: expected the bound it missed, got {} with {}",
                answered.status,
                answered.payload
            ),
            None => assert_eq!(
                answered.status, 200,
                "case {case:?}: a value inside the bound is served, got {} with {}",
                answered.status, answered.payload
            ),
        }
    }
}
