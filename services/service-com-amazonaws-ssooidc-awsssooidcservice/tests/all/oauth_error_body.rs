// SPDX-License-Identifier: CC0-1.0

//! The BODY every modelled refusal of this service is answered in, end to end over the
//! wire.
//!
//! RULE: each operation of this API is an OAuth 2.0 endpoint, so a modelled failure is
//! answered as the error object RFC 6749 §5.2 defines and as this service's error shapes
//! model it — a JSON object carrying `error` and `error_description` and NO other member —
//! with the HTTP status of that shape and the shape's own name carried in the
//! `x-amzn-ErrorType` response header, where a restJson1 client resolves it from. A client
//! decoding the token endpoint's body strictly as that object therefore reads nothing it
//! does not model, and one branching on the shape still finds it.
//!
//! The rows span what the rule generalises over: the operation and its route, the refusal
//! class, the HTTP status (400 and 401), and whether the refusal is settled before any
//! record is read or after one was resolved.
//!
//! Every case drives the service through the router the production emulator serves,
//! using the harness the device-flow suite beside this file builds.

use serde_json::{json, Value};

use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;
use ssooidc::state::{
    DESCRIPTION_INVALID_CLIENT, DESCRIPTION_INVALID_CLIENT_TYPE, DESCRIPTION_INVALID_DEVICE_CODE,
    DESCRIPTION_INVALID_REFRESH_TOKEN, DESCRIPTION_INVALID_REQUEST, DESCRIPTION_INVALID_START_URL,
    GRANT_TYPE_DEVICE_CODE, GRANT_TYPE_REFRESH_TOKEN,
};

use crate::device_authorization_flow::{assert_error_shape, start_url, Emulator, REGION};

/// The routes the four operations are bound to (`smithy_query(query="digest")`).
const REGISTER_PATH: &str = "/client/register";
const TOKEN_PATH: &str = "/token";
const IAM_TOKEN_PATH: &str = "/token?aws_iam=t";
const DEVICE_AUTHORIZATION_PATH: &str = "/device_authorization";

/// A never-registered IAM Identity Center application ARN, for the `CreateTokenWithIAM`
/// rows: that operation's `clientId` "is an application ARN that has OAuth grants
/// configured".
const UNKNOWN_APPLICATION_ARN: &str =
    "arn:aws:sso::111122223333:application/ssoins-0000000000000000/apl-0000000000000000";

/// The ONLY members an error body of this endpoint carries, as every one of its error
/// shapes models them
/// (`smithy_query(query="shape",shape="com.amazonaws.ssooidc#InvalidGrantException")`).
const MODELLED_MEMBERS: [&str; 2] = ["error", "error_description"];

/// One refused request and the whole response it must answer with.
struct Row {
    case: &'static str,
    path: &'static str,
    body: Value,
    status: u16,
    shape: &'static str,
    error: &'static str,
    description: &'static str,
}

/// RULE (above): a modelled refusal's body holds the members its error shape models and
/// nothing else, and the shape it is travels in `x-amzn-ErrorType`.
#[tokio::test]
async fn a_modelled_refusal_answers_the_oauth_error_object_and_names_its_shape_in_the_header() {
    let emulator = Emulator::new();
    let (client_id, client_secret) = emulator.registered_client(json!({})).await;

    let rows: Vec<Row> = vec![
        Row {
            case: "a deviceCode this service never issued",
            path: TOKEN_PATH,
            body: json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "grantType": GRANT_TYPE_DEVICE_CODE,
                "deviceCode": "a-device-code-nothing-issued",
            }),
            status: 400,
            shape: "InvalidGrantException",
            error: "invalid_grant",
            description: DESCRIPTION_INVALID_DEVICE_CODE,
        },
        Row {
            case: "a grantType CreateToken does not serve",
            path: TOKEN_PATH,
            body: json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "grantType": "client_credentials",
            }),
            status: 400,
            shape: "InvalidRequestException",
            error: "invalid_request",
            description: DESCRIPTION_INVALID_REQUEST,
        },
        Row {
            case: "a refreshToken this service never issued",
            path: IAM_TOKEN_PATH,
            body: json!({
                "clientId": UNKNOWN_APPLICATION_ARN,
                "grantType": GRANT_TYPE_REFRESH_TOKEN,
                "refreshToken": "a-refresh-token-nothing-issued",
            }),
            status: 400,
            shape: "InvalidGrantException",
            error: "invalid_grant",
            description: DESCRIPTION_INVALID_REFRESH_TOKEN,
        },
        Row {
            case: "a grantType CreateTokenWithIAM does not serve",
            path: IAM_TOKEN_PATH,
            body: json!({
                "clientId": UNKNOWN_APPLICATION_ARN,
                "grantType": GRANT_TYPE_DEVICE_CODE,
            }),
            status: 401,
            shape: "InvalidClientException",
            error: "invalid_client",
            description: DESCRIPTION_INVALID_CLIENT,
        },
        Row {
            case: "a clientType this service does not register",
            path: REGISTER_PATH,
            body: json!({"clientName": "demo", "clientType": "confidential"}),
            status: 400,
            shape: "InvalidClientMetadataException",
            error: "invalid_client_metadata",
            description: DESCRIPTION_INVALID_CLIENT_TYPE,
        },
        Row {
            case: "a startUrl that is not a URL",
            path: DEVICE_AUTHORIZATION_PATH,
            body: json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "startUrl": "sim2real-not-a-url",
            }),
            status: 400,
            shape: "InvalidRequestException",
            error: "invalid_request",
            description: DESCRIPTION_INVALID_START_URL,
        },
        Row {
            case: "a clientId no registration carries",
            path: DEVICE_AUTHORIZATION_PATH,
            body: json!({
                "clientId": "a-client-id-no-registration-carries",
                "clientSecret": "a-secret-no-registration-was-minted",
                "startUrl": start_url(),
            }),
            status: 401,
            shape: "InvalidClientException",
            error: "invalid_client",
            description: DESCRIPTION_INVALID_CLIENT,
        },
    ];

    // The table must reach both statuses the error shapes carry and more than one
    // operation, or it would pin the envelope of one refusal rather than of the service.
    assert!(
        rows.iter().any(|row| row.status == 401) && rows.iter().any(|row| row.status == 400),
        "case \"the table\": expected rows for both 400 and 401"
    );

    for row in &rows {
        let case = row.case;
        let (status, error_type, response) =
            emulator.post_with_error_type(row.path, REGION, &row.body).await;
        assert_eq!(
            status, row.status,
            "case {case:?}: expected HTTP {}, got {status} with {response}",
            row.status
        );
        assert_error_shape(case, error_type.as_deref(), row.shape);

        let members = response
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: expected a JSON object, got {response}"));
        let mut names: Vec<&str> = members.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            MODELLED_MEMBERS.to_vec(),
            "case {case:?}: expected exactly the members the error shape models, got {response}"
        );
        assert_eq!(
            (
                response["error"].as_str(),
                response["error_description"].as_str(),
            ),
            (Some(row.error), Some(row.description)),
            "case {case:?}: expected the OAuth error object of its class, got {response}"
        );
        // The shape name belongs to the header alone: a client decoding the body strictly
        // must not meet a discriminator in it.
        assert!(
            !response.to_string().contains(row.shape),
            "case {case:?}: the body must not name the {} shape, got {response}",
            row.shape
        );
    }
}
