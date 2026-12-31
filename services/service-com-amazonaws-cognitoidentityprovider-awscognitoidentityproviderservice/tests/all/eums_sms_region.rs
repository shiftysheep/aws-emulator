// SPDX-License-Identifier: CC0-1.0

//! The REGION a user pool calls Amazon Web Services End User Messaging SMS in,
//! over the wire (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE: "If you omit this parameter, Amazon Cognito uses the same Region as your
//! user pool. You can also set this parameter to your user pool's Region
//! explicitly. Amazon Cognito rejects any other value with an
//! `InvalidParameterException`"
//! (`smithy_query(query="shape",shape="EumsSmsConfigurationType")`, its `Region`
//! member) — so a configuration that names no Region is STORED against the pool's
//! own Region and read back naming it, a configuration that names that Region is
//! stored as sent, and one naming any other Region is refused 400
//! `InvalidParameterException` with the sentence that states the pool's Region and
//! the Region it may name, leaving the stored configuration exactly as it was.
//!
//! The rows span what the rule generalises over, so no row is the rule: whether
//! the configuration names a Region at all, WHICH Region it names (the pool's
//! own, the same Region in another case, two other Regions), the REGION THE POOL
//! IS IN (two of them, so the allowed Region follows the pool rather than one
//! fixed value), the OPERATION the configuration arrives through (the pool's
//! create and its update), and the PATH the stored configuration is read back
//! through (the create's own answer, a read of the pool, and a read after an
//! update that names no configuration at all).

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// Every refusal of the caller this API answers is an HTTP 400.
const REFUSED: u16 = 400;

/// The Region most rows of this suite work in.
const REGION: &str = "us-east-1";

/// A second Region, so the allowed Region is read off the POOL rather than off
/// one fixed value.
const OTHER_REGION: &str = "eu-west-1";

/// The role Amazon Cognito assumes to send through End User Messaging
/// (`EumsSmsConfigurationType.CallerArn`).
const CALLER_ARN: &str = "arn:aws:iam::000000000000:role/eums-caller";

/// One emulator with just this service mounted.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Dispatch `operation` with `body` in `region`, whose credential scope is what
/// decides which Region the call is addressed to.
async fn call(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/cognito-idp/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cognito-idp.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", authorization)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).expect("a JSON body")
    };
    (status, payload)
}

/// Call `operation` in `region`, requiring success.
async fn ok(router: &MultiServiceRouter, region: &str, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, region, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The sentence a configuration naming a Region other than `pool_region` is
/// refused with: fixed text whose variable parts are the pool's Region and the
/// Region that pool may name, which is the same Region.
fn region_refusal(pool_region: &str) -> String {
    format!("Invalid eumsRegion. Allowed EUMS region for {pool_region} is {pool_region}")
}

/// The `SmsConfiguration` `user_pool_id` reports in `region`.
async fn reported_configuration(
    router: &MultiServiceRouter,
    region: &str,
    user_pool_id: &str,
) -> Value {
    let described = ok(
        router,
        region,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    described["UserPool"]["SmsConfiguration"].clone()
}

#[tokio::test]
async fn an_end_user_messaging_configuration_is_stored_against_the_pools_own_region() {
    let router = emulator();

    // (case, the Region the configuration names, the Region the pool is in)
    let rows: Vec<(&str, Option<&str>, &str)> = vec![
        ("no Region at all", None, REGION),
        ("no Region at all, in another Region", None, OTHER_REGION),
        ("the pool's own Region, named", Some(REGION), REGION),
        (
            "the pool's own Region, named in another Region",
            Some(OTHER_REGION),
            OTHER_REGION,
        ),
    ];

    for (index, (case, named, pool_region)) in rows.into_iter().enumerate() {
        let mut sent = json!({ "CallerArn": CALLER_ARN, "ExternalId": "tenant-one" });
        if let Some(named) = named {
            sent["Region"] = json!(named);
        }
        let expected = json!({
            "EumsSms": {
                "CallerArn": CALLER_ARN,
                "ExternalId": "tenant-one",
                "Region": pool_region,
            }
        });

        let created = ok(
            &router,
            pool_region,
            "CreateUserPool",
            &json!({
                "PoolName": format!("eums-region-{index}"),
                "SmsConfiguration": { "EumsSms": sent },
            }),
        )
        .await;
        assert_eq!(
            created["UserPool"]["SmsConfiguration"], expected,
            "case {case:?}: the create must answer the configuration it stored, got {created}"
        );
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {created}"))
            .to_string();
        assert_eq!(
            reported_configuration(&router, pool_region, &user_pool_id).await,
            expected,
            "case {case:?}: a read of the pool must report the same configuration"
        );

        // An update that names no configuration at all asks for no change to the
        // delivery path, so the Region is still there afterwards.
        ok(
            &router,
            pool_region,
            "UpdateUserPool",
            &json!({ "UserPoolId": &user_pool_id }),
        )
        .await;
        assert_eq!(
            reported_configuration(&router, pool_region, &user_pool_id).await,
            expected,
            "case {case:?}: an update naming no configuration must keep the stored one"
        );
    }
}

#[tokio::test]
async fn an_end_user_messaging_region_other_than_the_pools_is_refused() {
    let router = emulator();

    // (case, the Region the configuration names, the Region the pool is in)
    let rows: Vec<(&str, &str, &str)> = vec![
        ("another Region entirely", "us-west-2", REGION),
        ("the Region the other rows' pools are in", OTHER_REGION, REGION),
        (
            "a Region other than the pool's, for a pool elsewhere",
            REGION,
            OTHER_REGION,
        ),
    ];

    for (index, (case, named, pool_region)) in rows.into_iter().enumerate() {
        // A pool the refused UPDATE below addresses, holding a configuration of
        // its own.
        let created = ok(
            &router,
            pool_region,
            "CreateUserPool",
            &json!({
                "PoolName": format!("eums-foreign-{index}"),
                "SmsConfiguration": { "EumsSms": { "CallerArn": CALLER_ARN } },
            }),
        )
        .await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {created}"))
            .to_string();
        let standing = reported_configuration(&router, pool_region, &user_pool_id).await;

        let carried = json!({
            "EumsSms": { "CallerArn": CALLER_ARN, "Region": named }
        });
        let (status, payload) = call(
            &router,
            pool_region,
            "UpdateUserPool",
            &json!({ "UserPoolId": &user_pool_id, "SmsConfiguration": carried.clone() }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                REFUSED,
                "InvalidParameterException",
                region_refusal(pool_region).as_str()
            ),
            "case {case:?}: expected the Region refusal, got {status} with {payload}"
        );
        assert_eq!(
            reported_configuration(&router, pool_region, &user_pool_id).await,
            standing,
            "case {case:?}: a refused update must leave the stored configuration as it was"
        );

        // The same configuration on a CREATE is refused too, and no pool is left
        // behind.
        let before = ok(
            &router,
            pool_region,
            "ListUserPools",
            &json!({ "MaxResults": 60 }),
        )
        .await["UserPools"]
            .as_array()
            .map_or(0, Vec::len);
        let (status, payload) = call(
            &router,
            pool_region,
            "CreateUserPool",
            &json!({
                "PoolName": format!("eums-foreign-create-{index}"),
                "SmsConfiguration": carried,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                REFUSED,
                "InvalidParameterException",
                region_refusal(pool_region).as_str()
            ),
            "case {case:?}: expected the Region refusal on the create, got {status} with {payload}"
        );
        let after = ok(
            &router,
            pool_region,
            "ListUserPools",
            &json!({ "MaxResults": 60 }),
        )
        .await["UserPools"]
            .as_array()
            .map_or(0, Vec::len);
        assert_eq!(
            after, before,
            "case {case:?}: a refused create must store no pool"
        );
    }
}
