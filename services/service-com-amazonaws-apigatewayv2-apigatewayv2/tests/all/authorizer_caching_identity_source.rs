// SPDX-License-Identifier: CC0-1.0

//! What an authorizer that switches RESULT CACHING on has to name beside it.
//!
//! The rule these cases assert, one level above the recorded case (a `REQUEST` authorizer
//! created with a one-second TTL and no identity source):
//!
//! > **An authorizer may enable caching only if it names something to key the cache by.**
//! > A TTL greater than zero is what switches caching on — "If it is greater than 0, API
//! > Gateway caches authorizer responses" (`Authorizer$AuthorizerResultTtlInSeconds`) — and
//! > what an entry is held under is what the authorizer reads of the request: "identity
//! > sources are also used as the cache key when caching is enabled"
//! > (`Authorizer$IdentitySource`). So a write that leaves an authorizer caching with an
//! > `IdentitySource` that names nothing is refused 400 `BadRequestException` with the
//! > sentence `Identity source must be set if authorizer caching is enabled (TTL is greater
//! > than 0)`, by every writer of an authorizer, and nothing is written: a refused create
//! > leaves the api holding no such authorizer, and a refused patch leaves the stored record
//! > exactly as it was. A TTL of zero, and no TTL at all, ask for no caching and need no key.
//!
//! The rows span what the rule generalises over: the TTL (absent, zero, one second, the top
//! of the member's own `0..3600` range), what the identity source names (no entry at all, an
//! entry with nothing in it, one request parameter, two), the authorizer type, and both
//! writers of an authorizer.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::authorizer_cache::IDENTITY_SOURCE_REQUIRED_FOR_CACHING_MESSAGE;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The error this service refuses a request its own input is wrong in with.
const BAD_REQUEST: &str = "BadRequestException";

/// A well-formed Lambda authorizer URI, the form `AuthorizerUri` documents: "For REQUEST
/// authorizers, this must be a well-formed Lambda function URI".
fn lambda_uri() -> String {
    "arn:aws:apigateway:eu-west-1:lambda:path/2015-03-31/functions/\
     arn:aws:lambda:eu-west-1:123456789012:function:cached-authorizer/invocations"
        .to_string()
}

/// Create one HTTP api and answer its `ApiId`.
async fn create_api(emulator: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": name, "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// A `REQUEST` authorizer request carrying `ttl` and `identity_source`.
fn request_authorizer(name: &str, ttl: Option<i32>, identity_source: &[&str]) -> Value {
    let mut request = json!({
        "name": name,
        "authorizerType": "REQUEST",
        "authorizerUri": lambda_uri(),
        "authorizerPayloadFormatVersion": "2.0",
        "identitySource": identity_source
    });
    if let Some(ttl) = ttl {
        request["authorizerResultTtlInSeconds"] = json!(ttl);
    }
    request
}

/// How many authorizers an api holds, read back through `GetAuthorizers`.
async fn authorizer_count(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> usize {
    let (status, listed) = call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/authorizers"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetAuthorizers, got {status} {listed}"
    );
    listed
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default()
}

/// Assert `body` is the refusal a configuration that caches under no key earns.
fn assert_refused(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: caching with no identity source must be refused 400, got {status} \
         {body}"
    );
    assert_eq!(
        error_code(body),
        BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {body}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(IDENTITY_SOURCE_REQUIRED_FOR_CACHING_MESSAGE),
        "case {case:?}: expected the cache-key requirement's own sentence, got {body}"
    );
}

/// RULE, over the create: a request that leaves the authorizer caching without naming an
/// identity source is refused and mints nothing; every other combination of the two members
/// is stored and reported back.
#[tokio::test]
async fn caching_is_created_only_with_an_identity_source_to_key_it_by() {
    let emulator = emulator();
    let case = "the caching table";
    let api_id = create_api(&emulator, case, "authorizer-caching").await;

    // (what the row is, the TTL, the identity source, whether the create is accepted)
    let rows: &[(&str, Option<i32>, &[&str], bool)] = &[
        ("no TTL and no identity source", None, &[], true),
        ("caching off and no identity source", Some(0), &[], true),
        ("caching off and one request header", Some(0), &["$request.header.Auth"], true),
        (
            "caching on and one request header",
            Some(1),
            &["$request.header.Auth"],
            true,
        ),
        (
            "caching on for an hour and two request parameters",
            Some(3600),
            &["$request.header.Auth", "$request.querystring.name"],
            true,
        ),
        ("caching on and no identity source", Some(1), &[], false),
        (
            "caching on for an hour and no identity source",
            Some(3600),
            &[],
            false,
        ),
        (
            "caching on and an entry with nothing in it",
            Some(300),
            &[""],
            false,
        ),
    ];

    let mut minted = 0;
    for (row, (label, ttl, identity_source, accepted)) in rows.iter().enumerate() {
        let name = format!("caching-{row}");
        let (status, body) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/authorizers"),
            Some(request_authorizer(&name, *ttl, identity_source)),
        )
        .await;
        if *accepted {
            minted += 1;
            assert_eq!(
                status, 201,
                "case {label:?}: expected 201 from CreateAuthorizer, got {status} {body}"
            );
            // The round trip: the store is what answers a later reader.
            let authorizer_id = as_str(&body, "authorizerId");
            let (status, fetched) = call(
                &emulator,
                "GET",
                &format!("/v2/apis/{api_id}/authorizers/{authorizer_id}"),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected 200 from GetAuthorizer, got {status} {fetched}"
            );
            assert_eq!(
                fetched.get("authorizerResultTtlInSeconds").cloned(),
                ttl.map(Value::from),
                "case {label:?}: GetAuthorizer must report the stored TTL, got {fetched}"
            );
            assert_eq!(
                fetched.get("identitySource").cloned(),
                Some(json!(identity_source)),
                "case {label:?}: GetAuthorizer must report the stored identity source, got \
                 {fetched}"
            );
        } else {
            assert_refused(label, status, &body);
        }
        // A refused create mints nothing, so the api holds exactly the accepted rows.
        let held = authorizer_count(&emulator, label, &api_id).await;
        assert_eq!(
            held, minted,
            "case {label:?}: expected the api to hold {minted} authorizer(s), got {held}"
        );
    }
}

/// RULE, over the other writer: a patch that would leave the merged authorizer caching with
/// no identity source is refused and changes nothing — whether it raises the TTL or clears
/// the sources.
#[tokio::test]
async fn a_patch_cannot_leave_an_authorizer_caching_under_no_key() {
    let emulator = emulator();

    // (what the row is, the authorizer as created, the patch)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "a TTL raised on an authorizer that names no identity source",
            request_authorizer("patched-ttl", Some(0), &[]),
            json!({ "authorizerResultTtlInSeconds": 1 }),
        ),
        (
            "a TTL raised to the top of the range with no identity source",
            request_authorizer("patched-ttl-max", None, &[]),
            json!({ "authorizerResultTtlInSeconds": 3600 }),
        ),
        (
            "the identity source cleared on a caching authorizer",
            request_authorizer("patched-source", Some(300), &["$request.header.Auth"]),
            json!({ "identitySource": [] }),
        ),
        (
            "both members patched at once into a cache with no key",
            request_authorizer("patched-both", Some(0), &["$request.header.Auth"]),
            json!({ "authorizerResultTtlInSeconds": 600, "identitySource": [] }),
        ),
    ];

    for (row, (case, create, patch)) in rows.into_iter().enumerate() {
        let api_id = create_api(&emulator, case, &format!("authorizer-caching-patch-{row}")).await;
        let (status, created) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/authorizers"),
            Some(create),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateAuthorizer, got {status} {created}"
        );
        let authorizer_id = as_str(&created, "authorizerId");

        let (status, refused) = call(
            &emulator,
            "PATCH",
            &format!("/v2/apis/{api_id}/authorizers/{authorizer_id}"),
            Some(patch),
        )
        .await;
        assert_refused(case, status, &refused);

        let (status, after) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/authorizers/{authorizer_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetAuthorizer, got {status} {after}"
        );
        assert_eq!(
            after, created,
            "case {case:?}: the refused patch must change nothing; expected {created}, got \
             {after}"
        );
    }
}

/// The rule is about the two members and not about the authorizer TYPE: a JWT authorizer
/// caching under the one identity source such an authorizer may name is accepted, and one
/// caching with no source at all is refused the same way.
#[tokio::test]
async fn the_cache_key_requirement_holds_for_a_jwt_authorizer_too() {
    let emulator = emulator();
    let case = "a JWT authorizer";
    let api_id = create_api(&emulator, case, "authorizer-caching-jwt").await;

    let jwt = |name: &str, identity_source: &[&str]| {
        json!({
            "name": name,
            "authorizerType": "JWT",
            "authorizerResultTtlInSeconds": 300,
            "identitySource": identity_source,
            "jwtConfiguration": { "issuer": "https://example-issuer.test/oauth2" }
        })
    };

    let (status, created) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/authorizers"),
        Some(jwt("jwt-cached", &["$request.header.Authorization"])),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateAuthorizer, got {status} {created}"
    );

    let case = "a JWT authorizer caching with no identity source";
    let (status, refused) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/authorizers"),
        Some(jwt("jwt-no-source", &[])),
    )
    .await;
    assert_refused(case, status, &refused);
}
