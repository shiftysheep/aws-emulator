// SPDX-License-Identifier: CC0-1.0

//! The SIGN-IN an `authenticate-cognito` action completes at the load balancer's own
//! callback, end to end over the wire: what an Application Load Balancer answers at
//! `/oauth2/idpresponse` when the identity provider's authorization answer comes back to it,
//! and what the target behind the action is then told about the user.
//!
//! The rule the rows assert, one level above the recorded case (a `/oauth2/idpresponse`
//! carrying a code the user pool never issued, answered with a redirect back into the
//! authorization flow):
//!
//! > **The authorization endpoint a load balancer sends an unauthenticated client to is the
//! > hosted authorization server of the user pool its action names — and for a pool of this
//! > emulator that is the ADDRESS THIS EMULATOR SERVES that server at, because the client
//! > dials the address it is handed. An authorization answer at the load
//! > balancer's own authentication callback then authenticates a user exactly when the
//! > authorization CODE it carries is exchanged for tokens at the authorization server that
//! > issued it — tied to the request the load balancer redirected by the state it sent and
//! > the nonce cookie it set. Every other answer at that callback authenticates nobody and is
//! > refused with HTTP 401, never with a fresh challenge; and a completed exchange seals the
//! > session the action's cookie carries, which is what admits a later request to the action
//! > behind it, carrying the access token, the subject and the signed user claims to the
//! > target.**
//!
//! Grounded in the model and in Elastic Load Balancing's documented behaviour:
//! `Action$AuthenticateCognitoConfig` is "[HTTPS listeners] Information for using Amazon
//! Cognito to authenticate users", `AuthenticateCognitoActionConfig$SessionCookieName` is
//! "[t]he name of the cookie used to maintain session information. The default is
//! AWSELBAuthSessionCookie", `$SessionTimeout` is "[t]he maximum duration of the
//! authentication session, in seconds. The default is 604800 seconds (7 days)", and
//! `$OnUnauthenticatedRequest`'s `deny` is "[r]eturn an HTTP 401 Unauthorized error" — the
//! status a user that is not authenticated earns. The grant itself is OAuth 2.0's
//! authorization code (RFC 6749 §4.1.2, §4.1.3: the exchange states the same client and the
//! same `redirect_uri`, and "the client MUST NOT use the authorization code more than once").
//!
//! Every case drives the real wire path: the pool, its app client, its hosted domain and its
//! user are created through Amazon Cognito's own API, the code is handed out by that pool's
//! own hosted sign-in pages, the load balancer, its HTTPS listener and its certificate are
//! created through Elastic Load Balancing's and Certificate Manager's own operations, and
//! every data-plane request carries no AWS credential — exactly as a browser sends them.
//!
//! The rows span what the rule generalises over: a code no authorization server issued, a
//! code already redeemed, an answer carrying the provider's `error` instead of a grant, an
//! answer carrying no grant at all, a state the load balancer never sent, an answer brought
//! back without the nonce cookie and one brought back with another nonce; the endpoint
//! published for a prefix domain of a pool this emulator holds, for a prefix domain naming
//! none of its pools and for a fully-qualified domain; and, on the other side of the rule,
//! the one answer that does authenticate: a code that pool's sign-in pages handed this app
//! client for this callback — obtained by driving those pages ON THE VERY HOST the challenge
//! named, so an endpoint nothing served would fail the case before any grant existed.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;

use crate::alb_data_plane::send;
use crate::alb_https_listener_tls::{import, make_active, mint};
use crate::provisioning_loop::{action, call, p, REGION};

/// The host a client addresses the load balancer by, which is the authority the callback the
/// redirect names is built from.
const CLIENT_HOST: &str = "shop.example.com";

/// The address this emulator is reached at, which every control-plane call below addresses
/// it by.
const EMULATOR_HOST: &str = "127.0.0.1:9297";

/// The Amazon Cognito prefix domain the pool's hosted authorization server is reached at.
const DOMAIN_PREFIX: &str = "alb-sign-in";

/// The user the pool's sign-in pages authenticate, and the password it holds. Values written
/// for this suite, in a pool that lives only in its own in-memory engine.
const USERNAME: &str = "alb-visitor";
const PASSWORD: &str = "Passw0rd!2026";

/// The body the routing action behind the authentication action answers with, which a client
/// sees only once its user is authenticated.
const PROTECTED_BODY: &str = "protected";

/// The cookies this flow uses: the nonce the challenge sets and the session a completed
/// sign-in seals, at the names Elastic Load Balancing documents.
const NONCE_COOKIE: &str = "AWSALBAuthNonce";
const SESSION_COOKIE: &str = "AWSELBAuthSessionCookie";

/// The path on the load balancer's own name the authorization answer comes back to.
const CALLBACK_PATH: &str = "/oauth2/idpresponse";

/// The status a failed authentication earns, and the status a redirect carries.
const UNAUTHORIZED: u16 = 401;
const FOUND: u16 = 302;

/// The scopes the app client permits and the authorization request asks for.
const SCOPE: &str = "openid email";

/// A router carrying this service, Certificate Manager and Amazon Cognito user pools over ONE
/// shared engine: the authorization server that issues the grant is that service's resource,
/// so the sign-in is driven against the pool that issued it rather than against a value
/// written here.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// Call one Amazon Cognito user pools operation over that service's own protocol
/// (`awsJson1_1`: `POST /` with `X-Amz-Target:
/// AWSCognitoIdentityProviderService.<Op>`), and answer its body, asserting it succeeded.
async fn cognito(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20240101/{REGION}/cognito-idp/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .header("host", EMULATOR_HOST)
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {operation}: expected 200, got {status} body {parsed}"
    );
    parsed
}

/// One request to a hosted page of the pool's authorization server, addressed to the HOST
/// the challenge sent the client to — the address this emulator SERVES that pool's hosted
/// pages at, which is the one a client that followed the challenge dials.
async fn hosted(
    router: &MultiServiceRouter,
    method: &str,
    target: &str,
    body: &str,
) -> (u16, Vec<(String, String)>, String) {
    hosted_on(router, method, &served_ui_authority(), target, body).await
}

/// The same, addressed to `host`: what a client handed one authorization endpoint dials.
async fn hosted_at(
    router: &MultiServiceRouter,
    host: &str,
    target: &str,
) -> (u16, Vec<(String, String)>, String) {
    hosted_on(router, "GET", host, target, "").await
}

/// One request to `host`, as a browser sends it: no AWS credential, and a form body only
/// where the method carries one.
async fn hosted_on(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    target: &str,
    body: &str,
) -> (u16, Vec<(String, String)>, String) {
    let mut request = http::Request::builder()
        .method(method)
        .uri(target)
        .header("host", host);
    if method == "POST" {
        request = request.header("content-type", "application/x-www-form-urlencoded");
    }
    let request = request
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_ascii_lowercase(),
                value.to_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    let payload = String::from_utf8_lossy(response.body()).into_owned();
    (status, headers, payload)
}

/// The host Amazon Cognito PUBLISHES the hosted authorization server of a pool whose prefix
/// domain is `prefix` on: "a prefix value of myprefix for a user pool in the us-east-1 Region
/// results in a domain of myprefix.auth.us-east-1.amazoncognito.com"
/// (`CreateUserPoolDomain$Domain` in the user pools model), in the Region the pool lives in.
///
/// It is a name of Amazon Cognito's own zone, so nothing here answers at it: it is the address
/// of a pool OUTSIDE this emulator, and the fully-qualified name a pool of this emulator is
/// also reached under.
fn hosted_ui_host(prefix: &str) -> String {
    format!("{prefix}.auth.{REGION}.amazoncognito.com")
}

/// The address this emulator SERVES the hosted authorization server of a pool it holds at:
/// this domain's own labels — `<prefix>.auth.<region>`, the ones Amazon Cognito's own form
/// writes in FRONT of its zone — over the zone the endpoint the pool was created through sits
/// in, on that endpoint's own port. RFC 6761 reserves `localhost`, and every name falling
/// within it, for the loopback interface [`EMULATOR_HOST`] names, so that is the zone a name
/// this emulator announces for itself sits in while it is reached at that address.
fn served_ui_authority() -> String {
    let port = EMULATOR_HOST
        .rsplit_once(':')
        .expect("the endpoint this suite reaches the emulator at names a port")
        .1;
    format!("{DOMAIN_PREFIX}.auth.{REGION}.localhost:{port}")
}

/// That same address as the ORIGIN a locator under it is rooted at.
fn served_ui_origin() -> String {
    format!("https://{}", served_ui_authority())
}

/// `pairs` as `application/x-www-form-urlencoded`, which is both a query and a form body.
fn encoded(pairs: &[(&str, &str)]) -> String {
    let mut serializer = ::url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in pairs {
        serializer.append_pair(name, value);
    }
    serializer.finish()
}

/// The one value `name` carries in the query or fragment of `url`.
fn parameter(url: &str, name: &str) -> Option<String> {
    let (_, encoded) = url.split_once(['?', '#'])?;
    ::url::form_urlencoded::parse(encoded.as_bytes())
        .find(|(held, _)| held == name)
        .map(|(_, value)| value.into_owned())
}

/// The value of the hidden input `field` in `page`, which is how a browser echoes the
/// anti-forgery token the pool's sign-in form carries.
fn hidden_input(case: &str, page: &str, field: &str) -> String {
    let marker = format!("name=\"{field}\"");
    let at = page
        .find(&marker)
        .unwrap_or_else(|| panic!("case {case:?}: the page carries no {field} field"));
    let after = &page[at..];
    let value_at = after
        .find("value=\"")
        .unwrap_or_else(|| panic!("case {case:?}: the {field} field carries no value"));
    let rest = &after[value_at + "value=\"".len()..];
    let end = rest
        .find('"')
        .unwrap_or_else(|| panic!("case {case:?}: the {field} value is unterminated"));
    rest[..end].to_string()
}

/// The HTTPS listener of this load balancer, kept so a case can add a rule of its own.
struct Fronted {
    user_pool_id: String,
    client_id: String,
    load_balancer_arn: String,
    listener_arn: String,
    dns_name: String,
    /// The subject the pool identifies the signed-in user by, which the load balancer hands
    /// the target.
    subject: String,
}

impl Fronted {
    /// The target one data-plane request addresses: the load balancer's own name and the
    /// path beneath it.
    fn target(&self, path: &str) -> String {
        format!(
            "/_aws/elasticloadbalancing/{dns}{path}",
            dns = self.dns_name
        )
    }

    /// The callback the pool's app client registered, which is the load balancer's own
    /// authentication endpoint on the address the client dialled.
    fn callback(&self) -> String {
        format!("https://{CLIENT_HOST}{CALLBACK_PATH}")
    }
}

/// The pool, the app client, the hosted domain, the user and the load balancer every case
/// below is answered by.
async fn fronted(router: &MultiServiceRouter, engine: &Arc<engine::InMemoryEngine>) -> Fronted {
    let user_pool_id = cognito(router, "CreateUserPool", &json!({ "PoolName": "alb-front" }))
        .await["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let callback = format!("https://{CLIENT_HOST}{CALLBACK_PATH}");
    let client_id = cognito(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "alb-front-client",
            "CallbackURLs": [callback],
            "AllowedOAuthFlows": ["code"],
            "AllowedOAuthScopes": ["openid", "email"],
            "AllowedOAuthFlowsUserPoolClient": true,
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
    cognito(
        router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": user_pool_id, "Domain": DOMAIN_PREFIX }),
    )
    .await;
    cognito(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "UserAttributes": [
                { "Name": "email", "Value": "visitor@example.com" },
                { "Name": "email_verified", "Value": "true" },
            ],
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    cognito(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let described = cognito(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": USERNAME }),
    )
    .await;
    let subject = described["UserAttributes"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .find(|attribute| attribute["Name"] == json!("sub"))
        .and_then(|attribute| attribute["Value"].as_str())
        .expect("the pool stamps a sub on every user")
        .to_string();

    let leaf = mint(&[CLIENT_HOST]);
    let certificate_arn = import(router, "the listener's certificate", &leaf).await;
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", "alb-cognito-callback"));
    form.push(p("Subnets.member.1", "subnet-11111111"));
    form.push(p("Subnets.member.2", "subnet-22222222"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case CreateLoadBalancer: expected 200, got {} body {}",
        reply.status, reply.body
    );
    let load_balancer_arn = reply
        .text("LoadBalancerArn")
        .expect("the create reports the ARN");
    let dns_name = reply.text("DNSName").expect("the create publishes a name");

    // The listener's DEFAULT actions: the authentication action in front of the routing
    // action it guards, which is the configuration AWS documents for an ALB-fronted sign-in.
    let member = "Actions.member.1.AuthenticateCognitoConfig";
    let mut default_actions = vec![
        p("Actions.member.1.Type", "authenticate-cognito"),
        p("Actions.member.1.Order", "1"),
        p(
            &format!("{member}.UserPoolArn"),
            &format!("arn:aws:cognito-idp:{REGION}:000000000000:userpool/{user_pool_id}"),
        ),
        p(&format!("{member}.UserPoolClientId"), &client_id),
        p(&format!("{member}.UserPoolDomain"), DOMAIN_PREFIX),
        p(&format!("{member}.Scope"), SCOPE),
        p(&format!("{member}.SessionTimeout"), "3600"),
        p("Actions.member.2.Type", "fixed-response"),
        p("Actions.member.2.Order", "2"),
        p(
            "Actions.member.2.FixedResponseConfig.StatusCode",
            "200",
        ),
        p(
            "Actions.member.2.FixedResponseConfig.MessageBody",
            PROTECTED_BODY,
        ),
        p(
            "Actions.member.2.FixedResponseConfig.ContentType",
            "text/plain",
        ),
    ];
    default_actions.sort_by(|left, right| left.0.cmp(&right.0));
    // The HTTPS listener those actions are attached to: "[HTTPS listeners] Information for
    // using Amazon Cognito to authenticate users" (`Action$AuthenticateCognitoConfig`), under
    // the certificate a client imported through Certificate Manager's own API.
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", &load_balancer_arn));
    form.push(p("Protocol", "HTTPS"));
    form.push(p("Port", "443"));
    form.push(p("Certificates.member.1.CertificateArn", &certificate_arn));
    for (name, value) in &default_actions {
        form.push((
            name.replace("Actions.member.", "DefaultActions.member."),
            value.clone(),
        ));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case CreateListener: expected 200, got {} body {}",
        reply.status, reply.body
    );
    let listener_arn = reply
        .text("ListenerArn")
        .expect("the create reports the listener ARN");
    make_active(engine, &load_balancer_arn);

    Fronted {
        user_pool_id,
        client_id,
        load_balancer_arn,
        listener_arn,
        dns_name,
        subject,
    }
}

/// The challenge one unauthenticated request is answered with: the `state` the authorization
/// request carried and the nonce the load balancer set beside it.
async fn challenge(router: &MultiServiceRouter, fronted: &Fronted, case: &str) -> (String, String) {
    let answered = send(router, "GET", CLIENT_HOST, &fronted.target("/"), &[]).await;
    assert_eq!(
        answered.status, FOUND,
        "case {case:?}: an unauthenticated request must be challenged, got {}",
        answered.status
    );
    let location = answered
        .header("location")
        .unwrap_or_else(|| panic!("case {case:?}: the challenge carries no Location"))
        .to_string();
    // The client is sent to the pool's own hosted authorization endpoint, which for a pool
    // THIS emulator holds is the address this emulator serves that pool's hosted pages at —
    // as the sign-in every case drives on that very address shows.
    assert!(
        location.starts_with(&format!(
            "{origin}/oauth2/authorize?",
            origin = served_ui_origin()
        )),
        "case {case:?}: expected the pool's hosted authorization endpoint, got {location:?}"
    );
    let nonce = answered
        .header("set-cookie")
        .and_then(|field| field.strip_prefix(&format!("{NONCE_COOKIE}=")))
        .and_then(|rest| rest.split(';').next())
        .unwrap_or_else(|| panic!("case {case:?}: the challenge sets no nonce cookie"))
        .to_string();
    let state = parameter(&location, "state")
        .unwrap_or_else(|| panic!("case {case:?}: the challenge carries no state"));
    (state, nonce)
}

/// One authorization code the pool's own sign-in pages hand this app client for the load
/// balancer's callback, carrying `state` back with it.
async fn signed_in_code(
    router: &MultiServiceRouter,
    fronted: &Fronted,
    case: &str,
    state: &str,
) -> String {
    let callback = fronted.callback();
    let query = encoded(&[
        ("client_id", &fronted.client_id),
        ("redirect_uri", &callback),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("state", state),
    ]);
    let page_at = format!("/login?{query}");
    let (status, _, page) = hosted(router, "GET", &page_at, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: the pool's sign-in page must be served, got {status}"
    );
    let form_token = hidden_input(case, &page, "_csrf");
    let submitted = encoded(&[
        ("username", USERNAME),
        ("password", PASSWORD),
        ("signInSubmitButton", "Sign in"),
        ("_csrf", &form_token),
    ]);
    let (status, headers, _) = hosted(router, "POST", &page_at, &submitted).await;
    assert_eq!(
        status, FOUND,
        "case {case:?}: a completed sign-in must redirect to the callback, got {status}"
    );
    let location = headers
        .iter()
        .find(|(name, _)| name == "location")
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| panic!("case {case:?}: the sign-in carries no Location"));
    assert!(
        location.starts_with(&callback),
        "case {case:?}: expected the registered callback, got {location:?}"
    );
    parameter(&location, "code")
        .unwrap_or_else(|| panic!("case {case:?}: the callback carries no code, got {location:?}"))
}

/// One rule whose authentication action names a user pool domain, and the authorization
/// endpoint a client it challenges must be sent to.
struct PublishedEndpoint {
    case: &'static str,
    /// The path the rule matches, and the domain its action names.
    pattern: &'static str,
    path: &'static str,
    domain: String,
    /// Whether the domain the action names is one a pool of this emulator is reached under,
    /// so this emulator answers the endpoint the client is sent to.
    served_here: bool,
}

/// RULE: the authorization endpoint a client is sent to is the hosted authorization server of
/// the user pool the action names, at an address the client can DIAL: for a pool THIS emulator
/// holds — by whichever of its names the action states — the address this emulator serves that
/// pool's hosted pages at, and for a pool outside it the authority Amazon Cognito publishes
/// the server on (a fully-qualified domain as it stands, a prefix under Amazon Cognito's own
/// regional name for it in the Region the pool's ARN names).
#[tokio::test]
async fn the_client_is_sent_to_the_pools_own_hosted_authorization_endpoint() {
    let (router, engine) = emulator();
    let fronted = fronted(&router, &engine).await;

    // The rows differ along what the rule generalises over: the FORM of the domain the action
    // names — an Amazon Cognito prefix of a pool this emulator holds, the fully-qualified name
    // that same pool is reached under, a prefix naming no pool of it, and a fully-qualified
    // domain naming no pool of it.
    let fully_qualified = hosted_ui_host(DOMAIN_PREFIX);
    let rows: &[PublishedEndpoint] = &[
        PublishedEndpoint {
            case: "the prefix domain of a pool this emulator holds",
            pattern: "/held*",
            path: "/held",
            domain: DOMAIN_PREFIX.to_string(),
            served_here: true,
        },
        PublishedEndpoint {
            case: "the fully-qualified name of that same pool's domain",
            pattern: "/qualified*",
            path: "/qualified",
            domain: fully_qualified,
            served_here: true,
        },
        PublishedEndpoint {
            case: "a prefix domain naming no pool of this emulator",
            pattern: "/unheld*",
            path: "/unheld",
            domain: "sign-in-elsewhere".to_string(),
            served_here: false,
        },
        PublishedEndpoint {
            case: "a fully-qualified domain naming no pool of this emulator",
            pattern: "/named*",
            path: "/named",
            domain: "auth.example.com".to_string(),
            served_here: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let member = "Actions.member.1.AuthenticateCognitoConfig";
        let mut fields = vec![
            p("Conditions.member.1.Field", "path-pattern"),
            p("Conditions.member.1.Values.member.1", row.pattern),
            p("Actions.member.1.Type", "authenticate-cognito"),
            p("Actions.member.1.Order", "1"),
            p(
                &format!("{member}.UserPoolArn"),
                &format!(
                    "arn:aws:cognito-idp:{REGION}:000000000000:userpool/{}",
                    fronted.user_pool_id
                ),
            ),
            p(&format!("{member}.UserPoolClientId"), &fronted.client_id),
            p(&format!("{member}.UserPoolDomain"), &row.domain),
            p(&format!("{member}.Scope"), SCOPE),
            p("Actions.member.2.Type", "fixed-response"),
            p("Actions.member.2.Order", "2"),
            p("Actions.member.2.FixedResponseConfig.StatusCode", "200"),
            p(
                "Actions.member.2.FixedResponseConfig.MessageBody",
                PROTECTED_BODY,
            ),
            p(
                "Actions.member.2.FixedResponseConfig.ContentType",
                "text/plain",
            ),
        ];
        let mut form = action("CreateRule");
        form.push(p("ListenerArn", &fronted.listener_arn));
        form.push(p("Priority", &(index + 1).to_string()));
        form.append(&mut fields);
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: CreateRule must answer 200, got {} body {}",
            row.case, reply.status, reply.body
        );
    }

    for row in rows {
        let answered = send(&router, "GET", CLIENT_HOST, &fronted.target(row.path), &[]).await;
        assert_eq!(
            answered.status, FOUND,
            "case {:?}: an unauthenticated request must be challenged, got {}",
            row.case, answered.status
        );
        let location = answered
            .header("location")
            .unwrap_or_else(|| panic!("case {:?}: the challenge carries no Location", row.case));
        // A pool this emulator HOLDS is reached at the address this emulator serves it at,
        // whichever of its names the action stated; a domain naming no pool of this emulator
        // names a provider outside it, whose own published authority is all there is — a
        // domain carrying labels of its own as it stands, and a single label under Amazon
        // Cognito's own regional name for it, in the Region the pool's ARN names.
        let expected = if row.served_here {
            format!("{origin}/oauth2/authorize?", origin = served_ui_origin())
        } else if row.domain.contains('.') {
            format!("https://{}/oauth2/authorize?", row.domain)
        } else {
            format!(
                "https://{}/oauth2/authorize?",
                hosted_ui_host(&row.domain)
            )
        };
        assert!(
            location.starts_with(&expected),
            "case {:?}: expected a Location under {expected:?}, got {location:?}",
            row.case
        );
        // And for a pool this emulator holds, THAT host is one this emulator answers: the
        // pool's own sign-in page is served there, so the client the challenge sent is not
        // sent nowhere. (A domain naming no pool of this emulator names a provider outside
        // it, which nothing here speaks for.)
        if row.served_here {
            let (status, _, page) = hosted_at(
                &router,
                location.split('/').nth(2).unwrap_or_default(),
                &format!(
                    "/login?{}",
                    encoded(&[
                        ("client_id", fronted.client_id.as_str()),
                        ("redirect_uri", fronted.callback().as_str()),
                        ("response_type", "code"),
                        ("scope", SCOPE),
                    ])
                ),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?}: the pool's own sign-in page must be served at {location:?}, got \
                 {status}",
                row.case
            );
            assert!(
                page.contains("_csrf"),
                "case {:?}: expected the pool's sign-in form at {location:?}, got {page:?}",
                row.case
            );
        }
        // Whichever address it names, the authorization request is this request's own.
        for carried in [
            format!("client_id={}", fronted.client_id),
            "response_type=code".to_string(),
            format!(
                "redirect_uri={}",
                ::url::form_urlencoded::byte_serialize(fronted.callback().as_bytes())
                    .collect::<String>()
            ),
        ] {
            assert!(
                location.contains(&carried),
                "case {:?}: expected {carried:?} in the Location, got {location:?}",
                row.case
            );
        }
    }
}

/// One answer at the load balancer's own callback: the query it carried and the cookie the
/// client brought back.
struct AtTheCallback {
    case: &'static str,
    /// Whether the answer carries the state this load balancer sent, and the nonce it set.
    carries_state: bool,
    carries_nonce: bool,
    /// The parameters the answer states beside the state, as the identity provider would.
    stated: &'static [(&'static str, &'static str)],
}

/// RULE: an authorization answer at the load balancer's own callback that is not a grant this
/// authorization server issued for this request authenticates nobody, and is refused with
/// HTTP 401 rather than with a fresh challenge.
#[tokio::test]
async fn an_answer_that_authenticates_nobody_is_refused_at_the_callback() {
    let (router, engine) = emulator();
    let fronted = fronted(&router, &engine).await;

    let rows: &[AtTheCallback] = &[
        AtTheCallback {
            case: "a code the authorization server never issued",
            carries_state: true,
            carries_nonce: true,
            stated: &[("code", "0123456789abcdef0123456789abcdef")],
        },
        AtTheCallback {
            case: "the provider's own error instead of a grant",
            carries_state: true,
            carries_nonce: true,
            stated: &[("error", "access_denied")],
        },
        AtTheCallback {
            case: "no grant at all",
            carries_state: true,
            carries_nonce: true,
            stated: &[],
        },
        AtTheCallback {
            case: "an empty grant",
            carries_state: true,
            carries_nonce: true,
            stated: &[("code", "")],
        },
        AtTheCallback {
            case: "a state this load balancer never sent",
            carries_state: false,
            carries_nonce: true,
            stated: &[
                ("code", "0123456789abcdef0123456789abcdef"),
                ("state", "a-state-the-client-wrote"),
            ],
        },
        AtTheCallback {
            case: "no state at all",
            carries_state: false,
            carries_nonce: true,
            stated: &[("code", "0123456789abcdef0123456789abcdef")],
        },
        AtTheCallback {
            case: "the nonce cookie left behind",
            carries_state: true,
            carries_nonce: false,
            stated: &[("code", "0123456789abcdef0123456789abcdef")],
        },
        AtTheCallback {
            case: "another nonce brought back",
            carries_state: true,
            carries_nonce: true,
            stated: &[("code", "0123456789abcdef0123456789abcdef")],
        },
    ];

    for row in rows {
        let (state, nonce) = challenge(&router, &fronted, row.case).await;
        let mut stated: Vec<(&str, &str)> = row.stated.to_vec();
        if row.carries_state {
            stated.push(("state", &state));
        }
        let carried = if row.case == "another nonce brought back" {
            format!("{NONCE_COOKIE}=ffffffffffffffffffffffffffffffff")
        } else {
            format!("{NONCE_COOKIE}={nonce}")
        };
        let headers: Vec<(&str, &str)> = if row.carries_nonce {
            vec![("cookie", carried.as_str())]
        } else {
            Vec::new()
        };
        let target = format!("{}?{}", fronted.target(CALLBACK_PATH), encoded(&stated));
        let answered = send(&router, "GET", CLIENT_HOST, &target, &headers).await;
        assert_eq!(
            answered.status, UNAUTHORIZED,
            "case {:?}: expected HTTP {UNAUTHORIZED}, got {} body {:?}",
            row.case, answered.status, answered.body
        );
        assert!(
            answered.header("location").is_none(),
            "case {:?}: a failed authentication must not be a fresh challenge, got {:?}",
            row.case,
            answered.header("location")
        );
        let sealed = answered
            .header("set-cookie")
            .filter(|field| field.starts_with(SESSION_COOKIE));
        assert!(
            sealed.is_none(),
            "case {:?}: no session may be sealed for it, got {sealed:?}",
            row.case
        );
    }
}

/// RULE (the other side of it): a code the pool's own sign-in pages handed this app client
/// for this callback IS exchanged, which seals the session that admits the next request to
/// the action behind it — and that code is redeemable once.
#[tokio::test]
async fn a_grant_the_authorization_server_issued_completes_the_sign_in() {
    let (router, engine) = emulator();
    let fronted = fronted(&router, &engine).await;
    let case = "a grant the pool issued";

    let (state, nonce) = challenge(&router, &fronted, case).await;
    let code = signed_in_code(&router, &fronted, case, &state).await;
    let carried = format!("{NONCE_COOKIE}={nonce}");
    let target = format!(
        "{}?{}",
        fronted.target(CALLBACK_PATH),
        encoded(&[("code", code.as_str()), ("state", state.as_str())])
    );
    let answered = send(
        &router,
        "GET",
        CLIENT_HOST,
        &target,
        &[("cookie", carried.as_str())],
    )
    .await;
    assert_eq!(
        answered.status, FOUND,
        "case {case:?}: a completed exchange must send the client back, got {} body {:?}",
        answered.status, answered.body
    );
    assert_eq!(
        answered.header("location"),
        Some(format!("https://{CLIENT_HOST}/").as_str()),
        "case {case:?}: expected the address the client was going to, got {:?}",
        answered.header("location")
    );
    let session = answered
        .header("set-cookie")
        .and_then(|field| field.strip_prefix(&format!("{SESSION_COOKIE}=")))
        .and_then(|rest| rest.split(';').next())
        .unwrap_or_else(|| panic!("case {case:?}: no session cookie was sealed"))
        .to_string();

    // The session the load balancer sealed admits the next request to the action behind the
    // authentication action, which is the body a client sees only once its user is
    // authenticated.
    let admitted = send(
        &router,
        "GET",
        CLIENT_HOST,
        &fronted.target("/"),
        &[("cookie", &format!("{SESSION_COOKIE}={session}"))],
    )
    .await;
    assert_eq!(
        (admitted.status, admitted.body.as_str()),
        (200, PROTECTED_BODY),
        "case {case:?}: the session must admit the request, got {} body {:?}",
        admitted.status,
        admitted.body
    );

    // What the target is told about that user, read off the session the load balancer holds:
    // the access token the pool issued, the subject it identifies the user by, and the user's
    // claims as a JWT this load balancer signed under ES256.
    let state_handle = elb::service_state(&*engine).expect("the shared engine holds the ELBv2 store");
    let (access_token, subject, claims_jws, key_set) = {
        let mut store = state_handle.lock();
        let key = store
            .authenticated_sessions
            .claims_signing_key()
            .expect("the load balancer holds a signing key")
            .clone();
        let held = store
            .authenticated_sessions
            .presented(
                &session,
                &fronted.load_balancer_arn,
                std::time::SystemTime::now(),
            )
            .unwrap_or_else(|| panic!("case {case:?}: the sealed session must be held"));
        (
            held.access_token.clone(),
            held.subject.clone(),
            held.claims_jws.clone(),
            ::service_common::jws_signing::key_set([&key]),
        )
    };
    assert!(
        !access_token.is_empty(),
        "case {case:?}: the session must carry the access token the pool issued"
    );
    assert_eq!(
        subject, fronted.subject,
        "case {case:?}: expected the pool's own subject for the user, got {subject:?}"
    );
    let verified = ::service_common::jwt::verify(&claims_jws, &key_set)
        .unwrap_or_else(|defect| panic!("case {case:?}: the claims do not verify: {defect}"));
    assert_eq!(
        verified.algorithm,
        ::service_common::jws_signing::ES256,
        "case {case:?}: expected claims signed under ES256, got {:?}",
        verified.algorithm
    );
    assert_eq!(
        verified.claim_str("sub"),
        Some(fronted.subject.as_str()),
        "case {case:?}: expected the user's own subject in the claims, got {:?}",
        verified.claims
    );

    // "the client MUST NOT use the authorization code more than once" (RFC 6749 §4.1.2): the
    // same code brought back again authenticates nobody.
    let replayed = "the same grant brought back twice";
    let (state, nonce) = challenge(&router, &fronted, replayed).await;
    let carried = format!("{NONCE_COOKIE}={nonce}");
    let target = format!(
        "{}?{}",
        fronted.target(CALLBACK_PATH),
        encoded(&[("code", code.as_str()), ("state", state.as_str())])
    );
    let again = send(
        &router,
        "GET",
        CLIENT_HOST,
        &target,
        &[("cookie", carried.as_str())],
    )
    .await;
    assert_eq!(
        again.status, UNAUTHORIZED,
        "case {replayed:?}: expected HTTP {UNAUTHORIZED}, got {} body {:?}",
        again.status, again.body
    );

    // And a session cookie the CLIENT wrote names no session this load balancer sealed, so
    // its user is not authenticated: it is challenged exactly as a request carrying none.
    let forged = send(
        &router,
        "GET",
        CLIENT_HOST,
        &fronted.target("/"),
        &[("cookie", &format!("{SESSION_COOKIE}-0=forged-by-the-client"))],
    )
    .await;
    assert_eq!(
        forged.status, FOUND,
        "case a forged session cookie: expected the challenge, got {} body {:?}",
        forged.status, forged.body
    );
    assert!(
        forged.body != PROTECTED_BODY,
        "case a forged session cookie: it must never reach the action behind the guard"
    );

    // The pool the sign-in was completed against is the one the action names, read back
    // through the operation that reports a pool's domain.
    let described = cognito(
        &router,
        "DescribeUserPoolDomain",
        &json!({ "Domain": DOMAIN_PREFIX }),
    )
    .await;
    assert_eq!(
        described["DomainDescription"]["UserPoolId"],
        json!(fronted.user_pool_id),
        "case {case:?}: expected the pool the action names, got {described}"
    );
}
