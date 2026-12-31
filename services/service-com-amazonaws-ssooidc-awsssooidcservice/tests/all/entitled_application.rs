// SPDX-License-Identifier: CC0-1.0

//! The application a registration is entitled by: what `RegisterClient` records of it, and
//! what it restricts the registration to.
//!
//! `entitledApplicationArn` "is used to define administrator-managed configuration for
//! public client access to resources. At authorization, the scopes, grants, and redirect
//! URI available to this client will be restricted by this application resource"
//! (`smithy_query(query="doc",shape="com.amazonaws.ssooidc#RegisterClientRequest",member="entitledApplicationArn")`).
//! Two rules follow, and this suite asserts both:
//!
//! 1. a registration RECORDS every piece of metadata it is given, so what the next call
//!    resolves is what the registration sent — and two registrations that differ only in
//!    one member differ on record;
//! 2. the scopes a token may be granted for that registration are restricted by the
//!    application it names, which is IAM Identity Center's own record, so an application an
//!    administrator configured access scopes on narrows what this client may be granted,
//!    and an application that restricts nothing (none named, none existing, none
//!    configured) leaves the registration's own scopes alone.
//!
//! The harness (the emulator, `registered_client`, `assert_failure`) is the one the
//! device-flow suite beside this file already builds.

use std::collections::BTreeMap;
use std::time::SystemTime;

use serde_json::{json, Value};

use service_com_amazonaws_ssoadmin_swbexternalservice as identity_center;
use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;

use crate::device_authorization_flow::{
    assert_failure, device_flow_token, start_url, text, Emulator, REGION,
};
use crate::scope_downscoping_rule::{granted_scopes, persisted_scopes, scope_list, scope_set};

/// The customer-managed application provider every application fixture here runs under:
/// `arn:aws:sso::aws:applicationProvider/custom`, the provider an administrator creates an
/// application of its own under (IAM Identity Center's own
/// `BUILT_IN_APPLICATION_PROVIDERS` catalog).
const CUSTOM_PROVIDER_ARN: &str = "arn:aws:sso::aws:applicationProvider/custom";

/// An administrator-managed application of the account's IAM Identity Center instance,
/// configured with `access_scopes` — the record an `entitledApplicationArn` names.
///
/// Applications are IAM Identity Center's resources and no operation of THIS service
/// creates one, so the fixture is written where that service holds them, with the members
/// its own `CreateApplication` and `PutApplicationAccessScope` would leave on the record.
fn entitled_application(emulator: &Emulator, access_scopes: &[&str]) -> String {
    let state = emulator.identity_center_state();
    let mut identity_center = state.lock();
    // The account's instances are seeded by the first request that needs one.
    identity_center.on_request(REGION, SystemTime::now());
    let instance = identity_center
        .instances
        .values()
        .next()
        .expect("the account holds an IAM Identity Center instance")
        .clone();
    let application_arn = identity_center::state::mint_application_arn(&instance.instance_arn);
    let record = identity_center::state::ApplicationRecord {
        application_arn: application_arn.clone(),
        instance_arn: instance.instance_arn.clone(),
        application_provider_arn: CUSTOM_PROVIDER_ARN.to_string(),
        application_account: engine::emulator_account_id().to_string(),
        identity_store_arn: identity_center::state::identity_store_arn(
            &instance.identity_store_id,
        ),
        name: "entitling-application".to_string(),
        description: None,
        status: identity_center::state::APPLICATION_STATUS_ENABLED.to_string(),
        assignment_required: identity_center::state::APPLICATION_ASSIGNMENT_REQUIRED_DEFAULT,
        user_background_session_status: None,
        portal_options: identity_center::state::portal_options_record(
            identity_center::ops::types::PortalOptions {
                sign_in_options: None,
                visibility: identity_center::state::APPLICATION_VISIBILITY_ENABLED.to_string(),
                // Decided by `portal_options_record` above, which is where the boolean form
                // of the stored visibility is decided for every application.
                visible: None,
            },
        ),
        created_date: ::aws_smithy_types::DateTime::from(SystemTime::now()),
        created_from: REGION.to_string(),
        tags: Vec::new(),
        client_token: None,
        request_fingerprint: String::new(),
        access_scopes: access_scopes
            .iter()
            .map(|scope| ((*scope).to_string(), None))
            .collect::<BTreeMap<String, Option<Vec<String>>>>(),
        authentication_methods: BTreeMap::new(),
        grants: BTreeMap::new(),
    };
    identity_center
        .applications
        .insert(application_arn.clone(), record);
    application_arn
}

/// What an administrator changes after the fact: the access scopes the application
/// `application_arn` is configured with, as a later `PutApplicationAccessScope` /
/// `DeleteApplicationAccessScope` would leave them.
fn configure_access_scopes(emulator: &Emulator, application_arn: &str, access_scopes: &[&str]) {
    let state = emulator.identity_center_state();
    let mut identity_center = state.lock();
    let application = identity_center
        .application_mut(application_arn)
        .expect("the application the registration is entitled by is on record");
    application.access_scopes = access_scopes
        .iter()
        .map(|scope| ((*scope).to_string(), None))
        .collect();
}

/// An ARN of the account's instance that names NO application: the form
/// `mint_application_arn` vends, for an application nobody created.
fn unknown_application_arn(emulator: &Emulator) -> String {
    let state = emulator.identity_center_state();
    let mut identity_center = state.lock();
    identity_center.on_request(REGION, SystemTime::now());
    let instance_arn = identity_center
        .instances
        .values()
        .next()
        .expect("the account holds an IAM Identity Center instance")
        .instance_arn
        .clone();
    identity_center::state::mint_application_arn(&instance_arn)
}

/// Every piece of client metadata `RegisterClient` is given, as the record holds it —
/// lifted out of the store so no assertion runs with the state lock held.
#[derive(Debug)]
struct Recorded {
    client_name: String,
    client_type: String,
    scopes: Vec<String>,
    redirect_uris: Vec<String>,
    grant_types: Vec<String>,
    issuer_url: Option<String>,
    entitled_application_arn: Option<String>,
}

/// The registration `client_id` as this service recorded it.
fn recorded(emulator: &Emulator, case: &str, client_id: &str) -> Recorded {
    let state = emulator.state();
    let store = state.lock();
    let client = store
        .clients
        .get(client_id)
        .unwrap_or_else(|| panic!("case {case:?}: the registration must be on record"));
    Recorded {
        client_name: client.client_name.clone(),
        client_type: client.client_type.clone(),
        scopes: client.scopes.clone(),
        redirect_uris: client.redirect_uris.clone(),
        grant_types: client.grant_types.clone(),
        issuer_url: client.issuer_url.clone(),
        entitled_application_arn: client.entitled_application_arn.clone(),
    }
}

/// RULE: every documented piece of client metadata a registration is given is RECORDED as
/// it was given — `entitledApplicationArn` among them — so a registration that named one is
/// distinguishable from one that did not.
///
/// The rows span what the rule generalises over: which members are present, how many scopes,
/// redirect URIs and grant types are named, and three different application ARNs under
/// instances of the account.
#[tokio::test]
async fn a_registration_records_every_metadata_member_it_is_given() {
    let emulator = Emulator::new();
    let entitling = entitled_application(&emulator, &["sso:account:access"]);
    let unknown = unknown_application_arn(&emulator);
    let other_partition = format!(
        "arn:aws-us-gov:sso::{}:application/ssoins-1111111111111111/apl-2222222222222222",
        engine::emulator_account_id()
    );

    // `(the case, the registration, the application ARN it must be recorded with)`.
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "no entitled application at all",
            json!({"clientName": "unentitled", "clientType": "public"}),
            None,
        ),
        (
            "an application of the account, configured with access scopes",
            json!({
                "clientName": "entitled-cli",
                "clientType": "public",
                "entitledApplicationArn": entitling,
            }),
            Some(entitling.as_str()),
        ),
        (
            "an ARN of the account's instance that names no application",
            json!({
                "clientName": "entitled-by-nothing",
                "clientType": "public",
                "entitledApplicationArn": unknown,
                "scopes": ["sso:account:access", "codewhisperer:completions"],
            }),
            Some(unknown.as_str()),
        ),
        (
            "an application ARN in another partition, beside every other member",
            json!({
                "clientName": "entitled-everywhere",
                "clientType": "public",
                "entitledApplicationArn": other_partition,
                "scopes": ["openid", "aws", "sts:identity_context"],
                "redirectUris": ["http://127.0.0.1:52000/oauth/callback", "https://example.test/cb"],
                "grantTypes": ["urn:ietf:params:oauth:grant-type:device_code", "refresh_token"],
                "issuerUrl": "https://identitycenter.amazonaws.com/ssoins-0000000000000000",
            }),
            Some(other_partition.as_str()),
        ),
    ];

    for (case, registration, expected_arn) in rows {
        let (client_id, _) = emulator.registered_client(registration.clone()).await;
        let stored = recorded(&emulator, case, &client_id);

        assert_eq!(
            stored.entitled_application_arn.as_deref(),
            expected_arn,
            "case {case:?}: expected the entitled application {expected_arn:?} on record, \
             got {stored:?}"
        );
        // …beside the rest of the metadata, which the same rule covers: the record holds
        // what the registration sent, member for member.
        let sent = |member: &str| -> Vec<String> {
            registration[member]
                .as_array()
                .map(|values| {
                    values
                        .iter()
                        .map(|value| {
                            value
                                .as_str()
                                .unwrap_or_else(|| {
                                    panic!("case {case:?}: expected strings in {registration}")
                                })
                                .to_string()
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        assert_eq!(
            stored.client_name,
            text(&registration, "clientName"),
            "case {case:?}: expected the client name on record, got {stored:?}"
        );
        assert_eq!(
            stored.client_type,
            text(&registration, "clientType"),
            "case {case:?}: expected the client type on record, got {stored:?}"
        );
        assert_eq!(
            stored.scopes,
            sent("scopes"),
            "case {case:?}: expected the scopes on record, got {stored:?}"
        );
        assert_eq!(
            stored.redirect_uris,
            sent("redirectUris"),
            "case {case:?}: expected the redirect URIs on record, got {stored:?}"
        );
        assert_eq!(
            stored.grant_types,
            sent("grantTypes"),
            "case {case:?}: expected the grant types on record, got {stored:?}"
        );
        assert_eq!(
            stored.issuer_url.as_deref(),
            registration["issuerUrl"].as_str(),
            "case {case:?}: expected the issuer URL on record, got {stored:?}"
        );
    }

    // And the difference the member makes: two registrations alike in everything else are
    // not alike on record.
    let (with_arn, _) = emulator
        .registered_client(json!({"clientName": "twin", "entitledApplicationArn": entitling}))
        .await;
    let (without_arn, _) = emulator
        .registered_client(json!({"clientName": "twin"}))
        .await;
    let case = "two registrations differing only in entitledApplicationArn";
    assert_ne!(
        recorded(&emulator, case, &with_arn).entitled_application_arn,
        recorded(&emulator, case, &without_arn).entitled_application_arn,
        "case {case:?}: the two registrations must differ on record"
    );
}

/// One row of the restriction table: the access scopes the entitled application is
/// configured with (`None` for a registration naming no application at all, an empty list
/// for one naming an application an administrator configured no scope on), the scopes the
/// REGISTRATION named, the scopes the poll asks for, and the scopes the token must be
/// granted — `None` when the poll must be refused as too broad.
struct Row {
    case: &'static str,
    application_scopes: Option<&'static [&'static str]>,
    registered: &'static [&'static str],
    requested: Option<&'static [&'static str]>,
    expected: Option<&'static [&'static str]>,
}

/// The rule over what it generalises over: whether an application entitles the registration
/// at all, whether that application is configured with scopes, how its scopes relate to the
/// registration's (narrower, wider, disjoint), and whether the poll asks for scopes inside
/// or outside them.
///
/// The scope strings are opaque to the rule; `openid` and `aws` are two of the defaults
/// `CreateTokenWithIAMRequest$scope` names, and the rest are further scopes an application
/// can be configured with.
const ROWS: &[Row] = &[
    Row {
        case: "entitled by no application",
        application_scopes: None,
        registered: &["openid", "aws"],
        requested: None,
        expected: Some(&["openid", "aws"]),
    },
    Row {
        case: "an application an administrator configured no access scope on",
        application_scopes: Some(&[]),
        registered: &["openid", "aws"],
        requested: None,
        expected: Some(&["openid", "aws"]),
    },
    Row {
        case: "an application narrower than the registration",
        application_scopes: Some(&["openid"]),
        registered: &["openid", "aws"],
        requested: None,
        expected: Some(&["openid"]),
    },
    Row {
        case: "an application wider than the registration",
        application_scopes: Some(&["openid", "aws", "sts:identity_context"]),
        registered: &["openid"],
        requested: None,
        expected: Some(&["openid"]),
    },
    Row {
        case: "an application sharing no scope with the registration",
        application_scopes: Some(&["codewhisperer:completions"]),
        registered: &["openid", "aws"],
        requested: None,
        expected: Some(&[]),
    },
    Row {
        case: "a poll asking for a scope the application is configured with",
        application_scopes: Some(&["openid", "aws"]),
        registered: &["openid", "aws"],
        requested: Some(&["aws"]),
        expected: Some(&["aws"]),
    },
    Row {
        case: "a poll asking for a scope the application is not configured with",
        application_scopes: Some(&["openid"]),
        registered: &["openid", "aws"],
        requested: Some(&["aws"]),
        expected: None,
    },
    Row {
        case: "a poll asking for one configured scope and one that is not",
        application_scopes: Some(&["openid"]),
        registered: &["openid", "aws"],
        requested: Some(&["openid", "aws"]),
        expected: None,
    },
    Row {
        case: "a registration naming no scope, restricted by its application",
        application_scopes: Some(&["openid"]),
        registered: &[],
        requested: Some(&["aws"]),
        expected: None,
    },
];

/// Register a client for `row` and run the device flow to a poll: start -> the user
/// approves the user code -> poll, asking for `row.requested` when it names scopes.
async fn poll_for(emulator: &Emulator, row: &Row) -> (u16, Value) {
    let mut registration = json!({
        "clientName": "entitled-cli",
        "clientType": "public",
        "scopes": scope_list(row.registered),
    });
    if let Some(application_scopes) = row.application_scopes {
        registration["entitledApplicationArn"] =
            json!(entitled_application(emulator, application_scopes));
    }
    let (client_id, client_secret) = emulator.registered_client(registration).await;

    let (status, started) = emulator
        .start_device_authorization(&json!({
            "clientId": client_id,
            "clientSecret": client_secret,
            "startUrl": start_url(),
        }))
        .await;
    assert_eq!(
        status, 200,
        "case {:?}: StartDeviceAuthorization answered {started}",
        row.case
    );
    emulator.approve(&text(&started, "userCode"));

    let mut poll = json!({
        "clientId": client_id,
        "clientSecret": client_secret,
        "grantType": ssooidc::state::GRANT_TYPE_DEVICE_CODE,
        "deviceCode": text(&started, "deviceCode"),
    });
    if let Some(requested) = row.requested {
        poll["scope"] = scope_list(requested);
    }
    emulator.create_token(&poll).await
}

/// RULE: the scopes available to a registration at authorization are restricted by the
/// application it is entitled by — an application configured with access scopes narrows what
/// the registration may be granted, and a scope outside them is refused as too broad —
/// while an application that restricts nothing leaves the registration's own scopes alone.
#[tokio::test]
async fn a_registration_is_restricted_by_the_application_it_is_entitled_by() {
    for row in ROWS {
        let emulator = Emulator::new();
        let (status, response) = poll_for(&emulator, row).await;

        match row.expected {
            Some(expected) => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected HTTP 200, got {status} with {response}",
                    row.case
                );
                assert_eq!(
                    persisted_scopes(&emulator, row.case, &text(&response, "accessToken")),
                    scope_set(expected),
                    "case {:?}: expected the scopes {expected:?} to be granted, got {response}",
                    row.case
                );
            }
            None => assert_failure(
                row.case,
                status,
                &response,
                400,
                "InvalidScopeException",
                "invalid_scope",
            ),
        }
    }
}

/// The route `CreateTokenWithIAM` is bound to: the `/token` path with the `aws_iam=t` query
/// literal the model's `@http` URI carries.
const IAM_TOKEN_PATH: &str = "/token?aws_iam=t";

/// RULE: the restriction is the application's configuration as it stands AT AUTHORIZATION,
/// not a copy taken when the registration was made — so a scope an administrator removes
/// from the entitling application is no longer available to the registration, on every
/// endpoint that issues a token for it.
///
/// The same registration is spent twice over the other token endpoint, before and after the
/// administrator narrows the application, so what differs between the two answers is the
/// application's configuration and nothing of the request.
#[tokio::test]
async fn the_restriction_is_the_applications_configuration_at_authorization() {
    let emulator = Emulator::new();
    let application_arn = entitled_application(&emulator, &["openid", "aws"]);
    let (client_id, client_secret) = emulator
        .registered_client(json!({
            "clientName": "entitled-cli",
            "entitledApplicationArn": application_arn,
            "scopes": scope_list(&["openid", "aws"]),
        }))
        .await;

    // The grant the rest of this case is spent from, issued while the application still
    // carries both scopes.
    let issued = device_flow_token(&emulator, &client_id, &client_secret).await;
    let case = "a grant issued while the application carried both scopes";
    assert_eq!(
        persisted_scopes(&emulator, case, &text(&issued, "accessToken")),
        scope_set(&["openid", "aws"]),
        "case {case:?}: expected both scopes to be granted, got {issued}"
    );

    // The administrator narrows the application.
    configure_access_scopes(&emulator, &application_arn, &["openid"]);

    let refresh = json!({
        "clientId": client_id,
        "grantType": ssooidc::state::GRANT_TYPE_REFRESH_TOKEN,
        "refreshToken": text(&issued, "refreshToken"),
    });

    // The scope the grant still carries but the application no longer does.
    let case = "a scope the application no longer carries";
    let mut body = refresh.clone();
    body["scope"] = scope_list(&["aws"]);
    let (status, response) = emulator.post(IAM_TOKEN_PATH, REGION, &body).await;
    assert_failure(
        case,
        status,
        &response,
        400,
        "InvalidScopeException",
        "invalid_scope",
    );

    // …and the one it still does, from the very same grant.
    let case = "a scope the application still carries";
    let mut body = refresh;
    body["scope"] = scope_list(&["openid"]);
    let (status, response) = emulator.post(IAM_TOKEN_PATH, REGION, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {response}"
    );
    assert_eq!(
        granted_scopes(case, &response),
        scope_set(&["openid"]),
        "case {case:?}: expected the scope the application carries to be granted, \
         got {response}"
    );
}

/// One row of the UNREQUESTED table: the scopes the grant being spent carries, the access
/// scopes the entitling application is configured with when the token is issued (`None` for
/// a registration naming no application at all), and the scopes a request naming NO `scope`
/// member must be granted.
///
/// The scope strings are opaque to the rule; `openid`, `aws` and `sts:identity_context` are
/// the ones `CreateTokenWithIAMRequest$scope` names, and the rest are further scopes an
/// application can be configured with.
struct Unrequested {
    case: &'static str,
    granted: &'static [&'static str],
    application_scopes: Option<&'static [&'static str]>,
    expected: &'static [&'static str],
}

/// The rule over what it generalises over: whether an application entitles the registration
/// at all, whether that application is configured with scopes, how its scopes relate to the
/// grant's (narrower, wider, disjoint, equal), and whether the grant carries scopes at all.
const UNREQUESTED: &[Unrequested] = &[
    Unrequested {
        case: "entitled by no application",
        granted: &["openid", "aws"],
        application_scopes: None,
        expected: &["openid", "aws"],
    },
    Unrequested {
        case: "an application an administrator configured no access scope on",
        granted: &["openid", "aws"],
        application_scopes: Some(&[]),
        expected: &["openid", "aws"],
    },
    Unrequested {
        case: "an application narrower than the grant",
        granted: &["openid", "aws"],
        application_scopes: Some(&["openid"]),
        expected: &["openid"],
    },
    Unrequested {
        case: "an application wider than the grant",
        granted: &["openid"],
        application_scopes: Some(&["openid", "aws", "sts:identity_context"]),
        expected: &["openid"],
    },
    Unrequested {
        case: "an application sharing no scope with the grant",
        granted: &["openid", "aws"],
        application_scopes: Some(&["codewhisperer:completions"]),
        expected: &[],
    },
    Unrequested {
        case: "an application carrying exactly the grant's scopes",
        granted: &["openid", "aws"],
        application_scopes: Some(&["aws", "openid"]),
        expected: &["openid", "aws"],
    },
    Unrequested {
        case: "a grant carrying no scope at all",
        granted: &[],
        application_scopes: Some(&["openid"]),
        expected: &[],
    },
];

/// A registration entitled by an application configured with `configured_with` (none when
/// the row names no application), named so the fixture reads in a failure message.
///
/// Returns the registration's credential pair and the application's ARN, when it has one.
async fn entitled_registration(
    emulator: &Emulator,
    client_name: &str,
    scopes: &[&str],
    configured_with: Option<&[&str]>,
) -> (String, String, Option<String>) {
    let mut registration = json!({
        "clientName": client_name,
        "clientType": "public",
        "scopes": scope_list(scopes),
    });
    let application_arn = configured_with.map(|configured_with| {
        let application_arn = entitled_application(emulator, configured_with);
        registration["entitledApplicationArn"] = json!(application_arn);
        application_arn
    });
    let (client_id, client_secret) = emulator.registered_client(registration).await;
    (client_id, client_secret, application_arn)
}

/// RULE: a token exchange that names no `scope` is granted only the scopes the REQUESTER's
/// entitling application is configured with — the subject token belongs to another client or
/// application, so what it carries is never by itself what the requester may be granted.
#[tokio::test]
async fn a_token_exchange_naming_no_scope_is_narrowed_to_the_requesters_application() {
    for row in UNREQUESTED {
        let emulator = Emulator::new();
        // The subject token, held by another registration and carrying the row's scopes:
        // nothing entitles it, so it carries exactly what its registration named.
        let (subject_id, subject_secret, _) =
            entitled_registration(&emulator, "subject-app", row.granted, None).await;
        let subject = device_flow_token(&emulator, &subject_id, &subject_secret).await;
        assert_eq!(
            persisted_scopes(&emulator, row.case, &text(&subject, "accessToken")),
            scope_set(row.granted),
            "case {:?}: the subject token must carry the grant's scopes, got {subject}",
            row.case
        );

        // The requester, whose registration restricts nothing of its own, so what narrows
        // the exchange is the application entitling it and nothing else.
        let (requester_id, _, _) =
            entitled_registration(&emulator, "requesting-app", &[], row.application_scopes).await;

        let (status, response) = emulator
            .post(
                IAM_TOKEN_PATH,
                REGION,
                &json!({
                    "clientId": requester_id,
                    "grantType": ssooidc::state::GRANT_TYPE_TOKEN_EXCHANGE,
                    "subjectToken": text(&subject, "accessToken"),
                }),
            )
            .await;

        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status} with {response}",
            row.case
        );
        assert_eq!(
            granted_scopes(row.case, &response),
            scope_set(row.expected),
            "case {:?}: expected the scopes {:?} to be granted, got {response}",
            row.case,
            row.expected
        );
    }
}

/// Issue a grant for a registration entitled by an application configured with the row's
/// own scopes, then leave the application configured as the row names: the grant carries
/// `row.granted`, and the restriction in force at the next authorization is
/// `row.application_scopes`.
async fn grant_then_configure(emulator: &Emulator, row: &Unrequested) -> (String, String, Value) {
    // The application is configured with the grant's own scopes while the grant is issued,
    // so what the grant carries is the row's set whatever the restriction becomes.
    let (client_id, client_secret, application_arn) = entitled_registration(
        emulator,
        "entitled-cli",
        row.granted,
        row.application_scopes.map(|_| row.granted),
    )
    .await;
    let issued = device_flow_token(emulator, &client_id, &client_secret).await;
    assert_eq!(
        persisted_scopes(emulator, row.case, &text(&issued, "accessToken")),
        scope_set(row.granted),
        "case {:?}: the grant must carry the row's scopes, got {issued}",
        row.case
    );
    // What the administrator leaves configured for the next authorization.
    if let (Some(application_arn), Some(application_scopes)) =
        (&application_arn, row.application_scopes)
    {
        configure_access_scopes(emulator, application_arn, application_scopes);
    }
    (client_id, client_secret, issued)
}

/// RULE: a refresh rotation that names no `scope` is granted only the scopes the entitling
/// application is configured with at that rotation, not everything the grant it spends
/// carries.
#[tokio::test]
async fn a_rotation_naming_no_scope_is_narrowed_to_the_entitling_application() {
    for row in UNREQUESTED {
        let emulator = Emulator::new();
        let (client_id, _, issued) = grant_then_configure(&emulator, row).await;

        let (status, response) = emulator
            .post(
                IAM_TOKEN_PATH,
                REGION,
                &json!({
                    "clientId": client_id,
                    "grantType": ssooidc::state::GRANT_TYPE_REFRESH_TOKEN,
                    "refreshToken": text(&issued, "refreshToken"),
                }),
            )
            .await;

        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status} with {response}",
            row.case
        );
        assert_eq!(
            granted_scopes(row.case, &response),
            scope_set(row.expected),
            "case {:?}: expected the scopes {:?} to be granted, got {response}",
            row.case,
            row.expected
        );
    }
}

/// RULE: the same narrowing on the other endpoint that rotates a refresh grant, whose
/// response carries no `scope` member — so the scopes it granted are read off the token it
/// minted.
#[tokio::test]
async fn a_rotation_through_create_token_naming_no_scope_is_narrowed_too() {
    for row in UNREQUESTED {
        let emulator = Emulator::new();
        let (client_id, client_secret, issued) = grant_then_configure(&emulator, row).await;

        let (status, response) = emulator
            .create_token(&json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "grantType": ssooidc::state::GRANT_TYPE_REFRESH_TOKEN,
                "refreshToken": text(&issued, "refreshToken"),
            }))
            .await;

        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200, got {status} with {response}",
            row.case
        );
        assert_eq!(
            persisted_scopes(&emulator, row.case, &text(&response, "accessToken")),
            scope_set(row.expected),
            "case {:?}: expected the scopes {:?} to be granted, got {response}",
            row.case,
            row.expected
        );
    }
}
