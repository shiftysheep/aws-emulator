// SPDX-License-Identifier: CC0-1.0

//! WHERE a pool's hosted authorization server is published to another service of this
//! emulator that has to SEND A CLIENT THERE, and that the address published answers.
//!
//! RULE: **the address this emulator publishes for the hosted authorization server of a user
//! pool it holds is an address this emulator ANSWERS that pool's managed login and OAuth2
//! paths at — the pool's own hosted-UI labels over the zone the endpoint it was created
//! through sits in — and it is published for every name the pool's domain is reached under,
//! while a domain naming no pool of this emulator publishes no address at all.**
//!
//! Why those labels and not Amazon Cognito's own host: a service that redirects a
//! browser to a pool's sign-in hands the client an address it DIALS with the configuration it
//! already has (an Application Load Balancer rule whose action is `authenticate-cognito` is
//! the caller this reading exists for), and a host in Amazon Cognito's own zone — "a prefix
//! value of myprefix for a user pool in the us-east-1 Region results in a domain of
//! myprefix.auth.us-east-1.amazoncognito.com" (`CreateUserPoolDomain$Domain` in this
//! service's model) — resolves nowhere near this process, while the labels in FRONT of that
//! zone are what identify the domain being signed in to and travel onto the zone this emulator
//! answers in. `DomainDescriptionType$Domain` keeps
//! naming the domain as it was created, which is a different question: this reading answers
//! where the server behind it ANSWERS.
//!
//! The rows differ along what the rule generalises over: the NAME the action states the domain
//! by — the prefix as created and the fully-qualified name that prefix yields in the pool's
//! Region, which are two names of ONE domain — a prefix and a fully-qualified name naming no
//! pool of this emulator, and a pool before any domain was created for it. The address every
//! held row publishes is then DRIVEN: the authorization endpoint under it sends the browser on
//! to the pool's own sign-in page, which serves the form, so no row can pass on an address
//! nothing answers.
//!
//! The wire harness — the router, the modelled call and the request sender — is
//! `crate::hosted_sign_in_form_token`'s `pub(crate)` one, which the other browser-facing suites
//! of this hosted server already drive.

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use crate::hosted_sign_in_form_token::{encoded, ok, send_addressed, CSRF_FIELD, LOCAL_HOST};

/// The Region this suite's calls are signed for (`crate::hosted_sign_in_form_token`'s
/// credential scope), which is the Region its pools live in and the Region a prefix domain's
/// fully-qualified name carries.
const REGION: &str = "us-east-1";

/// The zone this emulator announces a name of its own in while it is reached at an ADDRESS, as
/// every call of this suite reaches it (`LOCAL_HOST`): RFC 6761 reserves `localhost` and
/// every name falling within it for the loopback interface that address names.
const SERVED_ZONE: &str = "localhost";

/// The callback the fixture app client registers, which the authorization request below
/// states.
const CALLBACK: &str = "https://example.com/app/return";

/// The status a redirect carries.
const FOUND: u16 = 302;

/// One emulator with this service mounted, and the engine it holds its state in — which is
/// where another service of the same emulator reads the published address from.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.set_request_authentication(false);
    (router, engine)
}

/// The fully-qualified name an Amazon Cognito prefix domain yields in `REGION`
/// (`CreateUserPoolDomain$Domain`), which is the other name one prefix domain is reached
/// under.
fn fully_qualified(prefix: &str) -> String {
    format!("{prefix}.auth.{REGION}.amazoncognito.com")
}

/// The `host:port` THIS EMULATOR serves the hosted authorization server of the prefix domain
/// `prefix` at: the labels Amazon Cognito's own form writes in front of its zone
/// (`<prefix>.auth.<region>`, that same member), over the zone this emulator answers in
/// ([`SERVED_ZONE`]) and on the port the calls of this suite reach it at.
fn served_authority(prefix: &str) -> String {
    let port = LOCAL_HOST
        .rsplit_once(':')
        .expect("the address this suite reaches the emulator at names a port")
        .1;
    format!("{prefix}.auth.{REGION}.{SERVED_ZONE}:{port}")
}

/// One name a domain may be stated by, and the address it must publish.
struct Named {
    case: &'static str,
    /// The name the reading is asked about.
    domain: String,
    /// Whether this emulator holds a pool reached under it, and so publishes its address.
    held: bool,
}

/// RULE: every name one domain of a held pool is reached under publishes the address this
/// emulator serves that pool's hosted pages at, and a name no pool of this emulator is reached
/// under publishes none.
#[tokio::test]
async fn the_published_authorization_server_is_the_address_this_emulator_serves_it_at() {
    let (router, engine) = emulator();
    let user_pool_id = ok(
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "hosted-server-address" }),
    )
    .await["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let client_id = ok(
        &router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "hosted-server-address-client",
            "CallbackURLs": [CALLBACK],
            "AllowedOAuthFlows": ["code"],
            "AllowedOAuthScopes": ["openid", "email"],
            "AllowedOAuthFlowsUserPoolClient": true,
        }),
    )
    .await["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted app client id")
        .to_string();
    let prefix = "hosted-server-address-domain";

    // Before the domain exists the pool hosts no authorization server, so nothing is
    // published for the name it is about to be created under.
    let unhosted = cognito_idp::state::hosted_domain_authorization_server(&*engine, prefix);
    assert_eq!(
        unhosted, None,
        "case \"a pool holding no domain\": expected no published address, got {unhosted:?}"
    );

    ok(
        &router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": user_pool_id, "Domain": prefix, "ManagedLoginVersion": 1 }),
    )
    .await;

    // The address this emulator answers this pool's hosted pages at: this domain's own labels
    // over the zone the authority every call above addressed it by sits in.
    let served = format!("https://{}", served_authority(prefix));
    let rows = [
        Named {
            case: "the prefix the domain was created under",
            domain: prefix.to_string(),
            held: true,
        },
        Named {
            case: "the fully-qualified name that prefix yields",
            domain: fully_qualified(prefix),
            held: true,
        },
        Named {
            case: "a prefix naming no pool of this emulator",
            domain: "hosted-server-address-elsewhere".to_string(),
            held: false,
        },
        Named {
            case: "a fully-qualified name naming no pool of this emulator",
            domain: fully_qualified("hosted-server-address-elsewhere"),
            held: false,
        },
        Named {
            case: "a fully-qualified name outside Amazon Cognito's zone",
            domain: "auth.example.com".to_string(),
            held: false,
        },
    ];

    for row in &rows {
        let published =
            cognito_idp::state::hosted_domain_authorization_server(&*engine, &row.domain);
        let expected = row.held.then(|| served.clone());
        assert_eq!(
            published, expected,
            "case {:?}: expected {expected:?}, got {published:?}",
            row.case
        );
    }

    // And the address published is one this emulator ANSWERS: the authorization endpoint under
    // it sends the browser on to this pool's own sign-in page, which serves the form.
    let case = "the published address answers";
    let authorize = format!(
        "/oauth2/authorize?{}",
        encoded(&[
            ("client_id", client_id.as_str()),
            ("redirect_uri", CALLBACK),
            ("response_type", "code"),
            ("scope", "openid email"),
        ])
    );
    let answered = send_addressed(
        &router,
        &served_authority(prefix),
        "GET",
        &authorize,
        &[],
        "",
    )
    .await;
    assert_eq!(
        answered.status, FOUND,
        "case {case:?}: expected HTTP {FOUND} at {served}{authorize}, got {answered:?}"
    );
    let location = answered
        .header("location")
        .unwrap_or_else(|| panic!("case {case:?}: the authorization endpoint sent nowhere"));
    let sign_in = location
        .strip_prefix(&served)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a sign-in page under {served}, got {location:?}")
        })
        .to_string();
    assert!(
        sign_in.starts_with("/login?"),
        "case {case:?}: expected the pool's own sign-in page, got {location:?}"
    );
    let page = send_addressed(
        &router,
        &served_authority(prefix),
        "GET",
        &sign_in,
        &[],
        "",
    )
    .await;
    assert_eq!(
        page.status, 200,
        "case {case:?}: expected the sign-in page at {location}, got {page:?}"
    );
    assert!(
        page.text().contains(CSRF_FIELD),
        "case {case:?}: expected the pool's sign-in form at {location}, got {:?}",
        page.text()
    );
}
