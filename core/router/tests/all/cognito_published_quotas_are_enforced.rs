// SPDX-License-Identifier: CC0-1.0

//! Three services and one engine: a limit Amazon Cognito ENFORCES is the number Service
//! Quotas publishes for it.
//!
//! RULE: a limit a service enforces on the account's resources is published in the Service
//! Quotas catalog of that service's own `ServiceCode`, under the code AWS mints for it, so a
//! client that reads its limits before provisioning finds the number the write it is about
//! to make will be judged against — and a write past that number is refused with the error
//! the operation declares for a limit of the resource (`LimitExceededException`), storing
//! nothing. The limit is on the STORED count of the parent resource: another parent admits
//! its own, and deleting a stored child makes room for one more.
//!
//! Only a cross-service suite can pin this: the published quota is the Service Quotas
//! catalog's and the enforcement is each Cognito service's. All three services are mounted on
//! ONE engine, exactly as `core/router/src/lib.rs` mounts them, and the two rules below share
//! that one harness rather than each carrying a copy — this crate's one integration-test
//! target links every service crate of the workspace, so its compiled code has to stay inside
//! the link budget.
//!
//! The rows span what the rule generalises over: two different services and two different
//! `ServiceCode`s, a quota of a USER pool and a quota of an IDENTITY pool, both ways a client
//! reads a quota (the whole listing it enumerates and the single lookup by code), the write
//! that fills the last slot, the write one past it, both operations that carry a
//! configuration (`CreateIdentityPool` and `UpdateIdentityPool`), the same write on a second
//! parent, the write after a delete, and what the store holds after a refusal.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The `X-Amz-Target` prefix Service Quotas routes on (that crate's `OPERATIONS.md`).
const QUOTAS_TARGET_PREFIX: &str = "ServiceQuotasV20190624";

/// The `X-Amz-Target` prefix the user pools service routes on (that crate's
/// `OPERATIONS.md`).
const COGNITO_TARGET_PREFIX: &str = "AWSCognitoIdentityProviderService";

/// The `X-Amz-Target` prefix the identity-pool service routes on (that crate's
/// `OPERATIONS.md`).
const IDENTITY_TARGET_PREFIX: &str = "AWSCognitoIdentityService";

/// The refusal a write past a quota earns, and the status both services answer every client
/// error with.
const LIMIT_EXCEEDED: &str = "LimitExceededException";
const REFUSAL_STATUS: u16 = 400;

/// The highest published count either rule will provision up to, so a quota raised beyond
/// anything a fixture needs fails the test instead of filling the store.
const MOST_CHILDREN_PROVISIONED: usize = 200;

/// All three services on one engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These callers sign nothing, so they must not be refused for it; the credential
        // scope below is what routes each request and names its Region.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_servicequotas_servicequotasv20190624::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice
                ::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_cognitoidentity_awscognitoidentityservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One `awsJson1_1` call, by target prefix and signing name.
    async fn call(
        &self,
        target_prefix: &str,
        signing_name: &str,
        operation: &str,
        body: &Value,
    ) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{target_prefix}.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One call that must succeed.
    async fn ok(
        &self,
        case: &str,
        target_prefix: &str,
        signing_name: &str,
        operation: &str,
        body: &Value,
    ) -> Value {
        let (status, payload) = self.call(target_prefix, signing_name, operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must succeed, got {status} with {payload}"
        );
        payload
    }

    /// One Service Quotas call that must succeed.
    async fn quotas_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        self.ok(case, QUOTAS_TARGET_PREFIX, "servicequotas", operation, body)
            .await
    }

    /// One user-pool call.
    async fn cognito(&self, operation: &str, body: &Value) -> (u16, Value) {
        self.call(COGNITO_TARGET_PREFIX, "cognito-idp", operation, body)
            .await
    }

    /// One user-pool call that must succeed.
    async fn cognito_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        self.ok(case, COGNITO_TARGET_PREFIX, "cognito-idp", operation, body)
            .await
    }

    /// One identity-pool call.
    async fn identity(&self, operation: &str, body: &Value) -> (u16, Value) {
        self.call(IDENTITY_TARGET_PREFIX, "cognito-identity", operation, body)
            .await
    }

    /// One identity-pool call that must succeed.
    async fn identity_ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        self.ok(
            case,
            IDENTITY_TARGET_PREFIX,
            "cognito-identity",
            operation,
            body,
        )
        .await
    }

    /// The published AWS default of one `(ServiceCode, QuotaCode)` pair, checked to be the
    /// adjustable quota of the stated name and to carry a provisionable count.
    async fn published_count(&self, service_code: &str, quota_code: &str, name: &str) -> usize {
        let read = self
            .quotas_ok(
                quota_code,
                "GetAWSDefaultServiceQuota",
                &json!({ "ServiceCode": service_code, "QuotaCode": quota_code }),
            )
            .await;
        let published = read["Quota"].clone();
        assert_eq!(
            published["QuotaName"].as_str(),
            Some(name),
            "case {quota_code:?}: the code must publish that quota, got {published}"
        );
        assert_eq!(
            published["Adjustable"].as_bool(),
            Some(true),
            "case {quota_code:?}: AWS lets an increase be requested for it, got {published}"
        );
        let value = published["Value"]
            .as_f64()
            .unwrap_or_else(|| panic!("the quota carries a numeric Value, got {published}"));
        assert!(
            value >= 1.0 && value <= MOST_CHILDREN_PROVISIONED as f64,
            "case {quota_code:?}: the published count must be provisionable, got {value}"
        );
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let allowed = value as usize;
        allowed
    }

    /// A fresh user pool's minted id.
    async fn pool(&self, name: &str) -> String {
        let created = self
            .cognito_ok(name, "CreateUserPool", &json!({ "PoolName": name }))
            .await;
        created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: a pool carries a minted id, got {created}"))
            .to_string()
    }

    /// `CreateResourceServer` for the resource server at `index` in `user_pool_id`. The
    /// friendly name is spelled for `NameType`'s pattern `^[\w\s+=,.@-]+$`, which the
    /// identifier's own form does not satisfy.
    async fn create_resource_server(&self, user_pool_id: &str, index: usize) -> (u16, Value) {
        self.cognito(
            "CreateResourceServer",
            &json!({
                "UserPoolId": user_pool_id,
                "Identifier": identifier(index),
                "Name": format!("resource server {index:03}"),
            }),
        )
        .await
    }
}

/// The modelled error code an `awsJson1_1` error envelope carries in `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .split('#')
        .next_back()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The `message` an error envelope carries.
fn message(body: &Value) -> &str {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The identifier of the resource server at `index`.
fn identifier(index: usize) -> String {
    format!("https://api-{index:03}.example.test")
}

/// A `CognitoIdentityProviders` list naming `count` Amazon Cognito user pools, each its own
/// pool with its own app client — the provider name form the identity service documents for
/// a user pool (`cognito-idp.<region>.amazonaws.com/<UserPoolId>`).
fn user_pool_providers(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|position| {
                json!({
                    "ProviderName": format!(
                        "cognito-idp.{REGION}.amazonaws.com/{REGION}_quotapool{position:04}"
                    ),
                    "ClientId": format!("client{position:04}"),
                })
            })
            .collect(),
    )
}

/// How many user pool providers a pool reports.
fn configured_providers(pool: &Value) -> usize {
    pool["CognitoIdentityProviders"]
        .as_array()
        .map_or(0, Vec::len)
}

#[tokio::test]
async fn the_published_resource_server_quota_is_the_limit_the_user_pool_enforces() {
    let emulator = Emulator::new();

    // What a client reads before provisioning: the AWS default of the adjustable quota
    // that counts a pool's resource servers.
    let allowed = emulator
        .published_count("cognito-idp", "L-7CDAF993", "Resource servers per user pool")
        .await;

    // Exactly that many creates are served on one pool.
    let user_pool_id = emulator.pool("quota-pool").await;
    for index in 0..allowed {
        let (status, payload) = emulator.create_resource_server(&user_pool_id, index).await;
        assert_eq!(
            status,
            200,
            "case resource server {} of {allowed}: a create inside the quota must be served, \
             got {status} with {payload}",
            index + 1
        );
    }

    // The one past it is refused, with the error the operation declares for a caller
    // past its limit.
    let past = identifier(allowed);
    let (status, payload) = emulator.create_resource_server(&user_pool_id, allowed).await;
    assert_eq!(
        (status, error_code(&payload).as_str()),
        (REFUSAL_STATUS, LIMIT_EXCEEDED),
        "case the create past the quota: expected the published quota to refuse it, got {status} \
         with {payload}"
    );
    assert_eq!(
        message(&payload),
        format!("The limit for user pool resource servers is: {allowed}."),
        "case the create past the quota: the refusal must state the limit it was judged \
         against, got {payload}"
    );

    // And it stored nothing: the pool holds the quota's worth of resource servers, and
    // the identifier the refused create named is not one of them.
    let (status, described) = emulator
        .cognito(
            "DescribeResourceServer",
            &json!({ "UserPoolId": user_pool_id, "Identifier": past }),
        )
        .await;
    assert_eq!(
        (status, error_code(&described).as_str()),
        (REFUSAL_STATUS, "ResourceNotFoundException"),
        "case the refused identifier: it must resolve to no resource server, got {status} with \
         {described}"
    );
    let mut held = 0_usize;
    let mut next: Option<String> = None;
    loop {
        let mut body = json!({ "UserPoolId": user_pool_id, "MaxResults": 50 });
        if let Some(token) = &next {
            body["NextToken"] = json!(token);
        }
        let listed = emulator
            .cognito_ok("the full pool", "ListResourceServers", &body)
            .await;
        held += listed["ResourceServers"]
            .as_array()
            .unwrap_or_else(|| panic!("a listing carries a ResourceServers list, got {listed}"))
            .len();
        // The quota may stand above the modelled page maximum, so the count is the whole
        // listing rather than its first page.
        next = listed["NextToken"].as_str().map(str::to_string);
        if next.is_none() {
            break;
        }
    }
    assert_eq!(
        held, allowed,
        "case the full pool: it must hold the quota's worth of resource servers, got {held}"
    );

    // The limit is on ONE pool's stored count: a second pool admits its own.
    let other_pool = emulator.pool("second-quota-pool").await;
    let (status, payload) = emulator.create_resource_server(&other_pool, 0).await;
    assert_eq!(
        status, 200,
        "case another pool: the quota is per pool, so its first create must be served, got \
         {status} with {payload}"
    );

    // ... and on the STORED count rather than on how many creates were made: deleting one
    // makes room for one more.
    emulator
        .cognito_ok(
            "making room",
            "DeleteResourceServer",
            &json!({ "UserPoolId": user_pool_id, "Identifier": identifier(0) }),
        )
        .await;
    let (status, payload) = emulator.create_resource_server(&user_pool_id, allowed).await;
    assert_eq!(
        status, 200,
        "case after a delete: the freed slot must admit a create, got {status} with {payload}"
    );
}

#[tokio::test]
async fn the_published_user_pool_provider_quota_is_the_limit_the_identity_pool_enforces() {
    let emulator = Emulator::new();
    const SERVICE_CODE: &str = "cognito-identity";
    const QUOTA_CODE: &str = "L-14403AD5";
    // The name AWS publishes that quota under, as the recorded default-quota listing of this
    // service code states it.
    const QUOTA_NAME: &str = "User pool providers per identity pool";

    // The first way a client reads its limits: the whole published catalog of the service
    // code, which is what it enumerates when it holds no code of its own.
    let listing = emulator
        .quotas_ok(
            "the published catalog",
            "ListAWSDefaultServiceQuotas",
            &json!({ "ServiceCode": SERVICE_CODE, "MaxResults": 100 }),
        )
        .await;
    let rows = listing["Quotas"]
        .as_array()
        .unwrap_or_else(|| panic!("a listing carries a Quotas list, got {listing}"))
        .clone();
    let listed = rows
        .iter()
        .find(|quota| quota["QuotaName"].as_str() == Some(QUOTA_NAME))
        .unwrap_or_else(|| {
            panic!(
                "case {QUOTA_NAME:?}: the listing of {SERVICE_CODE} must publish it, got {rows:?}"
            )
        })
        .clone();
    assert_eq!(
        listed["QuotaCode"].as_str(),
        Some(QUOTA_CODE),
        "case {QUOTA_NAME:?}: it must be keyed on the code AWS mints for it, got {listed}"
    );

    // The second way: the single lookup by that code, which has to answer the same record,
    // and whose published count is what the writes below are judged against.
    let allowed = emulator
        .published_count(SERVICE_CODE, QUOTA_CODE, QUOTA_NAME)
        .await;
    let read = emulator
        .quotas_ok(
            "the single lookup",
            "GetAWSDefaultServiceQuota",
            &json!({ "ServiceCode": SERVICE_CODE, "QuotaCode": QUOTA_CODE }),
        )
        .await;
    assert_eq!(
        read["Quota"], listed,
        "case {QUOTA_CODE:?}: the single read must answer the record the listing carries, got {}",
        read["Quota"]
    );

    // A create naming exactly that many providers is served, and the pool reports them all.
    let created = emulator
        .identity_ok(
            "a create at the quota",
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": "provider-quota-pool",
                "AllowUnauthenticatedIdentities": false,
                "CognitoIdentityProviders": user_pool_providers(allowed),
            }),
        )
        .await;
    assert_eq!(
        configured_providers(&created),
        allowed,
        "case a create at the quota: the pool must hold every provider it was created with, \
         got {created}"
    );
    let identity_pool_id = created["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("a created pool carries an id, got {created}"))
        .to_string();

    // One provider past the quota is refused, on the create that mints a pool and on the
    // update that reconfigures one, and neither stores anything.
    let past = user_pool_providers(allowed + 1);
    let writes = [
        (
            "a create past the quota",
            "CreateIdentityPool",
            json!({
                "IdentityPoolName": "provider-quota-overflow",
                "AllowUnauthenticatedIdentities": false,
                "CognitoIdentityProviders": past.clone(),
            }),
        ),
        (
            "an update past the quota",
            "UpdateIdentityPool",
            json!({
                "IdentityPoolId": &identity_pool_id,
                "IdentityPoolName": "provider-quota-pool",
                "AllowUnauthenticatedIdentities": false,
                "CognitoIdentityProviders": past.clone(),
            }),
        ),
    ];
    for (case, operation, request) in writes {
        let (status, payload) = emulator.identity(operation, &request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (REFUSAL_STATUS, LIMIT_EXCEEDED),
            "case {case:?}: expected the published quota to refuse it, got {status} with \
             {payload}"
        );
        assert_eq!(
            message(&payload),
            format!("Cognito Sign In Providers per Identity pool limit of {allowed} reached."),
            "case {case:?}: the refusal must state the limit it was judged against, got {payload}"
        );
    }

    // The refused update left the pool exactly as it was.
    let described = emulator
        .identity_ok(
            "the pool after the refusals",
            "DescribeIdentityPool",
            &json!({ "IdentityPoolId": &identity_pool_id }),
        )
        .await;
    assert_eq!(
        configured_providers(&described),
        allowed,
        "case the pool after the refusals: a refused write must leave the stored providers \
         alone, got {described}"
    );

    // And the refused create minted nothing: no pool of the account answers to its name.
    let pools = emulator
        .identity_ok(
            "the account's pools",
            "ListIdentityPools",
            &json!({ "MaxResults": 60 }),
        )
        .await;
    let minted = pools["IdentityPools"]
        .as_array()
        .unwrap_or_else(|| panic!("a listing carries IdentityPools, got {pools}"))
        .iter()
        .any(|pool| pool["IdentityPoolName"] == json!("provider-quota-overflow"));
    assert!(
        !minted,
        "case a create past the quota: it must store no pool, got {pools}"
    );
}
