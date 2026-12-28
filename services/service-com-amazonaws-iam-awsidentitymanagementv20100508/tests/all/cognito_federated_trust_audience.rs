// SPDX-License-Identifier: CC0-1.0

//! The AUDIENCE a role's trust policy has to bind an Amazon Cognito Identity federation to,
//! end to end over the awsQuery wire.
//!
//! RULE: a statement that ALLOWS the web-identity assume
//! (`state::WEB_IDENTITY_ASSUME_ACTION`) to the Amazon Cognito Identity federated principal
//! (`state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL`) has to narrow it to the identity pools it
//! trusts through that provider's audience condition key
//! (`state::audience_condition_key`) — "the trust policies of these roles … must contain the
//! cognito-identity.amazonaws.com:aud condition key to restrict role assumption to users from
//! your intended identity pools. A policy that trusts Amazon Cognito identity pools without
//! this condition creates a risk that a user from an unintended identity pool can assume the
//! role" (`AssumeRoleWithWebIdentity$RoleArn`, the STS model). IAM refuses a document that
//! narrows it to none with the modelled `MalformedPolicyDocumentException` (HTTP 400, awsQuery
//! code `MalformedPolicyDocument`) and
//! `state::trust_policy_missing_audience_condition`, and writes nothing: a refused
//! `CreateRole` mints no role (a following `GetRole` answers `NoSuchEntity`) and a refused
//! `UpdateAssumeRolePolicy` leaves the document the role already held.
//!
//! No single recorded request is the specification, so each suite is a TABLE whose rows differ
//! along what the rule generalises over: how the audience is stated (pinned, excluded,
//! set-qualified, `IfExists`, in another casing) or left out, how the action element is written
//! (in full, through a wildcard, in a list, as another STS action), how the principal element is
//! written (one value, a list, another casing, another principal type), which provider is
//! federated, which statement of the document carries the grant, the effect it declares, and the
//! operation that writes the member.
//!
//! The awsQuery harness (router, call, element, error_code, document_element) is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::user_lifecycle::{call, document_element, element, error_code, router};

/// An identity pool id, in the `REGION:GUID` form Amazon Cognito Identity mints one in — the
/// value an audience condition pins a federation to.
const POOL_ID: &str = "eu-west-1:7b5a1f0c-1f2e-4a5b-8c9d-0e1f2a3b4c5d";

/// A second pool, for the rows that pin two audiences or exclude one.
const OTHER_POOL_ID: &str = "ap-southeast-2:1a2b3c4d-5e6f-4071-8293-a4b5c6d7e8f9";

/// The trust policy every role this suite starts from: a federation IAM accepts, so a refused
/// update can be shown to have left it alone.
fn held_trust_policy() -> String {
    statement(&format!(
        "\"Effect\":\"Allow\",\"Principal\":{{\"Federated\":\"{}\"}},\"Action\":\"{}\",\
         \"Condition\":{{\"StringEquals\":{{\"{}\":\"{POOL_ID}\"}}}}",
        state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL,
        state::WEB_IDENTITY_ASSUME_ACTION,
        state::audience_condition_key(state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL),
    ))
}

/// A policy document whose `Statement` is the one statement whose members `members` spells.
fn statement(members: &str) -> String {
    format!("{{\"Version\":\"2012-10-17\",\"Statement\":[{{{members}}}]}}")
}

/// A statement granting `action` to the `Federated` principal `principal`, narrowed by
/// `condition` when a row states one.
fn federated(principal: &str, action: &str, condition: Option<&str>) -> String {
    let condition = condition
        .map(|condition| format!(",\"Condition\":{condition}"))
        .unwrap_or_default();
    statement(&format!(
        "\"Effect\":\"Allow\",\"Principal\":{{\"Federated\":{principal}\
         }},\"Action\":{action}{condition}"
    ))
}

/// The Cognito Identity provider, quoted as a principal element's one value.
fn cognito() -> String {
    format!("\"{}\"", state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL)
}

/// The web-identity assume, quoted as an action element's one value.
fn assume() -> String {
    format!("\"{}\"", state::WEB_IDENTITY_ASSUME_ACTION)
}

/// A `Condition` element stating `operator` over `key` with the value `value`.
fn condition(operator: &str, key: &str, value: &str) -> String {
    format!("{{\"{operator}\":{{\"{key}\":\"{value}\"}}}}")
}

/// The audience condition key of the Cognito Identity provider.
fn audience_key() -> String {
    state::audience_condition_key(state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL)
}

/// Documents the rule REFUSES, each with the provider its refusal has to name.
fn refused_documents() -> Vec<(String, String, String)> {
    let amr = "cognito-identity.amazonaws.com:amr";
    let mixed_case = "Cognito-Identity.AmazonAWS.com";
    vec![
        (
            "no condition at all".to_string(),
            federated(&cognito(), &assume(), None),
            state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL.to_string(),
        ),
        (
            "a condition over the authentication methods alone".to_string(),
            federated(
                &cognito(),
                &assume(),
                Some(&condition(
                    "ForAnyValue:StringLike",
                    amr,
                    "unauthenticated",
                )),
            ),
            state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL.to_string(),
        ),
        (
            "a condition over the subject alone".to_string(),
            federated(
                &cognito(),
                &assume(),
                Some(&condition(
                    "StringEquals",
                    "cognito-identity.amazonaws.com:sub",
                    "a-subject",
                )),
            ),
            state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL.to_string(),
        ),
        (
            "the assume named through the service wildcard".to_string(),
            federated(&cognito(), "\"sts:*\"", None),
            state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL.to_string(),
        ),
        (
            "every action".to_string(),
            federated(&cognito(), "\"*\"", None),
            state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL.to_string(),
        ),
        (
            "the assume among a list of actions".to_string(),
            federated(
                &cognito(),
                &format!(
                    "[\"sts:TagSession\",\"{}\"]",
                    state::WEB_IDENTITY_ASSUME_ACTION
                ),
                None,
            ),
            state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL.to_string(),
        ),
        (
            "the provider beside another federated principal".to_string(),
            federated(
                &format!(
                    "[\"accounts.google.com\",\"{}\"]",
                    state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL
                ),
                &assume(),
                None,
            ),
            state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL.to_string(),
        ),
        (
            "the provider written in another casing".to_string(),
            federated(&format!("\"{mixed_case}\""), &assume(), None),
            mixed_case.to_string(),
        ),
        (
            "an audienced grant beside an unaudienced one".to_string(),
            format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[\
                 {{\"Effect\":\"Allow\",\"Principal\":{{\"Federated\":{}}},\
                 \"Action\":{},\"Condition\":{}}},\
                 {{\"Effect\":\"Allow\",\"Principal\":{{\"Federated\":{}}},\"Action\":{}}}]}}",
                cognito(),
                assume(),
                condition("StringEquals", &audience_key(), POOL_ID),
                cognito(),
                assume(),
            ),
            state::COGNITO_IDENTITY_FEDERATED_PRINCIPAL.to_string(),
        ),
    ]
}

/// Documents the rule ACCEPTS: the audience is stated, or the statement is no grant of the
/// Cognito web-identity assume at all.
fn accepted_documents() -> Vec<(String, String)> {
    let audience = audience_key();
    let amr = "cognito-identity.amazonaws.com:amr";
    vec![
        (
            "the documented form: the audience pinned to one pool".to_string(),
            federated(
                &cognito(),
                &assume(),
                Some(&condition("StringEquals", &audience, POOL_ID)),
            ),
        ),
        (
            "the audience pinned beside an authentication-method condition".to_string(),
            federated(
                &cognito(),
                &assume(),
                Some(&format!(
                    "{{\"StringEquals\":{{\"{audience}\":\"{POOL_ID}\"}},\
                     \"ForAnyValue:StringLike\":{{\"{amr}\":\"authenticated\"}}}}"
                )),
            ),
        ),
        (
            "the audience stated under a set-qualified operator".to_string(),
            federated(
                &cognito(),
                &assume(),
                Some(&condition("ForAnyValue:StringLike", &audience, POOL_ID)),
            ),
        ),
        (
            "the audience stated under the IfExists spelling".to_string(),
            federated(
                &cognito(),
                &assume(),
                Some(&condition("StringEqualsIfExists", &audience, POOL_ID)),
            ),
        ),
        (
            "the audience EXCLUDED rather than pinned".to_string(),
            federated(
                &cognito(),
                &assume(),
                Some(&condition("StringNotEquals", &audience, OTHER_POOL_ID)),
            ),
        ),
        (
            "the audience key written in another casing".to_string(),
            federated(
                &cognito(),
                &assume(),
                Some(&condition(
                    "StringEquals",
                    "Cognito-Identity.AmazonAWS.com:AUD",
                    POOL_ID,
                )),
            ),
        ),
        (
            "another web-identity provider, which AWS asks no audience of".to_string(),
            federated("\"accounts.google.com\"", &assume(), None),
        ),
        (
            "the provider trusted for another STS action only".to_string(),
            federated(&cognito(), "\"sts:TagSession\"", None),
        ),
        (
            "a DENY of the unaudienced federation, which grants nothing".to_string(),
            statement(&format!(
                "\"Effect\":\"Deny\",\"Principal\":{{\"Federated\":{}}},\"Action\":{}",
                cognito(),
                assume()
            )),
        ),
    ]
}

/// One `CreateRole` call carrying `document` as the role's trust policy.
async fn create_role(
    router: &smithy_server_runtime::MultiServiceRouter,
    role_name: &str,
    document: &str,
) -> (u16, String) {
    call(
        router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", document),
        ],
    )
    .await
}

/// One `UpdateAssumeRolePolicy` call carrying `document`.
async fn update_trust_policy(
    router: &smithy_server_runtime::MultiServiceRouter,
    role_name: &str,
    document: &str,
) -> (u16, String) {
    call(
        router,
        "UpdateAssumeRolePolicy",
        &[("RoleName", role_name), ("PolicyDocument", document)],
    )
    .await
}

/// The trust policy `GetRole` reports, percent-decoded back to the plain JSON a caller sent.
async fn reported_trust_policy(
    router: &smithy_server_runtime::MultiServiceRouter,
    role_name: &str,
) -> String {
    let (status, body) = call(router, "GetRole", &[("RoleName", role_name)]).await;
    assert_eq!(
        status, 200,
        "case {role_name:?}: GetRole must succeed, got {status}: {body}"
    );
    document_element(&body, "AssumeRolePolicyDocument")
}

/// Assert one refusal: the status, the modelled awsQuery code and the sentence naming the
/// provider the document federated and that provider's own audience key.
fn assert_missing_audience(case: &str, status: u16, body: &str, provider: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status}: {body}"
    );
    assert_eq!(
        error_code(body),
        "MalformedPolicyDocument",
        "case {case:?}: expected the modelled awsQuery code, got {body}"
    );
    let message = element(body, "Message");
    // The sentence itself, written out here rather than taken from the clause under test, so
    // the wire text is pinned: fixed apart from the provider the submitted document spelled,
    // which the audience condition key it names is built from.
    let expected = format!(
        "Trust policy with trusted principal {provider} must evaluate, using StringEquals, \
         StringLike or StringEqualsIgnoreCase, {provider}:aud which is not scoped to all."
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected IAM's missing-audience sentence, got {message:?}"
    );
    assert_eq!(
        message,
        state::trust_policy_missing_audience_condition(provider),
        "case {case:?}: the wire must carry the one shared clause's sentence, got {message:?}"
    );
}

/// RULE: `CreateRole` refuses a trust policy that allows the Cognito web-identity assume
/// without an audience condition, and mints no role.
#[tokio::test]
async fn creating_a_role_whose_cognito_federation_names_no_audience_is_refused() {
    let router = router();
    for (index, (case, document, provider)) in refused_documents().into_iter().enumerate() {
        let role_name = format!("cognito-audience-refused-{index}");
        let (status, body) = create_role(&router, &role_name, &document).await;
        assert_missing_audience(&case, status, &body, &provider);

        // Nothing was persisted: the name the refused create carried resolves to no role.
        let (get_status, got) = call(&router, "GetRole", &[("RoleName", &role_name)]).await;
        assert_eq!(
            get_status, 404,
            "case {case:?}: a refused create must persist nothing, got {get_status}: {got}"
        );
        assert_eq!(
            error_code(&got),
            "NoSuchEntity",
            "case {case:?}: expected the modelled absence code, got {got}"
        );
    }
}

/// RULE: a trust policy whose Cognito federation IS narrowed to an audience — and one that
/// grants that federation nothing — is stored, and `GetRole` reports it.
#[tokio::test]
async fn a_cognito_federation_narrowed_to_an_audience_is_stored_and_read_back() {
    let router = router();
    for (index, (case, document)) in accepted_documents().into_iter().enumerate() {
        let role_name = format!("cognito-audience-accepted-{index}");
        let (status, body) = create_role(&router, &role_name, &document).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be accepted, got {status}: {body}"
        );
        let reported = reported_trust_policy(&router, &role_name).await;
        assert_eq!(
            reported, document,
            "case {case:?}: expected the stored document to read back, got {reported:?}"
        );
    }
}

/// RULE: `UpdateAssumeRolePolicy` writes the same member, so it reads the same condition — and
/// a refused update leaves the role with the document it already held, while a document that
/// names the audience replaces it.
#[tokio::test]
async fn replacing_a_trust_policy_reads_the_cognito_audience_condition_too() {
    let router = router();
    let role_name = "CognitoAudienceTarget";
    let held = held_trust_policy();
    let (status, body) = create_role(&router, role_name, &held).await;
    assert_eq!(status, 200, "the role must be created, got {status}: {body}");

    for (case, document, provider) in refused_documents() {
        let (status, body) = update_trust_policy(&router, role_name, &document).await;
        assert_missing_audience(&case, status, &body, &provider);
        let reported = reported_trust_policy(&router, role_name).await;
        assert_eq!(
            reported, held,
            "case {case:?}: a refused update must leave the held policy alone, got {reported:?}"
        );
    }

    // The same federation, narrowed to another pool, replaces it: the refusal is about the
    // missing condition and not about federating the provider.
    let replacement = federated(
        &cognito(),
        &assume(),
        Some(&condition("StringEquals", &audience_key(), OTHER_POOL_ID)),
    );
    let (status, body) = update_trust_policy(&router, role_name, &replacement).await;
    assert_eq!(
        status, 200,
        "an audienced replacement must be accepted, got {status}: {body}"
    );
    let reported = reported_trust_policy(&router, role_name).await;
    assert_eq!(
        reported, replacement,
        "expected the replacement to read back, got {reported:?}"
    );
}
