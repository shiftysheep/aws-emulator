// SPDX-License-Identifier: CC0-1.0

//! The wire harness every suite in this crate shares.
//!
//! Every assertion goes over the wire: an awsJson1_0 `POST /` with
//! `X-Amz-Target: VerifiedPermissions.<Operation>`, dispatched through the same
//! `MultiServiceRouter` the emulator binary serves, over ONE shared engine — so a
//! write made by one request is only visible to the next if it really reached
//! state.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_verifiedpermissions_verifiedpermissions as service;

/// The region every request this harness sends is SIGNED for. The emulator reads
/// it out of the SigV4 credential scope, and a minted regional ARN names it, so
/// the header below and a suite's ARN expectation share this one constant rather
/// than repeating a literal that could drift.
pub const SIGNING_REGION: &str = "us-east-1";

/// A router serving this service — the Amazon Cognito user-pool service it resolves
/// pool references against, and the KMS service it resolves key references against —
/// over a fresh shared engine.
pub fn router() -> MultiServiceRouter {
    router_with_engine().0
}

/// The same router, plus the engine it was built on — for a suite that has to
/// read or seed state no served request can reach. `router()` delegates here so
/// there is ONE place that decides how the harness is wired.
///
/// It serves this service, the Amazon Cognito user-pool service AND the KMS service,
/// over one shared engine, which is how the emulator's own binary wires them: an
/// identity source references a user pool, so this service RESOLVES that reference
/// against the user-pool service's state, and an authorization call that takes its
/// principal from a token that pool issued verifies the token against the key set the
/// pool publishes. A policy store's `encryptionSettings` likewise references a KMS key,
/// which only the service that owns keys can resolve to the key's own ARN. Mounting all
/// three here is what lets a suite reference a pool and a key that really exist, with
/// really signed tokens.
pub fn router_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_verifiedpermissions_verifiedpermissions::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// Call one operation and return `(http status, parsed body)`.
///
/// Signed for [`SIGNING_REGION`]; [`call_in`] is the same call for a suite that
/// chooses the region.
pub async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    call_in(router, SIGNING_REGION, operation, body).await
}

/// Call one operation with the request SIGNED for `region`, and return
/// `(http status, parsed body)`.
///
/// The region is read out of the SigV4 credential scope, and it is the scope a
/// policy store ALIAS lives in — an alias name is unique within an account and
/// Region — so a suite about that scope addresses each request to the region it
/// means. An EMPTY `region` sends no `authorization` header at all, which is how
/// a suite exercises a request that names no region; the service then falls back
/// to its own default. Every request this test crate sends to this service is
/// shaped here, once.
pub async fn call_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("VerifiedPermissions.{operation}"));
    if !region.is_empty() {
        request = request.header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIAEXAMPLE/20260101/{region}/verifiedpermissions/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0"
            ),
        );
    }
    let request = request
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("a test request body always serializes"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Call one operation, requiring success, and return the parsed body.
pub async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(status, 200, "{operation} failed: {parsed}");
    parsed
}

/// [`call_in`], requiring success, and returning the parsed body.
pub async fn ok_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = call_in(router, region, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} signed for {region} failed: {parsed}"
    );
    parsed
}

/// Create a store with the given validation `mode` and return its
/// `policyStoreId`. The ONE store-creation helper this test crate has; every
/// suite reaches a store through it.
pub async fn store_with_mode(router: &MultiServiceRouter, mode: &str) -> String {
    store_with_mode_in(router, SIGNING_REGION, mode).await
}

/// The same, signed for `region`.
pub async fn store_with_mode_in(router: &MultiServiceRouter, region: &str, mode: &str) -> String {
    let created = ok_in(
        router,
        region,
        "CreatePolicyStore",
        &json!({ "validationSettings": { "mode": mode } }),
    )
    .await;
    created["policyStoreId"]
        .as_str()
        .expect("policyStoreId is required on the CreatePolicyStore response")
        .to_string()
}

/// Create a store with validation mode `OFF` and return its `policyStoreId`.
pub async fn store_with_validation_off(router: &MultiServiceRouter) -> String {
    store_with_mode(router, "OFF").await
}

/// The same, signed for `region`.
pub async fn store_with_validation_off_in(router: &MultiServiceRouter, region: &str) -> String {
    store_with_mode_in(router, region, "OFF").await
}

/// Call one Amazon Cognito user-pool operation, requiring success, and return the parsed
/// body. That service speaks awsJson1_1 under its own target prefix and is reached over
/// the SAME router, so a pool a suite builds here is the pool this service's identity
/// sources reference.
pub async fn cognito(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    cognito_in(router, SIGNING_REGION, operation, body).await
}

/// The same call, signed for `region`: a user pool belongs to the region its
/// creating request was signed for, and its id names that region, so a suite
/// about which pools a policy store can reference seeds each one in the region it
/// is supposed to live in.
///
/// Addressed at that service's own published AWS host, which is the caller that
/// resolves AWS's hostnames; [`cognito_at`] is the same call for a suite that
/// chooses which endpoint of this emulator the request reaches.
pub async fn cognito_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    cognito_at(
        router,
        &format!("cognito-idp.{region}.amazonaws.com"),
        region,
        operation,
        body,
    )
    .await
}

/// The same call ADDRESSED at `endpoint` — the `host[:port]` the client dialled —
/// signed for `region`, requiring success, and returning the parsed body.
///
/// Which address a request reached this emulator at is part of what a user pool
/// stores: the URLs a pool publishes for a client to fetch later have to lead back
/// to the emulator that client reached, so a suite about those URLs chooses the
/// endpoint each pool is created through. Every request this test crate sends to
/// the user-pool service is shaped here, once.
pub async fn cognito_at(
    router: &MultiServiceRouter,
    endpoint: &str,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", endpoint)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIAEXAMPLE/20260101/{region}/cognito-idp/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("a test request body always serializes"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(status, 200, "{operation} failed: {parsed}");
    parsed
}

/// Call one KMS operation, requiring success, and return the parsed body. KMS speaks
/// awsJson1_1 under its own target prefix and is reached over the SAME router, so a key
/// or an alias a suite creates here is the key this service's policy stores reference.
pub async fn kms(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    kms_in(router, SIGNING_REGION, operation, body).await
}

/// The same call at `region`'s KMS endpoint: a KMS key is a REGIONAL resource, so which
/// key an identifier names is asked of the Region that holds it, and a suite that is
/// about the Region a key reference is resolved in seeds each key where it belongs.
pub async fn kms_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("kms.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("TrentService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIAEXAMPLE/20260101/{region}/kms/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("a test request body always serializes"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(status, 200, "KMS {operation} in {region} failed: {parsed}");
    parsed
}

/// Seed ONE identity source straight into `store_id`'s state, and return the id
/// it was minted under.
///
/// A policy store holds ONE identity source through `CreateIdentitySource` (the
/// published quota `MAX_IDENTITY_SOURCES_PER_STORE`), so a suite whose rule needs
/// a store holding SEVERAL — a paging or filtering rule over the listing, or
/// which of several sources for one issuer reads a presented token — reaches that
/// state here instead of through the create path. This is the ONE place this test
/// crate shapes such a record, so the seeds cannot drift from the field set
/// `CreateIdentitySource` writes; what each suite supplies is the provider
/// description and the entity type, which is what its rows vary.
pub fn seed_identity_source(
    engine: &Arc<engine::InMemoryEngine>,
    store_id: &str,
    principal_entity_type: &str,
    configuration: service::state::IdentitySourceConfiguration,
) -> String {
    let state = engine.state::<service::ComAmazonawsVerifiedpermissionsVerifiedpermissionsState>();
    let mut state = state.lock();
    let store = state
        .policy_stores
        .get_mut(store_id)
        .expect("the store the suite created is in state");
    let identity_source_id = store.mint_identity_source_id();
    let stamped = service::state::now();
    store.identity_sources.insert(
        identity_source_id.clone(),
        service::state::IdentitySource {
            identity_source_id: identity_source_id.clone(),
            policy_store_id: store_id.to_string(),
            principal_entity_type: principal_entity_type.to_string(),
            created_date: stamped,
            last_updated_date: stamped,
            configuration,
        },
    );
    identity_source_id
}

/// A Cognito user-pool provider description as [`seed_identity_source`] takes it:
/// the pool `pool_id` of [`SIGNING_REGION`], accepting `client_ids` and mapping
/// its groups to `group_entity_type`.
pub fn seeded_cognito_source(
    pool_id: &str,
    client_ids: &[&str],
    group_entity_type: &str,
) -> service::state::IdentitySourceConfiguration {
    service::state::IdentitySourceConfiguration::CognitoUserPool(
        service::state::CognitoUserPoolSource {
            user_pool_arn: user_pool_arn(SIGNING_REGION, pool_id),
            user_pool_id: pool_id.to_string(),
            region: SIGNING_REGION.to_string(),
            client_ids: client_ids.iter().map(|id| (*id).to_string()).collect(),
            group_entity_type: group_entity_type.to_string(),
        },
    )
}

/// An OpenID Connect provider description that processes the IDENTITY token,
/// as [`seed_identity_source`] takes it.
pub fn seeded_oidc_identity_token_source(
    issuer: &str,
    entity_id_prefix: Option<&str>,
    principal_id_claim: &str,
    client_ids: &[&str],
) -> service::state::IdentitySourceConfiguration {
    service::state::IdentitySourceConfiguration::OpenIdConnect(
        service::state::OpenIdConnectSource {
            issuer: issuer.to_string(),
            entity_id_prefix: entity_id_prefix.map(str::to_string),
            group_configuration: None,
            token_selection: service::state::OpenIdConnectTokens::IdentityToken {
                principal_id_claim: principal_id_claim.to_string(),
                client_ids: client_ids.iter().map(|id| (*id).to_string()).collect(),
            },
        },
    )
}

/// A JSON object as an ordered `String -> String` map, so two tag sets compare
/// regardless of wire order. An absent member (`Null`) and `{}` both map to the
/// empty map, so a suite that cares about the DIFFERENCE between those two
/// asserts on the raw member instead.
pub fn as_map(value: &Value) -> BTreeMap<String, String> {
    value
        .as_object()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|(key, value)| (key, value.as_str().unwrap_or_default().to_string()))
        .collect()
}

/// The tag set `ListTagsForResource` reports for `arn`, as an ordered map. The
/// ONE tag-reading helper this test crate has; every suite reaches a persisted
/// tag set through it.
pub async fn listed_tags(router: &MultiServiceRouter, arn: &str) -> BTreeMap<String, String> {
    let body = ok(
        router,
        "ListTagsForResource",
        &json!({ "resourceArn": arn }),
    )
    .await;
    as_map(&body["tags"])
}

/// The error code an awsJson1_0 fault carries in `__type`, without its namespace.
pub fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// A Cognito user pool ARN in the one account this emulator presents
/// (`engine::emulator_account_id`), for `region` and `pool`. The ONE pool-ARN
/// helper this test crate has, so every suite shapes a pool ARN the same way.
pub fn user_pool_arn(region: &str, pool: &str) -> String {
    format!(
        "arn:aws:cognito-idp:{region}:{}:userpool/{pool}",
        engine::emulator_account_id()
    )
}

/// Create an Amazon Cognito user pool named `name` through the user-pool service
/// mounted on the same engine, and return the id it MINTED.
///
/// An identity source can only reference a user pool that exists, so a suite that
/// creates one seeds its pool here instead of inventing a pool id: the id is the
/// one the service that owns pools generated, which is what makes the reference
/// resolvable. The ONE pool-seeding helper this test crate has.
pub async fn user_pool(router: &MultiServiceRouter, name: &str) -> String {
    user_pool_in(router, SIGNING_REGION, name).await
}

/// The same, in `region`: the id a pool is minted with names the region it was
/// created in, and an identity source can only reference a pool in its policy
/// store's own region, so the region a pool is seeded in is part of what a suite
/// chooses.
pub async fn user_pool_in(router: &MultiServiceRouter, region: &str, name: &str) -> String {
    user_pool_at(
        router,
        &format!("cognito-idp.{region}.amazonaws.com"),
        region,
        name,
    )
    .await
}

/// The same, created through a request ADDRESSED at `endpoint` — the `host[:port]`
/// a client dialled this emulator at ([`cognito_at`]).
///
/// The endpoint is part of what the pool stores: it is the address the pool
/// publishes its OpenID Connect documents on, and so the authority every URL a
/// reader of that pool reports has to carry. A suite about those URLs chooses the
/// endpoint each pool is created through; every other suite takes the published
/// AWS host through [`user_pool_in`].
pub async fn user_pool_at(
    router: &MultiServiceRouter,
    endpoint: &str,
    region: &str,
    name: &str,
) -> String {
    cognito_at(
        router,
        endpoint,
        region,
        "CreateUserPool",
        &json!({ "PoolName": name }),
    )
    .await["UserPool"]["Id"]
        .as_str()
        .expect("a minted user pool id")
        .to_string()
}

/// Delete an Amazon Cognito user pool through the service that OWNS user pools,
/// so a reference to it resolves to nothing afterwards: a suite about what a
/// reference to a pool that stopped existing does drives the deletion through
/// the same wire its creation went through.
pub async fn delete_user_pool(router: &MultiServiceRouter, pool: &str) {
    cognito(router, "DeleteUserPool", &json!({ "UserPoolId": pool })).await;
}

/// An identity-source `Configuration` naming the Amazon Cognito user pool `arn`,
/// as `CreateIdentitySource` carries it — the union arm every suite that writes a
/// user pool source needs, shaped once here.
pub fn cognito_provider(arn: &str) -> Value {
    json!({ "cognitoUserPoolConfiguration": { "userPoolArn": arn } })
}

/// The `(path, message)` pairs a fault's `fieldList` carries, in the order the
/// response carries them. A fault that carries none maps to the empty list.
pub fn field_list(body: &Value) -> Vec<(String, String)> {
    body.get("fieldList")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|field| {
            (
                field["path"].as_str().unwrap_or_default().to_string(),
                field["message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The `message` an awsJson1_0 fault carries. The modelled member is `message`;
/// `Message` is accepted too, so an assertion is about the TEXT rather than
/// about which spelling the protocol layer emitted.
pub fn fault_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}
