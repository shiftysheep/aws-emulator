// SPDX-License-Identifier: CC0-1.0

//! What ANOTHER service of this emulator reads when it resolves a user pool's OpenID Connect
//! endpoints from that pool's issuer, beside what a relying party reads over the wire.
//!
//! The RULE the rows assert, one level above the recorded case (an app whose stored
//! authorization endpoint named one host while the pool's own served document announced the
//! same path on another, so the two readings drove two different authorization servers):
//!
//! > A provider publishes ONE OpenID Connect discovery document, so every reader of it is
//! > handed the same endpoints: the `authorization_endpoint` and `token_endpoint` a service
//! > that stores this pool as an identity provider resolves in-process
//! > (`state::published_pool_openid_configuration`) are, character for character, the ones a
//! > client reading `GET {issuer}/.well-known/openid-configuration` is handed. Only one host
//! > can be the one that answers, so a second rendering of the same document would send one of
//! > the two readers to an address that serves nothing.
//!
//! The discovery document is recorded behaviour rather than a modelled shape — the
//! control-plane call that gives a pool its hosted authorization server is
//! `CreateUserPoolDomain{Domain, UserPoolId, ManagedLoginVersion?, CustomDomainConfig?,
//! Routing?}` (`smithy_query(query="operation",operation="CreateUserPoolDomain")`), and
//! `IssuerConfigurationType.Type`
//! (`smithy_query(query="shape",shape="IssuerConfigurationType")`) is the only place the model
//! states an issuer at all.
//!
//! The rows span what the rule generalises over: WHETHER the pool hosts an authorization
//! server and of which kind (an Amazon Cognito prefix domain, a custom domain, no domain at
//! all), WHICH Region the pool lives in, WHICH issuer configuration it holds, and WHICH
//! spelling of the pool's issuer the reading service holds — the provider name AWS documents,
//! or the base this emulator serves the pool's documents under.
//!
//! `pool_locators_are_dialled_authorities` holds the rule for the AUTHORITY those locators
//! carry; this suite is about the two readings of one document agreeing.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

use crate::pool_issuer_address::{
    authorization, documented_issuer, fetch, member, OPENID_CONFIGURATION, TARGET_PREFIX,
};

/// The endpoint every call of this suite reaches this emulator at, which is therefore the base
/// each pool publishes its documents under.
const ENDPOINT: &str = "127.0.0.1:9297";

/// The members of the document that carry an endpoint a relying party drives, and which a
/// service storing this pool as a provider reports back (RFC 8414 §2).
const DRIVEN_ENDPOINTS: [&str; 5] = [
    "authorization_endpoint",
    "token_endpoint",
    "userinfo_endpoint",
    "revocation_endpoint",
    "end_session_endpoint",
];

/// One pool: the domain it holds, the Region it lives in and the issuer configuration it was
/// created with.
struct Row {
    case: &'static str,
    region: &'static str,
    /// The `Domain` the create names, or `None` for a pool that holds none and hosts no
    /// authorization server.
    domain: Option<&'static str>,
    /// The certificate a CUSTOM domain is configured with; `None` beside a domain asks for an
    /// Amazon Cognito prefix domain.
    custom_certificate: Option<&'static str>,
    /// The `IssuerConfiguration.Type` the create asks for, or `None` for a pool configuring
    /// none.
    issuer_type: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the recorded case: a pool holding an Amazon Cognito prefix domain",
        region: "us-west-2",
        domain: Some("across-services-prefix"),
        custom_certificate: None,
        issuer_type: None,
    },
    Row {
        case: "a pool of another Region holding a prefix domain, with an updated issuer",
        region: "eu-central-1",
        domain: Some("across-services-central"),
        custom_certificate: None,
        issuer_type: Some("UPDATED"),
    },
    Row {
        case: "a pool holding a custom domain, whose own name is its host",
        region: "us-west-2",
        domain: Some("auth.across-services.example.com"),
        custom_certificate: Some(
            "arn:aws:acm:us-east-1:000000000000:certificate/\
             11111111-2222-3333-4444-555555555555",
        ),
        issuer_type: Some("ORIGINAL"),
    },
    Row {
        case: "a pool holding no domain, which hosts no authorization server",
        region: "ap-southeast-2",
        domain: None,
        custom_certificate: None,
        issuer_type: None,
    },
];

/// One emulator with just this service mounted, beside the engine its state lives in.
fn router_and_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    // Signature verification belongs to the emulator, not to this check.
    router.set_request_authentication(false);
    (router, engine)
}

/// Call `operation` on the endpoint this suite reaches, requiring success.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let response = router
        .dispatch(
            http::Request::builder()
                .method("POST")
                .uri("/")
                .header("content-type", "application/x-amz-json-1.1")
                .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
                .header("authorization", authorization(region))
                .header("host", ENDPOINT)
                .body(bytes::Bytes::from(body.to_string()))
                .expect("the request is well formed"),
        )
        .await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: {operation} answered a body that is not JSON ({error}): {:?}",
            String::from_utf8_lossy(response.body())
        )
    });
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// Create the pool `row` asks for, with the domain it holds, and answer its id.
async fn pool(router: &MultiServiceRouter, row: &Row) -> String {
    let mut create = json!({ "PoolName": format!("across-services-{}", row.case.len()) });
    if let Some(issuer_type) = row.issuer_type {
        create["IssuerConfiguration"] = json!({ "Type": issuer_type });
    }
    let user_pool_id = member(
        row.case,
        &ok(router, row.case, row.region, "CreateUserPool", &create).await["UserPool"],
        "Id",
    );
    if let Some(domain) = row.domain {
        let mut domain_create = json!({ "UserPoolId": user_pool_id, "Domain": domain });
        if let Some(certificate) = row.custom_certificate {
            domain_create["CustomDomainConfig"] = json!({ "CertificateArn": certificate });
        }
        ok(
            router,
            row.case,
            row.region,
            "CreateUserPoolDomain",
            &domain_create,
        )
        .await;
    }
    user_pool_id
}

/// The endpoints a service that resolves this pool's provider in-process reads are the very
/// ones the pool's served discovery document announces — one document, whichever spelling of
/// the issuer the reading service holds.
#[tokio::test]
async fn a_providers_endpoints_read_in_process_are_the_ones_its_document_announces() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = router_and_engine();
        let user_pool_id = pool(&router, row).await;

        // What a relying party reads over the wire, at the base this emulator serves the
        // pool's documents under.
        let served_base = format!("https://{ENDPOINT}/{user_pool_id}");
        let (status, served) =
            fetch(&router, case, &format!("{served_base}{OPENID_CONFIGURATION}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the document under {served_base} must be served, got {status} with \
             {served}"
        );

        // The two spellings of this pool's issuer a reading service can hold: the provider
        // name AWS documents, and the base the document above was fetched under.
        let spellings = [
            (
                "the documented provider name",
                documented_issuer(row.region, row.issuer_type, &user_pool_id),
            ),
            ("the base its documents are served under", served_base.clone()),
        ];
        for (spelling, issuer) in spellings {
            let case = format!("{case} / {spelling}");
            let read = state::published_pool_openid_configuration(&*engine, &issuer)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {issuer} must name a provider this emulator serves")
                });
            assert_eq!(
                read, served,
                "case {case:?}: a service resolving this provider in-process must read the \
                 document the pool serves ({served}), got {read}"
            );
            for endpoint in DRIVEN_ENDPOINTS {
                let announced = member(&case, &served, endpoint);
                let resolved = member(&case, &read, endpoint);
                assert_eq!(
                    resolved, announced,
                    "case {case:?}: {endpoint} must be the one string the provider publishes \
                     ({announced:?}), got {resolved:?}"
                );
            }
        }
    }
}

/// An issuer this emulator publishes no provider under is one nothing can be read from, so a
/// service resolving endpoints from it resolves none rather than composing an address.
#[tokio::test]
async fn an_issuer_no_pool_publishes_announces_nothing() {
    let (router, engine) = router_and_engine();
    let row = &ROWS[0];
    let user_pool_id = pool(&router, row).await;
    // The rows differ along the one thing the rule generalises over: HOW the issuer fails to
    // name a provider of this emulator.
    let cases = [
        (
            "an id no pool of this Region ever had",
            documented_issuer(row.region, None, &format!("{}_nosuchpool", row.region)),
        ),
        (
            "the right pool under another Region's host",
            documented_issuer("eu-west-1", None, &user_pool_id),
        ),
        (
            "a provider outside this emulator",
            "https://login.example.test/oidc".to_string(),
        ),
        (
            "the pool's own base with no pool named at all",
            format!("https://{ENDPOINT}"),
        ),
    ];
    for (case, issuer) in cases {
        let read = state::published_pool_openid_configuration(&*engine, &issuer);
        assert!(
            read.is_none(),
            "case {case:?}: {issuer} names no provider of this emulator, got {read:?}"
        );
    }
}
