// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `AuthConfig` rules both application write paths apply
//! (`CreateApplication` and `UpdateApplication`), read back through `GetApplication`
//! and `ListApplications`.
//!
//! Every assertion goes over the wire through the same [`MultiServiceRouter`] the
//! production emulator mounts (see `harness.rs`), and only the HTTP status, the
//! `x-amzn-errortype` header and the JSON body are inspected. Nothing reaches into the
//! service's state struct, so a response that is not computed from persisted state
//! cannot pass.
//!
//! The suites are tables. One rule under test is that `AuthType` selects which other
//! members an authentication setting may carry, so the rows differ along what that
//! generalises over: which of the two authentication types is named (or none), which of
//! the other two members travel with it, and — for the audience the service reserves —
//! where in the value the reserved host appears. The other is keyed to the APPLICATION's
//! type: an application of a type whose documentation demands an authentication type
//! cannot be stored without one, so those rows differ along the modelled
//! `ApplicationType` values and along how an authentication type is (or is not) supplied.
//! The combination the issue recorded is one row of many, and each illegal row is sent to
//! BOTH write paths, because one shared rule governs both.

use serde_json::{json, Value};

use super::harness::{encode_label, Emulator, Reply, REGION};

/// A `CredentialProviderIdentifier` is an `Arn` (`len 1..2048`, pattern
/// `^arn:aws:[A-Za-z0-9][A-Za-z0-9_/.-]{0,62}:...`), so a row that means to carry one
/// carries a value the boundary admits.
const SECRET_ARN: &str = "arn:aws:secretsmanager:us-east-1:123456789012:secret:app-key";
const OTHER_SECRET_ARN: &str = "arn:aws:secretsmanager:us-west-2:123456789012:secret:other-key";

/// `AudienceOverride` is an `Identifier` (`len 1..255`, pattern `\S`).
const AUDIENCE_MAX: usize = 255;

/// `POST /applications` with `body`.
async fn create(emulator: &Emulator, body: Value) -> Reply {
    emulator
        .send("POST", "/applications", REGION, Some(body))
        .await
}

/// `GET /applications/{Arn}`: the identifier travels in a `@httpLabel`, so its `:` and
/// `/` are percent-encoded.
async fn get(emulator: &Emulator, identifier: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/applications/{}", encode_label(identifier)),
            REGION,
            None,
        )
        .await
}

/// `PATCH /applications/{Arn}` with `body`.
async fn update(emulator: &Emulator, identifier: &str, body: Value) -> Reply {
    emulator
        .send(
            "PATCH",
            &format!("/applications/{}", encode_label(identifier)),
            REGION,
            Some(body),
        )
        .await
}

/// How many applications the store holds, read through `ListApplications`.
async fn stored_count(emulator: &Emulator) -> usize {
    let reply = emulator.send("GET", "/applications", REGION, None).await;
    assert_eq!(
        reply.status, 200,
        "ListApplications must answer so a case can count what is stored, got {} with {}",
        reply.status, reply.body
    );
    reply
        .field("Applications")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default()
}

/// A `CreateApplication` body carrying `auth_config`, under the name `name`.
fn application_body(name: &str, auth_config: Option<Value>) -> Value {
    typed_application_body(name, None, auth_config)
}

/// A `CreateApplication` body carrying `application_type` and `auth_config`, under the
/// name `name`. A body that names no type is stored with the type the SERVICE assigns.
fn typed_application_body(
    name: &str,
    application_type: Option<&str>,
    auth_config: Option<Value>,
) -> Value {
    let mut body = json!({
        "Name": name,
        "Namespace": "auth-config-namespace",
        "ApplicationSourceConfig": {
            "ExternalUrlConfig": { "AccessUrl": "https://example.com/app" }
        },
    });
    if let Some(application_type) = application_type {
        body["ApplicationType"] = json!(application_type);
    }
    if let Some(auth_config) = auth_config {
        body["AuthConfig"] = auth_config;
    }
    body
}

/// Every `AuthConfig` the model forbids, with the member and the constraint the refusal
/// has to name. Rows differ in the authentication type named (both enum values and none
/// at all), in which other members travel with it, and in where the reserved audience
/// host sits inside the value.
fn illegal_auth_configs() -> Vec<(&'static str, Value, String)> {
    let credential_not_with_jwt =
        "AuthConfig.CredentialProviderIdentifier must not be specified when AuthType is \
         CONNECT_JWT."
            .to_string();
    let credential_required =
        "AuthConfig.CredentialProviderIdentifier must be specified when AuthType is API_KEY."
            .to_string();
    let audience_only_with_jwt =
        "AuthConfig.AudienceOverride can be specified only when AuthType is CONNECT_JWT."
            .to_string();
    let audience_reserved =
        "AuthConfig.AudienceOverride must not contain connect.amazonaws.com.".to_string();
    vec![
        (
            "issue's recorded case: CONNECT_JWT with a credential provider",
            json!({ "AuthType": "CONNECT_JWT", "CredentialProviderIdentifier": SECRET_ARN }),
            credential_not_with_jwt.clone(),
        ),
        (
            "CONNECT_JWT with a credential provider and a legal audience",
            json!({
                "AuthType": "CONNECT_JWT",
                "CredentialProviderIdentifier": SECRET_ARN,
                "AudienceOverride": "https://audience.example.com",
            }),
            credential_not_with_jwt,
        ),
        (
            "API_KEY without the credential provider it authenticates with",
            json!({ "AuthType": "API_KEY" }),
            credential_required.clone(),
        ),
        (
            "API_KEY with an audience but no credential provider",
            json!({ "AuthType": "API_KEY", "AudienceOverride": "https://audience.example.com" }),
            credential_required,
        ),
        (
            "API_KEY with a credential provider and an audience",
            json!({
                "AuthType": "API_KEY",
                "CredentialProviderIdentifier": SECRET_ARN,
                "AudienceOverride": "https://audience.example.com",
            }),
            audience_only_with_jwt.clone(),
        ),
        (
            "an audience with no authentication type at all",
            json!({ "AudienceOverride": "https://audience.example.com" }),
            audience_only_with_jwt,
        ),
        (
            "CONNECT_JWT with the reserved host as the audience's own host",
            json!({ "AuthType": "CONNECT_JWT", "AudienceOverride": "https://connect.amazonaws.com/x" }),
            audience_reserved.clone(),
        ),
        (
            "CONNECT_JWT with the reserved host as a subdomain of the audience",
            json!({
                "AuthType": "CONNECT_JWT",
                "AudienceOverride": "https://eu.connect.amazonaws.com",
            }),
            audience_reserved.clone(),
        ),
        (
            "CONNECT_JWT with the reserved host buried inside the audience",
            json!({ "AuthType": "CONNECT_JWT", "AudienceOverride": "aud-connect.amazonaws.com-test" }),
            audience_reserved,
        ),
    ]
}

/// Every `AuthConfig` the model allows: both authentication types with exactly the
/// members their documentation gives them, the audience at its published maximum length,
/// and a setting that names no type at all, which the two type-keyed rules do not reach.
fn legal_auth_configs() -> Vec<(&'static str, Value)> {
    vec![
        (
            "CONNECT_JWT alone, the audience defaulting to the AccessUrl",
            json!({ "AuthType": "CONNECT_JWT" }),
        ),
        (
            "CONNECT_JWT with an audience of its own",
            json!({ "AuthType": "CONNECT_JWT", "AudienceOverride": "https://audience.example.com" }),
        ),
        (
            "CONNECT_JWT with an audience at the published maximum length",
            json!({
                "AuthType": "CONNECT_JWT",
                "AudienceOverride": format!("https://{}", "a".repeat(AUDIENCE_MAX - "https://".len())),
            }),
        ),
        (
            "API_KEY with the credential provider it authenticates with",
            json!({ "AuthType": "API_KEY", "CredentialProviderIdentifier": SECRET_ARN }),
        ),
        (
            // `AuthType` is optional in the model, and the two rules keyed to an
            // authentication type name none when the request names no type. Whether the
            // APPLICATION may be stored without one is the separate, type-keyed rule the
            // suites at the end of this file pin; these bodies name no `ApplicationType`,
            // so they are stored with the type the service assigns.
            "a credential provider with no authentication type",
            json!({ "CredentialProviderIdentifier": OTHER_SECRET_ARN }),
        ),
    ]
}

/// RULE: `AuthType` selects which other members an `AuthConfig` may carry, so a create
/// whose members do not travel together as the model documents is refused as an invalid
/// request and PERSISTS NOTHING — no application is minted and the store does not grow.
#[tokio::test]
async fn a_create_whose_auth_config_breaks_the_model_is_refused_and_persists_nothing() {
    let emulator = Emulator::new();
    for (index, (case, auth_config, expected_message)) in
        illegal_auth_configs().into_iter().enumerate()
    {
        let before = stored_count(&emulator).await;
        let name = format!("illegal-{index}");
        let reply = create(&emulator, application_body(&name, Some(auth_config))).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type, "InvalidRequestException",
            "case {case:?}: expected the modelled InvalidRequestException, got {:?}",
            reply.error_type
        );
        assert_eq!(
            reply.message(),
            Some(expected_message.clone()),
            "case {case:?}: expected the refusal to name the member and the constraint it \
             broke ({expected_message:?}), got {:?}",
            reply.message()
        );
        assert!(
            reply.field("Id").is_none() && reply.field("Arn").is_none(),
            "case {case:?}: expected no identity to be minted, got {}",
            reply.body
        );
        assert_eq!(
            stored_count(&emulator).await,
            before,
            "case {case:?}: expected the store to hold the {before} applications it held \
             before the refused create"
        );
    }
}

/// RULE: the request is judged before the state it would collide with, so a CREATE that
/// is invalid in itself is refused as an invalid request whatever else is stored — here a
/// POST that both reuses a (`Namespace`, `Name`) pair another application holds and
/// carries a forbidden `AuthConfig`. One row per forbidden combination, since the rule is
/// about the ORDER of the two checks rather than about one of them.
#[tokio::test]
async fn a_create_invalid_in_itself_is_refused_before_the_state_it_collides_with() {
    let emulator = Emulator::new();
    let legal = json!({ "AuthType": "CONNECT_JWT" });
    for (index, (case, auth_config, expected_message)) in
        illegal_auth_configs().into_iter().enumerate()
    {
        // The pair the second create reuses is taken by an application that is already
        // stored, so the create breaks the request rule AND collides with stored state.
        let name = format!("taken-{index}");
        let taken = create(&emulator, application_body(&name, Some(legal.clone()))).await;
        assert_eq!(
            taken.status, 200,
            "case {case:?}: the application holding the name must exist, got {} with {}",
            taken.status, taken.body
        );
        let before = stored_count(&emulator).await;

        let refused = create(&emulator, application_body(&name, Some(auth_config))).await;
        assert_eq!(
            (refused.status, refused.error_type.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected HTTP 400 InvalidRequestException, got {} / {:?} with \
             body {}",
            refused.status,
            refused.error_type,
            refused.body
        );
        assert_eq!(
            refused.message(),
            Some(expected_message.clone()),
            "case {case:?}: expected the invalid AuthConfig to be reported ({expected_message:?}) \
             rather than the name clash, got {:?}",
            refused.message()
        );
        assert_eq!(
            stored_count(&emulator).await,
            before,
            "case {case:?}: expected the refused create to persist nothing, so the store still \
             holds the {before} applications it held before it"
        );
    }
}

/// RULE: the request is judged before the state it would collide with, so an update
/// that is invalid in itself is refused as an invalid request whatever else is stored —
/// here a PATCH that both renames onto a name another application already holds and
/// carries a forbidden `AuthConfig`.
#[tokio::test]
async fn an_update_invalid_in_itself_is_refused_before_the_state_it_collides_with() {
    let emulator = Emulator::new();
    let legal = json!({ "AuthType": "CONNECT_JWT" });
    let taken = create(&emulator, application_body("taken-name", Some(legal.clone()))).await;
    assert_eq!(
        taken.status, 200,
        "the application holding the name must exist, got {} with {}",
        taken.status, taken.body
    );
    let created = create(&emulator, application_body("renamed", Some(legal))).await;
    let arn = created
        .string("Arn")
        .expect("the create reports the new application's ARN");

    let refused = update(
        &emulator,
        &arn,
        json!({
            "Name": "taken-name",
            "AuthConfig": { "AuthType": "CONNECT_JWT", "CredentialProviderIdentifier": SECRET_ARN },
        }),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error_type.as_str()),
        (400, "InvalidRequestException"),
        "expected the invalid AuthConfig to be reported rather than the name clash, got {} / {:?} \
         with body {}",
        refused.status,
        refused.error_type,
        refused.body
    );
    let read = get(&emulator, &arn).await;
    assert_eq!(
        read.string("Name").as_deref(),
        Some("renamed"),
        "expected the refused update to leave the name alone, got {:?}",
        read.string("Name")
    );
}

/// RULE: the same rule governs the update, so a PATCH carrying a forbidden combination
/// is refused and leaves the stored authentication setting — and the record's clock —
/// exactly as it was.
#[tokio::test]
async fn an_update_whose_auth_config_breaks_the_model_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let stored = json!({ "AuthType": "CONNECT_JWT", "AudienceOverride": "https://kept.example.com" });
    for (index, (case, auth_config, expected_message)) in
        illegal_auth_configs().into_iter().enumerate()
    {
        let name = format!("patched-{index}");
        let created = create(
            &emulator,
            application_body(&name, Some(stored.clone())),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the legal create must succeed, got {} with {}",
            created.status, created.body
        );
        let arn = created
            .string("Arn")
            .expect("the create reports the new application's ARN");
        let before = get(&emulator, &arn).await;

        let refused = update(&emulator, &arn, json!({ "AuthConfig": auth_config })).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 from the update, got {} with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type, "InvalidRequestException",
            "case {case:?}: expected the modelled InvalidRequestException, got {:?}",
            refused.error_type
        );
        assert_eq!(
            refused.message(),
            Some(expected_message.clone()),
            "case {case:?}: expected the update's refusal to name the member and the \
             constraint it broke ({expected_message:?}), got {:?}",
            refused.message()
        );

        let after = get(&emulator, &arn).await;
        assert_eq!(
            after.field("AuthConfig"),
            Some(&stored),
            "case {case:?}: expected the stored AuthConfig to be untouched, got {:?}",
            after.field("AuthConfig")
        );
        assert_eq!(
            after.field("LastModifiedTime"),
            before.field("LastModifiedTime"),
            "case {case:?}: expected a refused update to leave the resource's clock alone, \
             got {:?}",
            after.field("LastModifiedTime")
        );
    }
}

/// RULE: only the forbidden combinations are refused — every `AuthConfig` whose members
/// travel together as the model documents is accepted by both write paths and read back
/// whole, so the check declines nothing the service must serve.
#[tokio::test]
async fn an_auth_config_the_model_allows_round_trips_through_both_write_paths() {
    let emulator = Emulator::new();
    for (index, (case, auth_config)) in legal_auth_configs().into_iter().enumerate() {
        let name = format!("legal-{index}");
        let created = create(&emulator, application_body(&name, Some(auth_config.clone()))).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from the create, got {} with body {}",
            created.status, created.body
        );
        let arn = created
            .string("Arn")
            .expect("the create reports the new application's ARN");
        let read = get(&emulator, &arn).await;
        assert_eq!(
            read.field("AuthConfig"),
            Some(&auth_config),
            "case {case:?}: expected the created AuthConfig to read back whole, got {:?}",
            read.field("AuthConfig")
        );

        // The same value through the other write path: an application created with a
        // different setting is patched onto this one and reports it.
        let target = create(
            &emulator,
            application_body(
                &format!("legal-target-{index}"),
                Some(json!({ "AuthType": "CONNECT_JWT" })),
            ),
        )
        .await;
        assert_eq!(
            target.status, 200,
            "case {case:?}: the application the update patches must exist, got {} with {}",
            target.status, target.body
        );
        let target_arn = target
            .string("Arn")
            .expect("the create reports the new application's ARN");
        let updated = update(
            &emulator,
            &target_arn,
            json!({ "AuthConfig": auth_config.clone() }),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected HTTP 200 from the update, got {} with body {}",
            updated.status, updated.body
        );
        let read_back = get(&emulator, &target_arn).await;
        assert_eq!(
            read_back.field("AuthConfig"),
            Some(&auth_config),
            "case {case:?}: expected the updated AuthConfig to read back whole, got {:?}",
            read_back.field("AuthConfig")
        );
    }
}

/// Every value `ApplicationType` accepts, from the model's enum
/// (`smithy_query(query="shape", shape="ApplicationType")`, mirrored in the crate's
/// `ops::types::APPLICATION_TYPE_VALUES`), so the type-keyed suites below cover the type
/// the issue cited AND the three it did not.
const APPLICATION_TYPES: &[&str] = &["STANDARD", "SERVICE", "MCP_SERVER", "A2A_SERVER"];

/// The one value of that enum whose applications must name an authentication type
/// (`smithy_query(query="doc", shape="AuthConfig", member="AuthType")`: "You must specify
/// an authentication type for `A2A_SERVER` applications").
const TYPE_REQUIRING_AUTH_TYPE: &str = "A2A_SERVER";

/// How a write path refuses an application of a type that must authenticate but names no
/// authentication type.
///
/// AWS words this one ENTIRELY in fixed text, naming the type that demands the setting in prose
/// and interpolating nothing from the request or from state, so the sentence is the same
/// whichever write path refuses and whatever the request carried.
fn auth_type_required(_application_type: &str) -> String {
    "AuthConfig is required for A2A server applications.".to_string()
}

/// The authentication settings a typed row can carry, and whether each one names an
/// authentication type. Rows differ along how a setting arrives: absent entirely, present
/// but naming no type, and each of the two modelled types with exactly the members its
/// documentation gives it.
fn auth_config_variants() -> Vec<(&'static str, Option<Value>, bool)> {
    vec![
        ("no AuthConfig at all", None, false),
        (
            "an AuthConfig that names only a credential provider",
            Some(json!({ "CredentialProviderIdentifier": SECRET_ARN })),
            false,
        ),
        (
            "CONNECT_JWT",
            Some(json!({ "AuthType": "CONNECT_JWT" })),
            true,
        ),
        (
            "API_KEY with the credential provider it authenticates with",
            Some(json!({ "AuthType": "API_KEY", "CredentialProviderIdentifier": OTHER_SECRET_ARN })),
            true,
        ),
    ]
}

/// RULE: an application of a type whose documentation demands an authentication type is
/// never created without one — the create is refused as an invalid request and persists
/// nothing — while every other modelled type is created with whatever authentication
/// setting the model otherwise allows, including none at all.
#[tokio::test]
async fn a_create_of_a_type_that_must_authenticate_needs_an_authentication_type() {
    let emulator = Emulator::new();
    for (type_index, application_type) in APPLICATION_TYPES.iter().enumerate() {
        for (config_index, (variant, auth_config, names_auth_type)) in
            auth_config_variants().into_iter().enumerate()
        {
            let case = format!("ApplicationType {application_type:?} with {variant}");
            let must_refuse = *application_type == TYPE_REQUIRING_AUTH_TYPE && !names_auth_type;
            let name = format!("typed-{type_index}-{config_index}");
            let before = stored_count(&emulator).await;
            let created = create(
                &emulator,
                typed_application_body(&name, Some(application_type), auth_config.clone()),
            )
            .await;

            if must_refuse {
                let expected = auth_type_required(application_type);
                assert_eq!(
                    (created.status, created.error_type.as_str()),
                    (400, "InvalidRequestException"),
                    "case {case:?}: expected HTTP 400 InvalidRequestException, got {} / {:?} \
                     with body {}",
                    created.status,
                    created.error_type,
                    created.body
                );
                assert_eq!(
                    created.message(),
                    Some(expected.clone()),
                    "case {case:?}: expected AWS's own refusal sentence for the type that \
                     demands an authentication type ({expected:?}), got {:?}",
                    created.message()
                );
                assert!(
                    created.field("Id").is_none() && created.field("Arn").is_none(),
                    "case {case:?}: expected no identity to be minted, got {}",
                    created.body
                );
                assert_eq!(
                    stored_count(&emulator).await,
                    before,
                    "case {case:?}: expected the store to still hold the {before} applications \
                     it held before the refused create"
                );
                continue;
            }

            assert_eq!(
                created.status, 200,
                "case {case:?}: expected HTTP 200, got {} with body {}",
                created.status, created.body
            );
            let arn = created
                .string("Arn")
                .unwrap_or_else(|| panic!("case {case:?}: expected an Arn, got {}", created.body));
            let read = get(&emulator, &arn).await;
            assert_eq!(
                read.string("ApplicationType").as_deref(),
                Some(*application_type),
                "case {case:?}: expected the stored ApplicationType to be reported, got {:?}",
                read.string("ApplicationType")
            );
            assert_eq!(
                read.field("AuthConfig"),
                auth_config.as_ref(),
                "case {case:?}: expected the stored AuthConfig to be reported, got {:?}",
                read.field("AuthConfig")
            );
        }
    }
}

/// One row of [`an_update_cannot_leave_an_application_of_that_type_without_one`]: the
/// application it starts from and the patch it sends.
struct TypedUpdateRow {
    case: String,
    /// The `ApplicationType` the application is created with, where the create names one.
    created_type: Option<&'static str>,
    /// The `AuthConfig` the application is created with, where the create names one.
    created_auth: Option<Value>,
    patch: Value,
    /// Whether the patch would leave an application of a type that must authenticate
    /// without an authentication type.
    refused: bool,
}

/// The update table. Its rows differ along what decides the resulting pair: whether the
/// type arrives in the patch or is already stored, whether the authentication type
/// arrives in the patch or is already stored, and whether the patch takes one away.
fn typed_update_rows() -> Vec<TypedUpdateRow> {
    let jwt = json!({ "AuthType": "CONNECT_JWT" });
    let typeless = json!({ "CredentialProviderIdentifier": SECRET_ARN });
    let mut rows = vec![
        TypedUpdateRow {
            case: "the patch names the type and an authentication type with it".to_string(),
            created_type: None,
            created_auth: None,
            patch: json!({ "ApplicationType": TYPE_REQUIRING_AUTH_TYPE, "AuthConfig": jwt }),
            refused: false,
        },
        TypedUpdateRow {
            case: "the patch names the type and the stored setting already has one".to_string(),
            created_type: None,
            created_auth: Some(jwt.clone()),
            patch: json!({ "ApplicationType": TYPE_REQUIRING_AUTH_TYPE }),
            refused: false,
        },
        TypedUpdateRow {
            case: "the patch replaces the setting of a stored application of that type \
                   with one that names no type"
                .to_string(),
            created_type: Some(TYPE_REQUIRING_AUTH_TYPE),
            created_auth: Some(jwt.clone()),
            patch: json!({ "AuthConfig": typeless.clone() }),
            refused: true,
        },
        TypedUpdateRow {
            case: "the patch moves the application off that type and replaces the setting \
                   with one that names no type"
                .to_string(),
            created_type: Some(TYPE_REQUIRING_AUTH_TYPE),
            created_auth: Some(jwt.clone()),
            patch: json!({ "ApplicationType": "STANDARD", "AuthConfig": typeless.clone() }),
            refused: false,
        },
        TypedUpdateRow {
            case: "the patch names the type and a setting that names no type".to_string(),
            created_type: None,
            created_auth: None,
            patch: json!({ "ApplicationType": TYPE_REQUIRING_AUTH_TYPE, "AuthConfig": typeless }),
            refused: true,
        },
    ];
    // Moving an application onto each modelled type with nothing stored to authenticate
    // with: only the type whose documentation demands an authentication type is refused.
    for application_type in APPLICATION_TYPES {
        rows.push(TypedUpdateRow {
            case: format!(
                "the patch names {application_type} alone, on an application with no stored \
                 setting"
            ),
            created_type: None,
            created_auth: None,
            patch: json!({ "ApplicationType": application_type }),
            refused: *application_type == TYPE_REQUIRING_AUTH_TYPE,
        });
    }
    rows
}

/// RULE: the same rule governs the update, judged on the application the patch would
/// leave behind — the type the patch names or the stored one, with the authentication
/// setting the patch carries or the stored one — so no sequence of calls stores an
/// application of a type that must authenticate without an authentication type, and a
/// refused patch changes nothing.
#[tokio::test]
async fn an_update_cannot_leave_an_application_of_that_type_without_one() {
    let emulator = Emulator::new();
    for (index, row) in typed_update_rows().into_iter().enumerate() {
        let case = row.case.as_str();
        let created = create(
            &emulator,
            typed_application_body(
                &format!("patched-type-{index}"),
                row.created_type,
                row.created_auth.clone(),
            ),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the application the patch targets must exist, got {} with {}",
            created.status, created.body
        );
        let arn = created
            .string("Arn")
            .expect("the create reports the new application's ARN");
        let before = get(&emulator, &arn).await;

        let patched = update(&emulator, &arn, row.patch.clone()).await;
        let after = get(&emulator, &arn).await;
        if row.refused {
            let expected = auth_type_required(TYPE_REQUIRING_AUTH_TYPE);
            assert_eq!(
                (patched.status, patched.error_type.as_str()),
                (400, "InvalidRequestException"),
                "case {case:?}: expected HTTP 400 InvalidRequestException, got {} / {:?} with \
                 body {}",
                patched.status,
                patched.error_type,
                patched.body
            );
            assert_eq!(
                patched.message(),
                Some(expected.clone()),
                "case {case:?}: expected AWS's own refusal sentence for the type that demands \
                 an authentication type ({expected:?}), got {:?}",
                patched.message()
            );
            assert_eq!(
                (after.field("ApplicationType"), after.field("AuthConfig")),
                (before.field("ApplicationType"), before.field("AuthConfig")),
                "case {case:?}: expected the refused update to leave the stored type and \
                 setting alone, got {} after {}",
                after.body,
                before.body
            );
            assert_eq!(
                after.field("LastModifiedTime"),
                before.field("LastModifiedTime"),
                "case {case:?}: expected a refused update to leave the resource's clock \
                 alone, got {:?}",
                after.field("LastModifiedTime")
            );
            continue;
        }

        assert_eq!(
            patched.status, 200,
            "case {case:?}: expected HTTP 200 from the update, got {} with body {}",
            patched.status, patched.body
        );
        // Every member the patch named reads back, so an accepted write really applied.
        for (member, value) in row.patch.as_object().expect("the patch is an object") {
            assert_eq!(
                after.field(member),
                Some(value),
                "case {case:?}: expected {member} to read back as {value}, got {:?}",
                after.field(member)
            );
        }
    }
}
