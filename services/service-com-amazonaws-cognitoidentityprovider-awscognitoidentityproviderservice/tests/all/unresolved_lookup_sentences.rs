// SPDX-License-Identifier: CC0-1.0

//! The sentence an unresolved lookup is reported with belongs to the OPERATION that
//! answers it. Driven through the router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: when a request names a resource this service cannot resolve, the
//! refusal is the asking operation's own — its error shape and its own fixed text, with
//! only request and state values filling the template. Four operation families assert it
//! here, each over a table whose rows differ along what makes the lookup fail:
//!
//! * the two operations addressed by the pair `UserPoolId` + `Domain` resolve the domain
//!   THROUGH the pool they name, and word that one lookup differently: the removal answers
//!   one sentence for every pair that resolves to no domain of the pool it names (a pool
//!   that is not stored included, since it holds nothing, and a value no domain name could
//!   ever be with it), while the reconfiguration reports the POOL when the pool half names
//!   none and the domain it cannot find when the pool is stored;
//! * the terms-document operations addressed by the pair `UserPoolId` + `TermsId` word an
//!   absent pool WITHOUT a terminating full stop, where the operations that address a pool
//!   itself punctuate the same sentence;
//! * the administrative deactivation RESOLVES the `Username` it is given against the pool's
//!   users rather than holding it to the character class its shape declares, so a username
//!   outside that class is answered by the user lookup — `UserNotFoundException` — rather
//!   than as a malformed member;
//! * the passkey listing reports a `NextToken` that names no page of it in its own words,
//!   where the other listings of this service keep theirs.
//!
//! Every pool, app client, domain, user and token below is real: they come from
//! `CreateUserPool`, `CreateUserPoolClient`, `CreateUserPoolDomain`, `AdminCreateUser`,
//! `AdminSetUserPassword` and `InitiateAuth`. Each row names its case and every assertion
//! reports the value it got.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes an administrative call to this
/// service. The signature is never checked here: the suite turns request authentication
/// off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// This service's regional endpoint host, which a signed call is addressed to.
const ENDPOINT_HOST: &str = "cognito-idp.us-east-1.amazonaws.com";

/// The emulator's own address, which an unsigned self-service call is addressed to.
const EMULATOR_HOST: &str = "127.0.0.1:9297";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The sentence the removal of a user pool domain answers for every pair that resolves to no
/// domain at all.
const NO_SUCH_DOMAIN: &str = "No such domain or user pool exists.";

/// The sentence the removal answers when the `Domain` it states RESOLVES, to a domain another
/// stored pool holds: the pair is mispaired rather than unresolvable.
const DOMAIN_NOT_CONFIGURED_FOR_POOL: &str = "The domain is not configured for this user pool.";

/// The sentence `UpdateUserPoolDomain` answers when the pool it names holds no domain under
/// the name it states.
const DOMAIN_NOT_FOUND: &str = "User pool domain was not found.";

/// The sentence every administrative user lookup that resolves nothing answers: fixed text
/// in full, naming no username.
const USER_NOT_FOUND: &str = "User does not exist.";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Dispatch `operation` with `body` and return its status and JSON response body. A
/// `signed` call carries a credential scope, as the SDK sends every administrative
/// operation; an unsigned one is addressed to the emulator's own address, which is how a
/// signed-in user's client calls the self-service operations.
async fn dispatch(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
    signed: bool,
) -> (u16, Value) {
    let host = if signed { ENDPOINT_HOST } else { EMULATOR_HOST };
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        );
    if signed {
        request = request.header("authorization", AUTHORIZATION);
    }
    let response = router
        .dispatch(
            request
                .body(Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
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

/// Call the signed `operation` and return its status and body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    dispatch(router, operation, body, true).await
}

/// Call the signed `operation`, requiring success, and return its response body.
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

/// Create a pool named after `name` and return its minted `UserPoolId`.
async fn pool(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    created["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string()
}

/// `UserPoolId` values satisfying the member's pattern `^[\w-]+_[0-9a-zA-Z]+$` that no
/// `CreateUserPool` call minted: two Regions, a numeric suffix, an upper-case one, and one
/// at the published length maximum of 55 (`smithy_query(query="shape",shape="UserPoolIdType")`).
fn absent_pools() -> Vec<String> {
    let longest = format!("zz-nowhere-1_{}Fg", "A1b2C3d4E5".repeat(4));
    assert_eq!(
        longest.chars().count(),
        55,
        "the longest absent pool id must sit at the published maximum, got {longest:?}"
    );
    vec![
        "us-east-1_absentpool".to_string(),
        "eu-west-2_0000000000".to_string(),
        "us-west-2_ZZZZZZZZZ".to_string(),
        longest,
    ]
}

#[tokio::test]
async fn a_domain_removal_reports_the_pair_it_cannot_resolve() {
    let router = router();
    let holder = pool(&router, "removal-holder").await;
    let neighbour = pool(&router, "removal-neighbour").await;
    for (owner, domain) in [(&holder, "held-prefix"), (&neighbour, "neighbour-prefix")] {
        ok(
            &router,
            "CreateUserPoolDomain",
            &json!({ "UserPoolId": owner, "Domain": domain }),
        )
        .await;
    }
    // One name the holder took and gave up again, so the row below names a domain that USED
    // to resolve. A pool holds at most one prefix domain at a time, so it is created and
    // deleted around the name the holder keeps.
    ok(
        &router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": neighbour, "Domain": "dropped-prefix", "CustomDomainConfig": {
            "CertificateArn":
                "arn:aws:acm:us-east-1:000000000000:certificate/11111111-2222-3333-4444-555555555555",
        } }),
    )
    .await;
    ok(
        &router,
        "DeleteUserPoolDomain",
        &json!({ "UserPoolId": neighbour, "Domain": "dropped-prefix" }),
    )
    .await;

    // The rows differ along the form and length of the name, along what it resolves to
    // elsewhere in the store, and along whether the pool half is stored at all. What the
    // refusal reports is whether the NAME resolves: a name that resolves to no live domain is
    // ONE refusal class however the resolution failed, and the two rows whose name DOES
    // resolve — to a live domain of another pool — are the mispairing of the two parameters,
    // which is refused whatever the pool half names. The lengths are the published bounds
    // of `DomainType`, length 1..63 (`smithy_query(query="shape",shape="DomainType")`).
    let longest = format!("d{}", "x".repeat(62));
    let rows: Vec<(&str, String, String, &str)> = vec![
        (
            "a well-formed prefix nothing ever created",
            holder.clone(),
            "unheld-prefix".to_string(),
            NO_SUCH_DOMAIN,
        ),
        (
            "a one-character name, the published length minimum",
            holder.clone(),
            "a".to_string(),
            NO_SUCH_DOMAIN,
        ),
        (
            "a 63-character name, the published length maximum",
            holder.clone(),
            longest,
            NO_SUCH_DOMAIN,
        ),
        (
            "a fully-qualified name, the form a custom domain's name takes",
            holder.clone(),
            "unheld.example.com".to_string(),
            NO_SUCH_DOMAIN,
        ),
        (
            "a name ANOTHER pool holds, on a pool nothing created",
            absent_pools()[1].clone(),
            "neighbour-prefix".to_string(),
            // The one row whose name RESOLVES: nothing is missing, so what is refused is the
            // PAIR rather than a lookup that found nothing.
            DOMAIN_NOT_CONFIGURED_FOR_POOL,
        ),
        (
            "a custom domain a delete took away",
            neighbour.clone(),
            "dropped-prefix".to_string(),
            NO_SUCH_DOMAIN,
        ),
        (
            "a well-formed name on a pool nothing created",
            absent_pools()[0].clone(),
            "held-prefix".to_string(),
            // The name RESOLVES — to the domain the holder pool keeps — so the pairing is
            // what is refused, whatever the pool half names.
            DOMAIN_NOT_CONFIGURED_FOR_POOL,
        ),
        (
            "a well-formed name on a pool id at the published maximum",
            absent_pools()[3].clone(),
            "unheld-prefix".to_string(),
            NO_SUCH_DOMAIN,
        ),
        (
            "an underscore, which no form of a domain name admits",
            holder.clone(),
            "unheld_prefix".to_string(),
            NO_SUCH_DOMAIN,
        ),
        (
            "upper-case letters",
            holder.clone(),
            "UnheldPrefix".to_string(),
            NO_SUCH_DOMAIN,
        ),
        (
            "a trailing hyphen",
            holder.clone(),
            "unheld-".to_string(),
            NO_SUCH_DOMAIN,
        ),
        (
            "an empty label",
            holder.clone(),
            "unheld..example.com".to_string(),
            NO_SUCH_DOMAIN,
        ),
    ];

    for (case, user_pool_id, domain, expected) in &rows {
        let (status, payload) = call(
            &router,
            "DeleteUserPoolDomain",
            &json!({ "UserPoolId": user_pool_id, "Domain": domain }),
        )
        .await;
        let message = error_message(&payload).to_string();
        assert_eq!(
            (status, error_code(&payload), message.as_str()),
            (400, "InvalidParameterException", *expected),
            "case {case:?}: expected a 400 InvalidParameterException saying {expected:?}, got \
             {status} with {payload}"
        );
        // The sentence is fixed text in full: neither half of the pair is echoed, so the
        // refusal discloses nothing about the pool that does hold a domain. A name of fewer
        // than four characters is not checked for, since such a string occurs inside
        // ordinary prose.
        assert!(
            !message.contains(holder.as_str()) && !message.contains(neighbour.as_str()),
            "case {case:?}: the sentence names no pool, got {message:?}"
        );
        if domain.chars().count() >= 4 {
            assert!(
                !message.contains(domain.as_str()),
                "case {case:?}: the sentence names no domain, got {message:?}"
            );
        }
    }

    // Every refusal removed nothing, and the name each pool DOES hold is still removable:
    // the sentences above are a lookup's answer, not a delete that half happened.
    for (owner, domain) in [(&holder, "held-prefix"), (&neighbour, "neighbour-prefix")] {
        let read = ok(
            &router,
            "DescribeUserPoolDomain",
            &json!({ "Domain": domain }),
        )
        .await;
        assert_eq!(
            read["DomainDescription"]["UserPoolId"],
            json!(owner),
            "the refusals must leave {domain:?} with the pool that holds it, got {read}"
        );
        ok(
            &router,
            "DeleteUserPoolDomain",
            &json!({ "UserPoolId": owner, "Domain": domain }),
        )
        .await;
    }
}

#[tokio::test]
async fn a_domain_reconfiguration_reports_the_pool_it_cannot_resolve() {
    let router = router();
    let holder = pool(&router, "reconfiguration-holder").await;
    ok(
        &router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": holder, "Domain": "reconfigured-prefix" }),
    )
    .await;

    // A `UserPoolId` no stored pool answers to is reported as the POOL it is, with the id
    // the request carried filling the one variable part of the sentence. The rows differ
    // along that id, so the sentence cannot be coming from any one of them.
    for user_pool_id in absent_pools() {
        let expected = format!("UserPool with ID: {user_pool_id}does not exist.");
        let (status, payload) = call(
            &router,
            "UpdateUserPoolDomain",
            &json!({
                "UserPoolId": user_pool_id,
                "Domain": "reconfigured-prefix",
                "ManagedLoginVersion": 1,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, "ResourceNotFoundException", expected.as_str()),
            "case {user_pool_id:?}: expected a 400 ResourceNotFoundException saying \
             {expected:?}, got {status} with {payload}"
        );
    }

    // A pool that IS stored and holds no domain under the name asked for is the DOMAIN it
    // cannot find — including a name outside every form a domain name takes, which this
    // operation resolves rather than judges.
    for (case, domain) in [
        ("a well-formed prefix nothing created", "unheld-prefix"),
        ("a fully-qualified name", "unheld.example.com"),
        ("an underscore, which no form admits", "unheld_prefix"),
        ("upper-case letters", "UnheldPrefix"),
        ("a trailing hyphen", "unheld-"),
    ] {
        let (status, payload) = call(
            &router,
            "UpdateUserPoolDomain",
            &json!({ "UserPoolId": holder, "Domain": domain, "ManagedLoginVersion": 1 }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, "ResourceNotFoundException", DOMAIN_NOT_FOUND),
            "case {case:?}: expected a 400 ResourceNotFoundException saying \
             {DOMAIN_NOT_FOUND:?}, got {status} with {payload}"
        );
    }

    // The positive control: the pair the holder does hold is reconfigured rather than
    // refused, and the reader reports what the update stored.
    let updated = ok(
        &router,
        "UpdateUserPoolDomain",
        &json!({ "UserPoolId": holder, "Domain": "reconfigured-prefix", "ManagedLoginVersion": 1 }),
    )
    .await;
    assert_eq!(
        updated["ManagedLoginVersion"],
        json!(1),
        "a resolvable pair is updated rather than refused, got {updated}"
    );
    let read = ok(
        &router,
        "DescribeUserPoolDomain",
        &json!({ "Domain": "reconfigured-prefix" }),
    )
    .await;
    assert_eq!(
        read["DomainDescription"]["ManagedLoginVersion"],
        json!(1),
        "the stored domain carries the branding version the update asked for, got {read}"
    );
}

#[tokio::test]
async fn a_terms_document_operation_reports_an_absent_pool_without_a_full_stop() {
    let router = router();

    // A `TermsId` of the form `TermsIdType`'s pattern states — a version-4 UUID
    // (`smithy_query(query="operation",operation="DeleteTerms")`) — that no `CreateTerms`
    // minted: the pool is what fails to resolve here, before any terms lookup.
    const TERMS_ID: &str = "11111111-2222-4333-8444-555555555555";

    // The three operations addressed by the pair `UserPoolId` + `TermsId`, and the members
    // each carries beside the pair. A `Links` key is one of the language keys
    // `TermsLinksType` admits (`smithy_query(query="operation",operation="UpdateTerms")`).
    let operations: [(&str, Value); 3] = [
        ("DescribeTerms", json!({})),
        ("DeleteTerms", json!({})),
        (
            "UpdateTerms",
            json!({ "Links": { "cognito:default": "https://example.com/terms" } }),
        ),
    ];

    for user_pool_id in absent_pools() {
        let expected = format!("User pool {user_pool_id} does not exist");
        for (operation, beside) in &operations {
            let case = format!("{operation} on {user_pool_id}");
            let mut body = beside.as_object().expect("the members are an object").clone();
            body.insert("UserPoolId".to_string(), json!(user_pool_id));
            body.insert("TermsId".to_string(), json!(TERMS_ID));
            let (status, payload) = call(&router, operation, &Value::Object(body)).await;
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "ResourceNotFoundException", expected.as_str()),
                "case {case:?}: expected a 400 ResourceNotFoundException saying {expected:?}, \
                 got {status} with {payload}"
            );
        }

        // The control: an operation that addresses the POOL itself words the same lookup
        // with a terminating full stop, so the sentence belongs to the asking operation
        // rather than to the resource.
        let punctuated = format!("{expected}.");
        let (status, payload) = call(
            &router,
            "DescribeUserPool",
            &json!({ "UserPoolId": user_pool_id }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, "ResourceNotFoundException", punctuated.as_str()),
            "case {user_pool_id:?}: expected the pool reader to punctuate its own sentence, \
             got {status} with {payload}"
        );
    }
}

#[tokio::test]
async fn an_administrative_deactivation_resolves_the_username_it_is_given() {
    let router = router();
    let user_pool_id = pool(&router, "deactivation-pool").await;
    ok(
        &router,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": "ada.lovelace" }),
    )
    .await;

    // The rows differ along the character that puts the username outside the class
    // `UsernameType` declares, `^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$`
    // (`smithy_query(query="shape",shape="UsernameType")`): each of these is a value no
    // stored user is named by, so each is the user lookup's answer and not a member
    // position.
    let outside_the_modelled_class = [
        ("a space", "ada lovelace".to_string()),
        ("a no-break space", "ada\u{a0}lovelace".to_string()),
        ("an ideographic space", "ada\u{3000}lovelace".to_string()),
        ("a tab", "ada\tlovelace".to_string()),
        ("a newline", "ada\nlovelace".to_string()),
        ("a carriage return", "ada\rlovelace".to_string()),
        // The control inside the class: a name nothing created is the same lookup miss.
        ("no character outside the class at all", "grace.hopper".to_string()),
    ];

    for (case, username) in &outside_the_modelled_class {
        let (status, payload) = call(
            &router,
            "AdminDisableUser",
            &json!({ "UserPoolId": user_pool_id, "Username": username }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, "UserNotFoundException", USER_NOT_FOUND),
            "case {case:?}: expected a 400 UserNotFoundException saying {USER_NOT_FOUND:?}, \
             got {status} with {payload}"
        );
    }

    // The positive control: the user the pool DOES hold is deactivated by the same
    // operation, and the reader reports the profile it left behind.
    ok(
        &router,
        "AdminDisableUser",
        &json!({ "UserPoolId": user_pool_id, "Username": "ada.lovelace" }),
    )
    .await;
    let read = ok(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": "ada.lovelace" }),
    )
    .await;
    assert_eq!(
        read["Enabled"],
        json!(false),
        "the deactivation the lookup resolved must be stored, got {read}"
    );
}

#[tokio::test]
async fn the_passkey_listing_reports_an_unknown_page_token_in_its_own_words() {
    let router = router();
    let user_pool_id = pool(&router, "passkey-token-pool").await;
    let created = ok(
        &router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "passkey-token-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
    ok(
        &router,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": "alan.turing" }),
    )
    .await;
    ok(
        &router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": "alan.turing",
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let (status, payload) = dispatch(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": "alan.turing", "PASSWORD": GOOD_PASSWORD },
        }),
        false,
    )
    .await;
    assert_eq!(
        status, 200,
        "signing the user in must succeed, got {status} with {payload}"
    );
    let access_token = payload["AuthenticationResult"]["AccessToken"]
        .as_str()
        .expect("an access token")
        .to_string();

    // The rows differ along WHY the token names no page of this listing: a value nothing
    // minted, one that is not base64 at all, and one this service minted for ANOTHER
    // listing. `NextToken`'s pattern is `^[\S]+$`
    // (`smithy_query(query="operation",operation="ListWebAuthnCredentials")`), so every row
    // is a value the member admits.
    ok(
        &router,
        "CreateGroup",
        &json!({ "UserPoolId": user_pool_id, "GroupName": "first" }),
    )
    .await;
    ok(
        &router,
        "CreateGroup",
        &json!({ "UserPoolId": user_pool_id, "GroupName": "second" }),
    )
    .await;
    let page = ok(
        &router,
        "ListGroups",
        &json!({ "UserPoolId": user_pool_id, "Limit": 1 }),
    )
    .await;
    let minted = page["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a non-final page carries a NextToken: {page}"))
        .to_string();

    for (case, next_token) in [
        ("a value nothing minted", "bm90LWEtcGFnZS10b2tlbg".to_string()),
        ("a value that is not base64", "not-base64-$$".to_string()),
        ("a token minted for another listing", minted.clone()),
    ] {
        let (status, payload) = dispatch(
            &router,
            "ListWebAuthnCredentials",
            &json!({ "AccessToken": access_token, "NextToken": next_token }),
            false,
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                400,
                "InvalidParameterException",
                "Invalid code/session provided"
            ),
            "case {case:?}: expected the passkey listing's own sentence, got {status} with \
             {payload}"
        );
    }

    // The control: another listing of this service words the same refusal its own way, so
    // the sentence above belongs to the passkey listing rather than to pagination.
    let (status, payload) = call(
        &router,
        "ListUserPools",
        &json!({ "MaxResults": 10, "NextToken": "bm90LWEtcGFnZS10b2tlbg" }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload), error_message(&payload)),
        (
            400,
            "InvalidParameterException",
            "Invalid pagination token given."
        ),
        "case \"the pool listing\": expected its own sentence, got {status} with {payload}"
    );

    // The read itself is unchanged by every refusal: the user's (empty) passkey list is
    // still served, so nothing above consumed a page or a token.
    let (status, payload) = dispatch(
        &router,
        "ListWebAuthnCredentials",
        &json!({ "AccessToken": access_token }),
        false,
    )
    .await;
    assert_eq!(
        (status, payload["Credentials"].clone()),
        (200, json!([])),
        "the listing still answers the user's stored passkeys, got {status} with {payload}"
    );
}
