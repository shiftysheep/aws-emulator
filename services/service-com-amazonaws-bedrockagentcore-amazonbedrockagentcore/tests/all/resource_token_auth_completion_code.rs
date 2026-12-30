// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the COMPLETION CODE of the AgentCore identity plane's OAuth2
//! resource-token flow.
//!
//! The rule under test: a user authorization session whose flow named an address to return to is
//! issued one single-use completion code when its USER authorizes it, published only by being
//! appended to the redirect that address receives as the `completion_code` query parameter, and
//! `CompleteResourceTokenAuth` confirms such a session only for a request presenting exactly that
//! code. A session whose flow named no address to return to has no redirect for a code to travel
//! on, so it is issued none and is confirmed with none — which is why the member carrying the
//! code is optional on the call. Every other presented code is the one refusal class of the
//! session gate: `AccessDeniedException` (403) with the single fixed sentence of that gate, which
//! quotes nothing of the request and binds nothing.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! and the user's own half of the flow is driven as a user agent drives it: the address is opened
//! and the decision the page states is posted.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::resource_oauth2_tokens::{
    discovery_config, emulator, error_code, held_provider, post, user_token, COMPLETE_ROUTE,
    PROVIDER, TOKEN_ROUTE, WORKLOAD,
};
use super::resource_token_auth_consent::{decision_address, fetch};

/// The user every case's flow is started for.
const USER: &str = "user-1";

/// `CreateWorkloadIdentity`, of the CONTROL plane: where the addresses a flow of this identity
/// may be returned to are configured.
const CREATE_IDENTITY_ROUTE: &str = "/identities/CreateWorkloadIdentity";

/// The address every case's flow asks to be returned to, which the workload identity allows.
const RETURN_URL: &str = "https://app.example/return";

/// The one sentence the plane refuses a resource-token session it does not accept with: fixed
/// text carrying no part of the request. Spelled out here rather than read off the emulator, so
/// the assertion states the expectation instead of restating the code.
const SESSION_REFUSED_MESSAGE: &str = "Invalid or expired session";

/// The line an authorization's answer states the redirect on.
const REDIRECT_LINE_PREFIX: &str = "Return to: ";

/// One flow of this suite: the session the initiation handed out and the address its user
/// authorizes it at.
struct StartedFlow {
    session_uri: String,
    authorization_url: String,
}

/// Mount the emulator with the provider every case obtains a token of and a workload identity
/// that allows [`RETURN_URL`], which is what a flow naming it is held against.
async fn emulator_with_a_return_url() -> MultiServiceRouter {
    let (router, engine) = emulator();
    held_provider(&engine, PROVIDER, "GithubOauth2", discovery_config("gh-client"));
    let (status, created) = post(
        &router,
        CREATE_IDENTITY_ROUTE,
        json!({"name": WORKLOAD, "allowedResourceOauth2ReturnUrls": [RETURN_URL]}),
    )
    .await;
    assert_eq!(
        status, 201,
        "creating the workload identity answers 201: {created}"
    );
    router
}

/// Start one three-legged flow, naming `return_url` as the address to return to when it names
/// one.
async fn start_flow(
    router: &MultiServiceRouter,
    token: &str,
    return_url: Option<&str>,
) -> StartedFlow {
    let mut request = json!({
        "workloadIdentityToken": token,
        "resourceCredentialProviderName": PROVIDER,
        "oauth2Flow": "USER_FEDERATION",
        "scopes": ["read"],
    });
    if let Some(return_url) = return_url {
        request["resourceOauth2ReturnUrl"] = json!(return_url);
    }
    let (status, started) = post(router, TOKEN_ROUTE, request).await;
    assert_eq!(status, 200, "starting the flow answers 200: {started}");
    let flow = StartedFlow {
        session_uri: started["sessionUri"].as_str().unwrap_or_default().to_string(),
        authorization_url: started["authorizationUrl"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    };
    assert!(
        !flow.session_uri.is_empty() && !flow.authorization_url.is_empty(),
        "starting the flow must hand out a session and the address it is authorized at, got \
         {started}"
    );
    flow
}

/// Record the USER's authorization of `flow` at the address the initiation handed out, and
/// answer the document that authorization was answered with — which is where the redirect, and
/// so the completion code, is published.
async fn user_authorizes(case: &str, router: &MultiServiceRouter, flow: &StartedFlow) -> String {
    let page = fetch(router, "GET", &flow.authorization_url).await;
    assert_eq!(
        page.status, 200,
        "case {case:?}: expected the consent page, got {} with {:?}",
        page.status, page.document
    );
    let allow = decision_address(case, &page.document, "Authorize");
    let recorded = fetch(router, "POST", &allow).await;
    assert_eq!(
        recorded.status, 200,
        "case {case:?}: expected the authorization recorded, got {} with {:?}",
        recorded.status, recorded.document
    );
    recorded.document
}

/// The redirect `answered` states, and the completion code it carries.
fn redirect_of(case: &str, answered: &str) -> (String, String) {
    let redirect = answered
        .lines()
        .find_map(|line| line.strip_prefix(REDIRECT_LINE_PREFIX))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the authorization must state the redirect, got {answered:?}")
        })
        .to_string();
    let field = format!("{}=", agentcore::state::RESOURCE_TOKEN_AUTH_COMPLETION_CODE_FIELD);
    let code = redirect
        .split_once(field.as_str())
        .map(|(_address, code)| code.to_string())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the redirect must carry the completion code, got {redirect:?}")
        });
    (redirect, code)
}

/// `CompleteResourceTokenAuth` for `session_uri`, presenting `completion_code` when the request
/// carries one.
async fn complete(
    router: &MultiServiceRouter,
    session_uri: &str,
    completion_code: Option<&str>,
) -> (u16, Value) {
    let mut request = json!({"sessionUri": session_uri, "userIdentifier": {"userId": USER}});
    if let Some(completion_code) = completion_code {
        request["completionCode"] = json!(completion_code);
    }
    post(router, COMPLETE_ROUTE, request).await
}

/// Assert the confirmation of `session_uri` is refused with the one fixed sentence of the
/// session gate, quoting neither the session nor the code it presented.
async fn assert_refused(
    case: &str,
    router: &MultiServiceRouter,
    session_uri: &str,
    completion_code: Option<&str>,
) {
    let (status, body) = complete(router, session_uri, completion_code).await;
    assert_eq!(
        status, 403,
        "case {case:?}: expected HTTP 403, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "AccessDeniedException",
        "case {case:?}: expected AccessDeniedException, got {body:?}"
    );
    let message = body["message"].as_str().unwrap_or_default().to_string();
    assert_eq!(
        message, SESSION_REFUSED_MESSAGE,
        "case {case:?}: expected {SESSION_REFUSED_MESSAGE:?}, got {body:?}"
    );
    assert!(
        !message.contains(session_uri)
            && completion_code.is_none_or(|code| !message.contains(code)),
        "case {case:?}: the sentence must carry no part of the request, got {body:?}"
    );
}

/// Whether the flow `session_uri` belongs to has been answered the resource's access token.
async fn token_is_due(router: &MultiServiceRouter, token: &str, session_uri: &str) -> bool {
    let (status, answered) = post(
        router,
        TOKEN_ROUTE,
        json!({
            "workloadIdentityToken": token,
            "resourceCredentialProviderName": PROVIDER,
            "oauth2Flow": "USER_FEDERATION",
            "scopes": ["read"],
            "sessionUri": session_uri,
        }),
    )
    .await;
    assert_eq!(status, 200, "asking the flow again answers 200: {answered}");
    answered["accessToken"]
        .as_str()
        .is_some_and(|issued| !issued.is_empty())
}

/// RULE: a session whose flow named an address to return to is confirmed only by a request
/// presenting the completion code that session's own authorization issued, which is published by
/// being appended to the redirect that address received and nowhere else.
///
/// The rows span what a request can present instead: no code at all, the code issued for another
/// session of the same user, one character of the code changed, the code cut short, and a code of
/// the same shape this plane never issued.
#[tokio::test]
async fn a_session_with_a_redirect_is_confirmed_only_with_the_code_that_redirect_carried() {
    let router = emulator_with_a_return_url().await;
    let token = user_token(&router, USER).await;
    let flow = start_flow(&router, &token, Some(RETURN_URL)).await;
    let beside_it = start_flow(&router, &token, Some(RETURN_URL)).await;    assert_ne!(
        flow.session_uri, beside_it.session_uri,
        "each initiation must hand out a session of its own"
    );

    // Opening the address publishes no code: there is nothing to publish until the USER has
    // authorized, which is what issues one.
    let page = fetch(&router, "GET", &flow.authorization_url).await;
    assert!(
        !page
            .document
            .contains(agentcore::state::RESOURCE_TOKEN_AUTH_COMPLETION_CODE_FIELD),
        "case \"the address merely opened\": expected no completion code on the consent page, got \
         {:?}",
        page.document
    );

    let answered = user_authorizes("the user authorizes", &router, &flow).await;
    let (redirect, code) = redirect_of("the user authorizes", &answered);
    assert_eq!(
        redirect,
        format!(
            "{RETURN_URL}?{}={code}",
            agentcore::state::RESOURCE_TOKEN_AUTH_COMPLETION_CODE_FIELD
        ),
        "expected the code appended to the address the flow asked to return to, got {redirect:?}"
    );
    // `CompletionCode` is `@length(..128)` with the pattern `^[A-Za-z0-9_-]+$` (source:
    // smithy_query query="operation" operation="CompleteResourceTokenAuth"), so the code the
    // redirect carries is one the call it is handed back on accepts.
    let modelled = regex::Regex::new("^[A-Za-z0-9_-]+$").expect("the modelled pattern compiles");
    assert!(
        modelled.is_match(&code) && !code.is_empty() && code.len() <= 128,
        "expected a code inside the modelled shape, got {code:?}"
    );

    let (_other_redirect, other_code) = redirect_of(
        "another session of the same user",
        &user_authorizes("another session of the same user", &router, &beside_it).await,
    );
    assert_ne!(
        code, other_code,
        "expected each session its own completion code"
    );

    let changed = {
        let mut rest = code.clone();
        let last = rest.pop().unwrap_or('a');
        format!("{rest}{}", if last == 'a' { 'b' } else { 'a' })
    };
    let cut_short = code[..code.len() - 1].to_string();
    let never_issued = "A".repeat(code.len());
    let rows: Vec<(&str, Option<&str>)> = vec![
        ("no code at all", None),
        ("the code issued for another session", Some(&other_code)),
        ("one character of the code changed", Some(&changed)),
        ("the code cut short", Some(&cut_short)),
        ("a code of the same shape this plane never issued", Some(&never_issued)),
        (
            "a three-character code this plane never issued",
            Some("Qx7"),
        ),
    ];
    for (case, presented) in rows {
        assert_refused(case, &router, &flow.session_uri, presented).await;
        // The refusal binds nothing: the flow is where it was, with no token of the resource.
        assert!(
            !token_is_due(&router, &token, &flow.session_uri).await,
            "case {case:?}: expected the refusal to confirm nothing, so no token is due"
        );
    }

    // The code the redirect carried confirms the session it was issued for, and the token the
    // flow was started for is due only now.
    let (status, confirmed) = complete(&router, &flow.session_uri, Some(&code)).await;
    assert_eq!(
        status, 200,
        "case \"the code the redirect carried\": expected HTTP 200, got {status} with {confirmed:?}"
    );
    assert!(
        confirmed.as_object().is_none_or(|members| members.is_empty()),
        "case \"the code the redirect carried\": expected the modelled empty output, got \
         {confirmed:?}"
    );
    assert!(
        token_is_due(&router, &token, &flow.session_uri).await,
        "case \"a confirmed session\": expected the resource's token to be due"
    );
    // Confirming it again with the same code states the same confirmation rather than a second
    // one, and the code still completes no other session.
    let (status, again) = complete(&router, &flow.session_uri, Some(&code)).await;
    assert_eq!(
        status, 200,
        "case \"confirmed again\": expected HTTP 200, got {status} with {again:?}"
    );
    assert_refused(
        "the confirmed session's code presented for another session",
        &router,
        &beside_it.session_uri,
        Some(&code),
    )
    .await;
}

/// RULE: a session whose flow named no address to return to has no redirect for a completion code
/// to travel on, so none is issued, the confirmation takes none, and a code that session was
/// never issued confirms nothing.
#[tokio::test]
async fn a_session_with_no_redirect_is_issued_no_code_and_is_confirmed_without_one() {
    let router = emulator_with_a_return_url().await;
    let token = user_token(&router, USER).await;
    let flow = start_flow(&router, &token, None).await;
    let answered = user_authorizes("the user authorizes", &router, &flow).await;
    assert!(
        !answered.contains(REDIRECT_LINE_PREFIX)
            && !answered.contains(agentcore::state::RESOURCE_TOKEN_AUTH_COMPLETION_CODE_FIELD),
        "case \"a flow that named no address to return to\": expected no redirect and no code, got \
         {answered:?}"
    );

    // A code such a session was never issued confirms nothing, whatever it looks like.
    for (case, presented) in [
        ("a code of the shape a redirect carries", "Ab-cD_0123456789"),
        ("a short code of the shape one takes", "Qx7"),
    ] {
        assert_refused(case, &router, &flow.session_uri, Some(presented)).await;
        assert!(
            !token_is_due(&router, &token, &flow.session_uri).await,
            "case {case:?}: expected the refusal to confirm nothing, so no token is due"
        );
    }

    let (status, confirmed) = complete(&router, &flow.session_uri, None).await;
    assert_eq!(
        status, 200,
        "case \"confirmed with no code\": expected HTTP 200, got {status} with {confirmed:?}"
    );
    assert!(
        token_is_due(&router, &token, &flow.session_uri).await,
        "case \"a confirmed session\": expected the resource's token to be due"
    );
}

/// RULE: a `completionCode` outside the constraints the model publishes for it is refused with a
/// 400 `ValidationException` and confirms nothing, while a value inside them reaches the session
/// gate.
///
/// The rows span both published constraints: the pattern `^[A-Za-z0-9_-]+$` (an empty value, a
/// value carrying a space, and one carrying a character the pattern refuses) and the
/// `@length(..128)` (one character past it), with the longest value the length admits reaching
/// the gate (source: smithy_query query="operation" operation="CompleteResourceTokenAuth").
#[tokio::test]
async fn a_completion_code_outside_its_modelled_constraints_is_refused_with_400() {
    let router = emulator_with_a_return_url().await;
    let token = user_token(&router, USER).await;
    let flow = start_flow(&router, &token, Some(RETURN_URL)).await;
    let answered = user_authorizes("the user authorizes", &router, &flow).await;    let (_redirect, code) = redirect_of("the user authorizes", &answered);

    let past_length = "a".repeat(129);
    let longest = "a".repeat(128);
    let rows: Vec<(&str, &str)> = vec![
        ("an empty code", ""),
        ("a code carrying a space", "Ab cD"),
        ("a code carrying a character the pattern refuses", "Ab.cD"),
        ("one character past the published length", past_length.as_str()),
    ];
    for (case, presented) in rows {
        let (status, body) = complete(&router, &flow.session_uri, Some(presented)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body:?}"
        );
        assert!(
            !token_is_due(&router, &token, &flow.session_uri).await,
            "case {case:?}: expected a refused request to confirm nothing"
        );
    }

    // The longest value the length admits is inside the model, so it reaches the gate and is
    // refused there, as every code that is not the session's own is.
    assert_refused(
        "the longest code the length admits",
        &router,
        &flow.session_uri,
        Some(longest.as_str()),
    )
    .await;
    // And the session's own code still confirms it afterwards: none of the refusals above spent
    // anything.
    let (status, confirmed) = complete(&router, &flow.session_uri, Some(&code)).await;
    assert_eq!(
        status, 200,
        "case \"the session's own code\": expected HTTP 200, got {status} with {confirmed:?}"
    );
}
