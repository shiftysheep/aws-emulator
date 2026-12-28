// SPDX-License-Identifier: CC0-1.0

//! What a user-pool and app-client WRITE refuses, over the wire, driven exactly as an SDK
//! drives it (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: **a configuration a user pool or an app client could not hold is
//! refused before anything is stored, and the refusal states Amazon Cognito's own sentence for
//! that configuration.** Each row below is one such configuration, and the rows span the
//! members the rule reaches rather than one request:
//!
//! * an email configuration that sends through the caller's own Amazon SES without naming the
//!   identity it sends from;
//! * an invite message template carrying no temporary-password placeholder, over the SMS
//!   template and the email template alike;
//! * the legacy unused-account validity named beside the password policy's own
//!   temporary-password validity;
//! * a sign-in policy that permits every first factor but the password;
//! * verification before an attribute update for an attribute the pool does not verify;
//! * a schema attribute whose maximum is below its minimum, over a length and over a value;
//! * a schema naming one custom attribute twice;
//! * a schema entry that retypes or hides a standard attribute;
//! * an app client's attribute grants naming an attribute the pool's schema does not declare,
//!   or a value the pool itself maintains;
//! * an app client whose access or ID token would outlive the refresh token that renews it.
//!
//! Each rule is asserted on the CREATE and, for the members an update carries too, on the
//! UPDATE, so one rule cannot hold on one writer and not on the other. The refusals are
//! asserted to leave nothing behind: the pool listing reports only the pools the admitted
//! creates made.
//!
//! Each assertion names its case and reports the value it saw.

use serde_json::{json, Value};

use super::log_delivery_configuration::{call, error_code, error_message, ok, router};

/// The error code a refused parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// One row: the case, the operation, the request and the sentence the refusal states.
struct RefusedRow {
    case: &'static str,
    operation: &'static str,
    body: Value,
    message: &'static str,
}

/// The envelope and clause a refusal of ONE broken constraint states.
fn one_validation_error(value: &str, path: &str, pattern: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {pattern}"
    )
}

#[tokio::test]
async fn a_pool_configuration_the_pool_could_not_hold_is_refused() {
    let router = router();
    let rows = vec![
        RefusedRow {
            case: "the caller's own Amazon SES with no identity to send from",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "developer-sender-pool",
                "EmailConfiguration": { "EmailSendingAccount": "DEVELOPER" },
            }),
            message: "Source ARN is required to use DEVELOPER email sending owner",
        },
        RefusedRow {
            case: "the legacy unused-account validity beside its replacement",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "legacy-validity-pool",
                "Policies": { "PasswordPolicy": { "TemporaryPasswordValidityDays": 5 } },
                "AdminCreateUserConfig": { "UnusedAccountValidityDays": 7 },
            }),
            message: "Please use TemporaryPasswordValidityDays in PasswordPolicy instead of \
                      UnusedAccountValidityDays",
        },
        RefusedRow {
            case: "a sign-in policy permitting every first factor but the password",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "no-password-factor-pool",
                "Policies": { "SignInPolicy": { "AllowedFirstAuthFactors": ["EMAIL_OTP"] } },
            }),
            message: "Password should be configured as one of the allowed first auth factors.",
        },
        RefusedRow {
            case: "verification before an update of an attribute the pool does not verify",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "verify-before-update-pool",
                "UserAttributeUpdateSettings": {
                    "AttributesRequireVerificationBeforeUpdate": ["email"],
                },
            }),
            message: "All attributes in AttributesRequireVerificationBeforeUpdate must exist in \
                      AutoVerifiedAttributes",
        },
        RefusedRow {
            case: "a string attribute whose maximum length is below its minimum",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "short-window-pool",
                "Schema": [{
                    "Name": "level",
                    "AttributeDataType": "String",
                    "StringAttributeConstraints": { "MinLength": "10", "MaxLength": "4" },
                }],
            }),
            message: "Attribute custom:level cannot have a max length shorter than it's min \
                      length",
        },
        RefusedRow {
            case: "a number attribute whose maximum value is below its minimum",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "small-window-pool",
                "Schema": [{
                    "Name": "n2",
                    "AttributeDataType": "Number",
                    "NumberAttributeConstraints": { "MinValue": "100", "MaxValue": "10" },
                }],
            }),
            message: "Attribute custom:n2 cannot have a max value smaller than it's min value",
        },
        RefusedRow {
            case: "a schema naming one custom attribute twice",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "duplicate-attribute-pool",
                "Schema": [
                    { "Name": "dept", "AttributeDataType": "String" },
                    { "Name": "dept", "AttributeDataType": "String" },
                ],
            }),
            message: "Duplicate custom attribute names custom:dept are not allowed in a user \
                      pool schema.",
        },
        RefusedRow {
            case: "a schema entry retyping a standard attribute",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "retyped-standard-pool",
                "Schema": [{ "Name": "email", "AttributeDataType": "Number" }],
            }),
            message: "You can not change AttributeDataType or set developerOnlyAttribute for \
                      standard schema attribute email",
        },
        RefusedRow {
            case: "a schema entry hiding a standard attribute behind the developer namespace",
            operation: "CreateUserPool",
            body: json!({
                "PoolName": "hidden-standard-pool",
                "Schema": [{
                    "Name": "email",
                    "AttributeDataType": "String",
                    "DeveloperOnlyAttribute": true,
                }],
            }),
            message: "You can not change AttributeDataType or set developerOnlyAttribute for \
                      standard schema attribute email",
        },
    ];

    for row in rows {
        let (status, payload) = call(&router, row.operation, &row.body).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status} with {payload}",
            row.case
        );
        assert_eq!(
            error_code(&payload),
            INVALID_PARAMETER,
            "case {:?}: expected {INVALID_PARAMETER}, got {payload}",
            row.case
        );
        assert_eq!(
            error_message(&payload),
            row.message,
            "case {:?}: expected {:?}, got {:?}",
            row.case,
            row.message,
            error_message(&payload)
        );
    }

    // Every create above was refused, so the account holds no pool at all: a refused create
    // stores nothing.
    let listed = ok(&router, "ListUserPools", &json!({ "MaxResults": 60 })).await;
    let pools = listed["UserPools"].as_array().map(Vec::len).unwrap_or(0);
    assert_eq!(
        pools, 0,
        "a refused create leaves no pool behind, got {listed}"
    );
}

#[tokio::test]
async fn an_invite_message_template_carrying_no_placeholder_is_refused() {
    let router = router();
    // The expression Amazon Cognito holds each template to: the pool's placeholder-bearing
    // email class (`smithy_query(query="shape",shape="EmailVerificationMessageType")`) and,
    // for the SMS template, this model's own text for it
    // (`smithy_query(query="shape",shape="SmsInviteMessageType")`) with that placeholder.
    let email_pattern = r"[\p{L}\p{M}\p{S}\p{N}\p{P}\s*]*\{####\}[\p{L}\p{M}\p{S}\p{N}\p{P}\s*]*";
    // The SMS template's expression carries the inline-flag group this model's own text for the
    // member opens with (`^(?s)`), once at the open and once after the placeholder, so each run
    // beside the placeholder spans newlines too.
    let sms_pattern = r"(?s).*\{####\}(?s).*";
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "an email template with no placeholder",
            json!({ "EmailMessage": "Welcome aboard." }),
            one_validation_error(
                "Welcome aboard.",
                "adminCreateUserConfig.inviteMessage.emailMessage",
                email_pattern,
            ),
        ),
        (
            "an SMS template with no placeholder",
            json!({ "SMSMessage": "Welcome aboard." }),
            one_validation_error(
                "Welcome aboard.",
                "adminCreateUserConfig.inviteMessage.smsMessage",
                sms_pattern,
            ),
        ),
    ];
    for (case, template, expected) in rows {
        let (status, payload) = call(
            &router,
            "CreateUserPool",
            &json!({
                "PoolName": "invite-template-pool",
                "AdminCreateUserConfig": { "InviteMessageTemplate": template },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {payload}"
        );
        assert_eq!(
            error_code(&payload),
            INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {payload}"
        );
        assert_eq!(
            error_message(&payload),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&payload)
        );
    }

    // A template that carries the placeholder is stored, and read back through the describe.
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "invite-template-pool",
            "AdminCreateUserConfig": {
                "InviteMessageTemplate": {
                    "EmailMessage": "Your temporary password is {####}",
                    "SMSMessage": "Your code is {####}",
                },
            },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string();
    let read = ok(
        &router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    let template = &read["UserPool"]["AdminCreateUserConfig"]["InviteMessageTemplate"];
    assert_eq!(
        template["EmailMessage"].as_str(),
        Some("Your temporary password is {####}"),
        "the stored pool carries the template it was created with, got {read}"
    );
    assert_eq!(
        template["SMSMessage"].as_str(),
        Some("Your code is {####}"),
        "the stored pool carries the template it was created with, got {read}"
    );

    // And a template whose placeholder sits on a LINE of its own is stored too: the runs the
    // SMS expression admits beside the placeholder span newlines, which is what the inline-flag
    // group the member's own text opens with sets.
    let multi_line = "Your temporary password is\n{####}\nSign in soon.";
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "invite-template-pool-multiline",
            "AdminCreateUserConfig": {
                "InviteMessageTemplate": { "SMSMessage": multi_line },
            },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string();
    let read = ok(
        &router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    assert_eq!(
        read["UserPool"]["AdminCreateUserConfig"]["InviteMessageTemplate"]["SMSMessage"].as_str(),
        Some(multi_line),
        "case a multi-line SMS template: expected it stored as sent, got {read}"
    );
}

#[tokio::test]
async fn an_app_client_configuration_the_client_could_not_hold_is_refused() {
    let router = router();
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "app-client-refusal-pool" }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string();

    // One app client the updates below address, created with a configuration every rule
    // admits.
    let client = ok(
        &router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": "admitted-client" }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted app client id: {client}"))
        .to_string();

    // (case, the members the write carries beside the pool and the client, the sentence)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a read grant naming an attribute the pool's schema does not declare",
            json!({ "ReadAttributes": ["email", "custom:absent"] }),
            "Invalid read attributes specified while a client",
        ),
        (
            "a write grant naming an attribute the pool's schema does not declare",
            json!({ "WriteAttributes": ["custom:absent"] }),
            "Invalid write attributes specified while a client",
        ),
        (
            "a write grant naming the user's immutable id",
            json!({ "WriteAttributes": ["sub"] }),
            "Invalid write attributes specified while a client",
        ),
        (
            "a write grant naming a verification flag the pool maintains",
            json!({ "WriteAttributes": ["email_verified"] }),
            "Invalid write attributes specified while a client",
        ),
        (
            "an access token configured to outlive the refresh token",
            json!({
                "AccessTokenValidity": 2,
                "RefreshTokenValidity": 1,
                "TokenValidityUnits": { "AccessToken": "hours", "RefreshToken": "hours" },
            }),
            "Access and Id Token expiration times must be less than or equal to refresh token \
             expiration times.",
        ),
        (
            "an ID token configured to outlive the refresh token",
            json!({
                "IdTokenValidity": 120,
                "RefreshTokenValidity": 60,
                "TokenValidityUnits": { "IdToken": "minutes", "RefreshToken": "minutes" },
            }),
            "Access and Id Token expiration times must be less than or equal to refresh token \
             expiration times.",
        ),
    ];

    for (case, configuration, sentence) in rows {
        // The same configuration is refused on the create and on the update, each with the
        // sentence naming the write that submitted it.
        for (operation, doing, addressed) in [
            ("CreateUserPoolClient", "creating", json!({})),
            (
                "UpdateUserPoolClient",
                "updating",
                json!({ "ClientId": client_id }),
            ),
        ] {
            let mut body = json!({
                "UserPoolId": user_pool_id,
                "ClientName": "refused-client",
            });
            for source in [&configuration, &addressed] {
                for (member, value) in source.as_object().into_iter().flatten() {
                    if let Some(target) = body.as_object_mut() {
                        target.insert(member.clone(), value.clone());
                    }
                }
            }
            let expected = sentence.replace("while a client", &format!("while {doing} a client"));
            let (status, payload) = call(&router, operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?} on {operation}: expected HTTP 400, got {status} with {payload}"
            );
            assert_eq!(
                error_code(&payload),
                INVALID_PARAMETER,
                "case {case:?} on {operation}: expected {INVALID_PARAMETER}, got {payload}"
            );
            assert_eq!(
                error_message(&payload),
                expected,
                "case {case:?} on {operation}: expected {expected:?}, got {:?}",
                error_message(&payload)
            );
        }
    }

    // The grants the pool's schema DOES declare are stored, and read back through the
    // describe.
    let granted = ok(
        &router,
        "UpdateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientId": client_id,
            "ClientName": "admitted-client",
            "ReadAttributes": ["email", "email_verified"],
            "WriteAttributes": ["email"],
        }),
    )
    .await;
    assert_eq!(
        granted["UserPoolClient"]["WriteAttributes"],
        json!(["email"]),
        "an admitted grant is stored, got {granted}"
    );
    let read = ok(
        &router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientId": client_id }),
    )
    .await;
    assert_eq!(
        read["UserPoolClient"]["ReadAttributes"],
        json!(["email", "email_verified"]),
        "the stored app client carries the grant it was updated with, got {read}"
    );

    // Only the one admitted app client is listed: every refused write above stored nothing.
    let listed = ok(
        &router,
        "ListUserPoolClients",
        &json!({ "UserPoolId": user_pool_id, "MaxResults": 60 }),
    )
    .await;
    let names: Vec<&str> = listed["UserPoolClients"]
        .as_array()
        .map(|clients| {
            clients
                .iter()
                .filter_map(|client| client["ClientName"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        names,
        vec!["admitted-client"],
        "a refused write leaves no app client behind, got {listed}"
    );
}

#[tokio::test]
async fn an_update_refuses_the_configuration_the_create_refuses() {
    let router = router();
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "pool-update-refusal-pool" }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string();

    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "the caller's own Amazon SES with no identity to send from",
            json!({ "EmailConfiguration": { "EmailSendingAccount": "DEVELOPER" } }),
            "Source ARN is required to use DEVELOPER email sending owner",
        ),
        (
            "the legacy unused-account validity beside its replacement",
            json!({
                "Policies": { "PasswordPolicy": { "TemporaryPasswordValidityDays": 5 } },
                "AdminCreateUserConfig": { "UnusedAccountValidityDays": 7 },
            }),
            "Please use TemporaryPasswordValidityDays in PasswordPolicy instead of \
             UnusedAccountValidityDays",
        ),
        (
            "a sign-in policy permitting every first factor but the password",
            json!({ "Policies": { "SignInPolicy": { "AllowedFirstAuthFactors": ["SMS_OTP"] } } }),
            "Password should be configured as one of the allowed first auth factors.",
        ),
        (
            "verification before an update of an attribute the pool does not verify",
            json!({
                "UserAttributeUpdateSettings": {
                    "AttributesRequireVerificationBeforeUpdate": ["phone_number"],
                },
            }),
            "All attributes in AttributesRequireVerificationBeforeUpdate must exist in \
             AutoVerifiedAttributes",
        ),
    ];

    for (case, configuration, sentence) in rows {
        let mut body = json!({ "UserPoolId": user_pool_id });
        for (member, value) in configuration.as_object().into_iter().flatten() {
            if let Some(target) = body.as_object_mut() {
                target.insert(member.clone(), value.clone());
            }
        }
        let (status, payload) = call(&router, "UpdateUserPool", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {payload}"
        );
        assert_eq!(
            error_code(&payload),
            INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {payload}"
        );
        assert_eq!(
            error_message(&payload),
            sentence,
            "case {case:?}: expected {sentence:?}, got {:?}",
            error_message(&payload)
        );
    }

    // Every update above was refused, so the pool is the one the create stored.
    let read = ok(
        &router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    assert_eq!(
        read["UserPool"]["Name"].as_str(),
        Some("pool-update-refusal-pool"),
        "a refused update leaves the pool as it was, got {read}"
    );
}

#[tokio::test]
async fn a_grown_schema_is_held_to_the_rules_a_created_one_is() {
    let router = router();
    let created = ok(
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "grown-schema-pool" }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string();

    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "an attribute whose maximum length is below its minimum",
            json!([{
                "Name": "level",
                "AttributeDataType": "String",
                "StringAttributeConstraints": { "MinLength": "10", "MaxLength": "4" },
            }]),
            "Attribute custom:level cannot have a max length shorter than it's min length",
        ),
        (
            "an attribute whose maximum value is below its minimum",
            json!([{
                "Name": "n2",
                "AttributeDataType": "Number",
                "NumberAttributeConstraints": { "MinValue": "100", "MaxValue": "10" },
            }]),
            "Attribute custom:n2 cannot have a max value smaller than it's min value",
        ),
    ];

    for (case, custom_attributes, sentence) in rows {
        let (status, payload) = call(
            &router,
            "AddCustomAttributes",
            &json!({
                "UserPoolId": user_pool_id,
                "CustomAttributes": custom_attributes,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {payload}"
        );
        assert_eq!(
            error_message(&payload),
            sentence,
            "case {case:?}: expected {sentence:?}, got {:?}",
            error_message(&payload)
        );
    }

    // The pool's schema is the one the create configured: every add above stored nothing.
    let read = ok(
        &router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    let added: Vec<&str> = read["UserPool"]["SchemaAttributes"]
        .as_array()
        .map(|schema| {
            schema
                .iter()
                .filter_map(|entry| entry["Name"].as_str())
                .filter(|name| name.starts_with("custom:"))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        added.is_empty(),
        "a refused add grows the schema with nothing, got {added:?}"
    );
}
