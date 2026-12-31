// SPDX-License-Identifier: CC0-1.0

//! The client ID metadata document URLs a Client ID Metadata Document (CIMD) policy has
//! received, over the wire.
//!
//! RULE under test: **a client ID metadata document URL a client presents as its client id to
//! a pool's hosted authorization server is RECEIVED by every CIMD policy of that pool holding
//! a URL pattern the URL matches, and `ListClientMetadataURLs` reports exactly what the named
//! policy received, in one stable ascending order and one page at a time** — so:
//!
//! * a policy that has received no URL reports an empty list, and one that has received URLs
//!   reports those URLs and no others, each with the cache state the store holds for it (no
//!   date while no document retrieved from it is cached);
//! * a pattern carrying the one `*` wildcard `CIMDPolicyType.URLPatterns` admits matches a URL
//!   whose wildcarded run stands inside ONE component — a run carrying a `/` is no match — and
//!   a pattern carrying no wildcard matches only the URL it spells;
//! * the listing is addressed by the PAIR `UserPoolId` + `CIMDPolicyId`, so a pool or a policy
//!   that does not exist is refused as the missing resource it is rather than answered with an
//!   empty list, and a `NextToken` of another listing names no page of this one.
//!
//! The rows span what the rule generalises over: where in the pattern the wildcard sits (the
//! host, the path, nowhere), whether the presented value is such a URL at all (an app client's
//! own id is not), which endpoint of the authorization server received it (the authorization
//! endpoint and the token endpoint), how many URLs one policy holds, and how the request pages
//! them.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes the modelled calls of this suite to the
/// service. The signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// A local address the emulator is reached at, which is where a client reaches a pool's hosted
/// authorization server.
const LOCAL_HOST: &str = "127.0.0.1:9297";

/// The media type a form-encoded body travels in (RFC 6749 §3.2).
const FORM_MEDIA_TYPE: &str = "application/x-www-form-urlencoded";

/// A value `CIMDPolicyIdType` admits (`^[a-z0-9]+$`, length 1..64, from
/// `smithy_query(query="shape",shape="CIMDPolicyIdType")`) that no create in this suite mints.
const UNMINTED_POLICY_ID: &str = "00000000000000000000000000000000";

/// A value `UserPoolIdType` admits (`^[\w-]+_[0-9a-zA-Z]+$`) that no create in this suite
/// mints.
const UNMINTED_POOL_ID: &str = "us-east-1_absentPl0";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    router.set_request_authentication(false);
    router
}

/// Call `operation` with `body` and return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "cognito-idp.us-east-1.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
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

/// The sentence every CIMD policy lookup that resolves nothing answers, naming the policy and
/// the pool the REQUEST asked for.
fn policy_not_found(cimd_policy_id: &str, user_pool_id: &str) -> String {
    format!("CIMD policy {cimd_policy_id} does not exist in user pool {user_pool_id}.")
}

/// A pool holding a prefix domain — the host its authorization server answers on — and one app
/// client, which is the app client every policy of the suite is associated with.
struct Hosted {
    user_pool_id: String,
    domain: String,
    client_id: String,
}

/// Create a pool with `domain` and one app client of it.
async fn hosted_pool(router: &MultiServiceRouter, name: &str, domain: &str) -> Hosted {
    let user_pool_id = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await["UserPool"]
        ["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let client_id = ok(
        router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": "cimd-client" }),
    )
    .await["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
    ok(
        router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": user_pool_id, "Domain": domain }),
    )
    .await;
    Hosted {
        user_pool_id,
        domain: domain.to_string(),
        client_id,
    }
}

/// Create one CIMD policy over `patterns` and return its minted `CIMDPolicyId`.
async fn create_policy(
    router: &MultiServiceRouter,
    hosted: &Hosted,
    policy_name: &str,
    patterns: &[&str],
) -> String {
    ok(
        router,
        "CreateCIMDPolicy",
        &json!({
            "UserPoolId": hosted.user_pool_id,
            "ClientId": hosted.client_id,
            "PolicyName": policy_name,
            "URLPatterns": patterns,
        }),
    )
    .await["CIMDPolicy"]["CIMDPolicyId"]
        .as_str()
        .expect("a minted policy id")
        .to_string()
}

/// `pairs` as `application/x-www-form-urlencoded`, which is both a query and a form body.
fn encoded(pairs: &[(&str, &str)]) -> String {
    let mut serializer = ::url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in pairs {
        serializer.append_pair(name, value);
    }
    serializer.finish()
}

/// One answer of a hosted endpoint: its status and the address it redirects to.
struct Answered {
    status: u16,
    location: Option<String>,
}

/// Send one request to a hosted endpoint of this emulator.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Answered {
    let mut request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", LOCAL_HOST);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    Answered {
        status: response.status().as_u16(),
        location: response
            .headers()
            .iter()
            .find(|(name, _)| name.as_str().eq_ignore_ascii_case("location"))
            .map(|(_, value)| value.to_str().unwrap_or_default().to_string()),
    }
}

/// Present `presented` as the client id of an authorization request to this pool's
/// authorization endpoint, as a client that identifies itself with a URL does.
async fn present_at_authorize(
    router: &MultiServiceRouter,
    hosted: &Hosted,
    presented: &str,
) -> Answered {
    let query = encoded(&[
        ("client_id", presented),
        ("response_type", "code"),
        ("redirect_uri", "https://app.example.com/callback"),
    ]);
    send(
        router,
        "GET",
        &format!("/{}/oauth2/authorize?{query}", hosted.domain),
        &[],
        "",
    )
    .await
}

/// Present `presented` as the client id of a token request to this pool's token endpoint.
async fn present_at_token(
    router: &MultiServiceRouter,
    hosted: &Hosted,
    presented: &str,
) -> Answered {
    send(
        router,
        "POST",
        &format!("/{}/oauth2/token", hosted.domain),
        &[("content-type", FORM_MEDIA_TYPE)],
        &encoded(&[
            ("grant_type", "client_credentials"),
            ("client_id", presented),
        ]),
    )
    .await
}

/// One page of a policy's client metadata URL listing.
async fn list_page(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    cimd_policy_id: &str,
    max_results: Option<i64>,
    next_token: Option<&str>,
) -> (u16, Value) {
    let mut body = serde_json::Map::new();
    body.insert("UserPoolId".to_string(), json!(user_pool_id));
    body.insert("CIMDPolicyId".to_string(), json!(cimd_policy_id));
    if let Some(limit) = max_results {
        body.insert("MaxResults".to_string(), json!(limit));
    }
    if let Some(token) = next_token {
        body.insert("NextToken".to_string(), json!(token));
    }
    call(
        router,
        "ListClientMetadataURLs",
        &Value::Object(body),
    )
    .await
}

/// Every entry of a policy's listing, gathered over every page in the order the pages serve
/// them, with at most `max_results` entries per page.
async fn listed_urls(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    cimd_policy_id: &str,
    max_results: Option<i64>,
) -> Vec<Value> {
    let mut entries = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let (status, payload) = list_page(
            router,
            user_pool_id,
            cimd_policy_id,
            max_results,
            next_token.as_deref(),
        )
        .await;
        assert_eq!(
            status, 200,
            "the listing of policy {cimd_policy_id:?} must succeed, got {status} with {payload}"
        );
        let page = payload["ClientMetadataURLs"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("ClientMetadataURLs is a required list, got {payload}");
            })
            .clone();
        if let Some(limit) = max_results {
            assert!(
                i64::try_from(page.len()).unwrap_or(i64::MAX) <= limit,
                "a page holds at most the MaxResults asked for ({limit}), got {}",
                page.len()
            );
        }
        entries.extend(page);
        next_token = payload
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            return entries;
        }
    }
}

/// The `URL` of each listed entry.
fn urls_of(entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| {
            entry["URL"]
                .as_str()
                .unwrap_or_else(|| panic!("an entry names its URL, got {entry}"))
                .to_string()
        })
        .collect()
}

/// A policy reports exactly the URLs it received, and nothing a pattern of its own does not
/// match.
#[tokio::test]
async fn a_presented_url_is_received_by_every_policy_whose_patterns_match_it() {
    let router = router();
    let hosted = hosted_pool(&router, "cimd-received-urls", "cimd-received-urls").await;

    // One policy per form of pattern `URLPatternType` admits: the wildcard in the host, the
    // wildcard in the path, and no wildcard at all.
    let host_wildcard = create_policy(
        &router,
        &hosted,
        "host-wildcard",
        &["https://*.clients.example.com/metadata.json"],
    )
    .await;
    let path_wildcard = create_policy(
        &router,
        &hosted,
        "path-wildcard",
        &["https://apps.example.com/clients/*"],
    )
    .await;
    let exact = create_policy(
        &router,
        &hosted,
        "exact",
        &["https://exact.example.com/metadata.json"],
    )
    .await;
    let policies = [
        ("host wildcard", host_wildcard.clone()),
        ("path wildcard", path_wildcard.clone()),
        ("no wildcard", exact.clone()),
    ];

    // Before anything is presented every policy reports an empty list: the member is required,
    // so it is present and empty rather than absent.
    for (policy, policy_id) in &policies {
        let listed = listed_urls(&router, &hosted.user_pool_id, policy_id, None).await;
        assert!(
            listed.is_empty(),
            "policy {policy:?} has received no URL yet, got {listed:?}"
        );
    }

    let app_client_id = hosted.client_id.clone();
    // Each row: the value a client presents as its client id, and which of the three policies
    // above holds a pattern it matches.
    let rows: [(&str, &str, [bool; 3]); 9] = [
        (
            "a URL whose host the pattern wildcards",
            "https://one.clients.example.com/metadata.json",
            [true, false, false],
        ),
        (
            "another URL under the same wildcarded host",
            "https://two.clients.example.com/metadata.json",
            [true, false, false],
        ),
        (
            "a URL whose wildcarded run would cross a path separator",
            "https://attacker.example.com/one.clients.example.com/metadata.json",
            [false, false, false],
        ),
        (
            "a URL carrying the wildcarded host's name with no label of its own",
            "https://clients.example.com/metadata.json",
            [false, false, false],
        ),
        (
            "a URL whose last path segment the pattern wildcards",
            "https://apps.example.com/clients/first.json",
            [false, true, false],
        ),
        (
            "a URL one path segment deeper than the pattern wildcards",
            "https://apps.example.com/clients/deeper/second.json",
            [false, false, false],
        ),
        (
            "the one URL a pattern carrying no wildcard spells",
            "https://exact.example.com/metadata.json",
            [false, false, true],
        ),
        (
            "that URL carrying a query of its own",
            "https://exact.example.com/metadata.json?version=2",
            [false, false, false],
        ),
        (
            "an app client's own id, which is no URL at all",
            app_client_id.as_str(),
            [false, false, false],
        ),
    ];

    let mut expected: [BTreeSet<String>; 3] = Default::default();
    for (case, presented, matches) in rows {
        let answered = present_at_authorize(&router, &hosted, presented).await;
        // Receiving the URL changes nothing about the answer: this emulator holds no document
        // retrieved from it, so the request is refused exactly as it was before.
        assert_eq!(
            answered.status, 302,
            "case {case:?}: the authorization request is answered as before, got {}",
            answered.status
        );
        let location = answered.location.clone().unwrap_or_default();
        assert!(
            location.contains("/error?error="),
            "case {case:?}: the request names no usable app client of the pool, so it goes to \
             the pool's error page, got {location:?}"
        );
        for (index, received) in matches.iter().enumerate() {
            if *received {
                expected[index].insert(presented.to_string());
            }
        }
    }

    for (index, (policy, policy_id)) in policies.iter().enumerate() {
        let listed = listed_urls(&router, &hosted.user_pool_id, policy_id, None).await;
        let urls: BTreeSet<String> = urls_of(&listed).into_iter().collect();
        assert_eq!(
            urls, expected[index],
            "policy {policy:?} reports exactly the URLs it received, got {urls:?}"
        );
        for entry in &listed {
            // Nothing retrieved a document from the URL, so the entry reports no cache state:
            // both dates are the cache state of a URL whose document is not held.
            assert_eq!(
                (entry.get("CachedDate"), entry.get("ExpirationDate")),
                (None, None),
                "policy {policy:?}: a URL whose document is not cached reports no cache \
                 dates, got {entry}"
            );
        }
    }
}

/// The token endpoint of the same authorization server receives a presented URL exactly as the
/// authorization endpoint does, and a pool whose policies match nothing receives nothing.
#[tokio::test]
async fn the_token_endpoint_receives_a_presented_url_as_the_authorization_endpoint_does() {
    let router = router();
    let hosted = hosted_pool(&router, "cimd-token-endpoint", "cimd-token-endpoint").await;
    let other = hosted_pool(&router, "cimd-other-pool", "cimd-other-pool").await;
    let policy = create_policy(
        &router,
        &hosted,
        "token-endpoint",
        &["https://*.apps.example.com/cimd.json"],
    )
    .await;
    // The other pool holds a policy of its own, over a pattern none of the URLs below match,
    // so what decides its listing is the patterns rather than the pool holding no policy.
    let elsewhere = create_policy(
        &router,
        &other,
        "elsewhere",
        &["https://*.elsewhere.example.com/cimd.json"],
    )
    .await;

    let presented = "https://service.apps.example.com/cimd.json";
    let answered = present_at_token(&router, &hosted, presented).await;
    assert_eq!(
        answered.status, 400,
        "the token request names no app client of the pool, so it is refused as before, got {}",
        answered.status
    );

    let listed = urls_of(&listed_urls(&router, &hosted.user_pool_id, &policy, None).await);
    assert_eq!(
        listed,
        vec![presented.to_string()],
        "the URL the token endpoint received is the one the policy reports, got {listed:?}"
    );

    // Presenting the same URL a second time records it once: the listing is a set of URLs, not
    // a log of presentations.
    present_at_token(&router, &hosted, presented).await;
    present_at_authorize(&router, &hosted, presented).await;
    let listed = urls_of(&listed_urls(&router, &hosted.user_pool_id, &policy, None).await);
    assert_eq!(
        listed,
        vec![presented.to_string()],
        "a URL presented again is reported once, got {listed:?}"
    );

    // Another pool's policy received nothing: a URL is received by the pool it was presented
    // to, and only by a policy holding a pattern it matches.
    let listed = listed_urls(&router, &other.user_pool_id, &elsewhere, None).await;
    assert!(
        listed.is_empty(),
        "a policy of another pool received nothing, got {listed:?}"
    );
}

/// A policy's received URLs page in one stable ascending order, and a token of another listing
/// names no page of this one.
#[tokio::test]
async fn a_policys_received_urls_page_in_ascending_order() {
    let router = router();
    let hosted = hosted_pool(&router, "cimd-url-pages", "cimd-url-pages").await;
    let policy = create_policy(
        &router,
        &hosted,
        "paged",
        &["https://*.paged.example.com/cimd.json"],
    )
    .await;

    // Presented out of order, so the order the listing reports is the store's own rather than
    // the order of presentation.
    let presented = [
        "https://delta.paged.example.com/cimd.json",
        "https://alpha.paged.example.com/cimd.json",
        "https://echo.paged.example.com/cimd.json",
        "https://bravo.paged.example.com/cimd.json",
        "https://charlie.paged.example.com/cimd.json",
    ];
    for url in presented {
        present_at_authorize(&router, &hosted, url).await;
    }
    let mut ascending: Vec<String> = presented.iter().map(|url| url.to_string()).collect();
    ascending.sort();

    // Every page size: the whole listing in one page, and pages that cut it.
    for max_results in [None, Some(1), Some(2), Some(5), Some(60)] {
        let listed = urls_of(&listed_urls(&router, &hosted.user_pool_id, &policy, max_results).await);
        assert_eq!(
            listed, ascending,
            "case {max_results:?}: the pages together report every URL once, in ascending \
             order, got {listed:?}"
        );
    }

    // A token minted by the listing of the POLICIES of the same pool names no page of this
    // listing, so it is refused rather than resumed.
    let policies_page = ok(
        &router,
        "ListCIMDPolicies",
        &json!({ "UserPoolId": hosted.user_pool_id, "MaxResults": 1 }),
    )
    .await;
    let foreign = policies_page
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut tokens = vec![("a token this listing never minted", "not-a-token".to_string())];
    if let Some(token) = foreign {
        tokens.push(("a token of another listing of the same pool", token));
    }
    for (case, token) in tokens {
        let (status, payload) = list_page(
            &router,
            &hosted.user_pool_id,
            &policy,
            None,
            Some(token.as_str()),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, "InvalidParameterException"),
            "case {case:?}: expected the pagination refusal, got {status} with {payload}"
        );
        assert_eq!(
            error_message(&payload),
            "Invalid pagination token provided",
            "case {case:?}: the refusal names neither the token nor the policy, got {payload}"
        );
    }
}

/// The listing is addressed by the pair of ids, so a pool or a policy that does not exist is
/// refused rather than answered with an empty list.
#[tokio::test]
async fn listing_the_urls_of_a_policy_or_pool_that_does_not_exist_is_refused() {
    let router = router();
    let hosted = hosted_pool(&router, "cimd-url-lookup", "cimd-url-lookup").await;
    let other = hosted_pool(&router, "cimd-url-lookup-other", "cimd-url-lookup-other").await;
    let policy = create_policy(
        &router,
        &hosted,
        "lookup",
        &["https://*.lookup.example.com/cimd.json"],
    )
    .await;

    for (case, named_pool, named_policy, message) in [
        (
            "a policy id no create ever minted",
            hosted.user_pool_id.clone(),
            UNMINTED_POLICY_ID.to_string(),
            policy_not_found(UNMINTED_POLICY_ID, &hosted.user_pool_id),
        ),
        (
            "a policy id stored in another pool",
            other.user_pool_id.clone(),
            policy.clone(),
            policy_not_found(&policy, &other.user_pool_id),
        ),
        (
            "a pool that does not exist",
            UNMINTED_POOL_ID.to_string(),
            policy.clone(),
            format!("User pool {UNMINTED_POOL_ID} does not exist."),
        ),
    ] {
        let (status, payload) = list_page(&router, &named_pool, &named_policy, None, None).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, "ResourceNotFoundException"),
            "case {case:?}: expected a ResourceNotFoundException, got {status} with {payload}"
        );
        assert_eq!(
            error_message(&payload),
            message,
            "case {case:?}: the refusal states what was not found, got {payload}"
        );
    }

    // A policy the pool DELETED is no longer addressable either, and the URLs it received go
    // with it.
    present_at_authorize(
        &router,
        &hosted,
        "https://one.lookup.example.com/cimd.json",
    )
    .await;
    let listed = urls_of(&listed_urls(&router, &hosted.user_pool_id, &policy, None).await);
    assert_eq!(
        listed,
        vec!["https://one.lookup.example.com/cimd.json".to_string()],
        "the policy received the presented URL, got {listed:?}"
    );
    ok(
        &router,
        "DeleteCIMDPolicy",
        &json!({ "UserPoolId": hosted.user_pool_id, "CIMDPolicyId": policy }),
    )
    .await;
    let (status, payload) = list_page(&router, &hosted.user_pool_id, &policy, None, None).await;
    assert_eq!(
        (status, error_code(&payload)),
        (400, "ResourceNotFoundException"),
        "a deleted policy lists nothing, got {status} with {payload}"
    );
    assert_eq!(
        error_message(&payload),
        policy_not_found(&policy, &hosted.user_pool_id),
        "the refusal names the policy and the pool the request asked for, got {payload}"
    );
}
