// SPDX-License-Identifier: CC0-1.0

//! The network-settings PROJECTION — the form `GetNetworkSettings` and
//! `UpdateNetworkSettings` report one network's settings in — and the layer that turns down a
//! settings body this API will not read. Driven over HTTP against one running emulator.
//!
//! The rules under test, each asserted over a SET of settings rather than over one:
//!
//! * every setting of `NetworkSettings` is reported as ONE `Setting` named by the MEMBER that
//!   carries it, and `Setting$value` is "the current value of the setting as a string", so the
//!   form of that string follows the member's modelled TYPE: a `Boolean` as 'true'/'false'
//!   with type `boolean`, the `Status` enum of read-receipt modes as that mode's NUMBER with
//!   type `int`, and the `ConsentPopupConfig` structure as the popup document serialized as
//!   JSON — one entry per member of `NetworkSettings`, never one per leaf underneath it;
//! * a network nobody has configured already reports the settings it was created with, the
//!   read-receipt mode among them, so a client reads a mode rather than nothing;
//! * a settings body outside the model's own rules — a string past a member's `@length`
//!   maximum, a status outside the `Status` value set — is turned down by the layer in front
//!   of the service: HTTP 400, the error code `BadRequestException` and the one fixed sentence
//!   `Invalid request body`, with the settings the network already held left exactly as they
//!   were. A value AT a published bound is accepted.
//!
//! Every case goes through the real router — route resolution, restJson1 deserialization,
//! modelled-constraint validation, the handler and response serialization — so what it asserts
//! is the wire behaviour a client sees.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_wickr_wickradminapi::state::{
    CONSENT_POPUP_CLOSE_BUTTON_LABEL_DEFAULT, READ_RECEIPT_STATUSES,
};

/// The status `CreateNetwork` answers a create it carried out with (see
/// `src/ops/create_network.rs`).
const CREATE_NETWORK_STATUS: u16 = 201;

/// The status the layer in front of the service turns a body it will not read down with.
const INVALID_BODY_STATUS: u16 = 400;

/// The wire error code that layer names, which this service's model does not declare.
const INVALID_BODY_CODE: &str = "BadRequestException";

/// The one sentence it states, naming neither the member that failed nor its value.
const INVALID_BODY_MESSAGE: &str = "Invalid request body";

/// `ConsentPopupConfig$header`: "Maximum 100 characters."
const POPUP_HEADER_MAX_CHARS: usize = 100;

/// `ConsentPopupConfig$content`: "Maximum 5000 characters."
const POPUP_CONTENT_MAX_CHARS: usize = 5000;

/// `ConsentPopupConfig$closeButtonLabel`: "Maximum 20 characters."
const POPUP_CLOSE_BUTTON_LABEL_MAX_CHARS: usize = 20;

/// A fresh emulator holding only this service, over its own engine, so one test's networks are
/// invisible to another's.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not the subject here; the shape of a reported setting is.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_wickr_wickradminapi::EmulatedService::new(
        engine,
    ));
    router
}

/// One request/response round trip: the status and the parsed body.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("serialize the request body"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "admin.wickr.us-east-1.amazonaws.com")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260102/us-east-1/wickr/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("build the request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).into_owned()))
    };
    (status, parsed)
}

/// Create a network and answer its minted id.
async fn create_network(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        "/networks",
        Some(json!({ "networkName": name, "accessLevel": "STANDARD" })),
    )
    .await;
    assert_eq!(
        status, CREATE_NETWORK_STATUS,
        "CreateNetwork {name:?}: expected {CREATE_NETWORK_STATUS}, got {status} with {body}"
    );
    body["networkId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateNetwork {name:?}: no networkId in {body}"))
        .to_string()
}

/// The settings of `network_id`, as `optionName -> (value, type)`.
fn reported(case: &str, body: &Value) -> BTreeMap<String, (String, String)> {
    let mut settings = BTreeMap::new();
    let list = body["settings"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a settings list, got {body}"))
        .clone();
    for setting in list {
        let member = |name: &str| {
            setting[name]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a setting with no {name} in {setting}"))
                .to_string()
        };
        let option_name = member("optionName");
        assert!(
            settings
                .insert(option_name.clone(), (member("value"), member("type")))
                .is_none(),
            "case {case:?}: {option_name} is reported twice in {body}"
        );
    }
    settings
}

/// Read one network's settings back.
async fn read_settings(
    router: &MultiServiceRouter,
    case: &str,
    network_id: &str,
) -> BTreeMap<String, (String, String)> {
    let (status, body) = call(
        router,
        "GET",
        &format!("/networks/{network_id}/settings"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetNetworkSettings expected 200, got {status} with {body}"
    );
    reported(case, &body)
}

/// Write `settings` onto one network, answering the status and the parsed body.
async fn update_settings(
    router: &MultiServiceRouter,
    network_id: &str,
    settings: Value,
) -> (u16, Value) {
    call(
        router,
        "PATCH",
        &format!("/networks/{network_id}/settings"),
        Some(json!({ "settings": settings })),
    )
    .await
}

/// RULE: the read-receipt mode is reported under the member that carries it, as that mode's
/// NUMBER with type `int` — the position of the status in the model's `Status` value set —
/// and a network nobody has configured reports the first of them.
///
/// The rows are every mode the model declares, so the mapping is asserted over the whole value
/// set rather than over one entry of it.
#[tokio::test]
async fn the_read_receipt_mode_is_reported_as_its_mode_number() {
    let router = emulator();
    let fresh = create_network(&router, "fresh-net").await;

    let case = "a network nobody has configured";
    let settings = read_settings(&router, case, &fresh).await;
    assert_eq!(
        settings.get("readReceiptConfig.status"),
        Some(&("0".to_string(), "int".to_string())),
        "case {case:?}: expected the first mode reported as its number, got {settings:?}"
    );

    for (position, status) in READ_RECEIPT_STATUSES.iter().enumerate() {
        let case = format!("the mode {status}");
        // A network of its own per row, so what the row asserts is the mode it wrote and
        // not what an earlier row left behind.
        let network_id = create_network(&router, "mode-net").await;
        let (code, body) =
            update_settings(&router, &network_id, json!({ "readReceiptConfig": { "status": status } }))
                .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateNetworkSettings expected 200, got {code} with {body}"
        );
        let expected = (position.to_string(), "int".to_string());
        assert_eq!(
            reported(&case, &body).get("readReceiptConfig.status"),
            Some(&expected),
            "case {case:?}: the update must report the mode as its number, got {body}"
        );
        let settings = read_settings(&router, &case, &network_id).await;
        assert_eq!(
            settings.get("readReceiptConfig.status"),
            Some(&expected),
            "case {case:?}: expected {expected:?} read back, got {settings:?}"
        );
    }
}

/// One row of the consent-popup table: the case, the `consentPopup` the request carries, and
/// the popup document the network is then expected to report.
type PopupRow = (&'static str, Value, Value);

/// The popups the rule below is asserted over. They differ along what a popup can differ
/// along: which members it names, whether the text is empty, whether a value sits at the
/// member's published maximum, and whether the popup is displayed at all.
///
/// The maxima are the ones `ConsentPopupConfig` publishes
/// (`smithy_query(query="shape",shape="ConsentPopupConfig")`: header 100, content 5000,
/// closeButtonLabel 20).
fn popup_rows() -> Vec<PopupRow> {
    vec![
        (
            "every member named",
            json!({
                "enabled": true,
                "header": "Retention notice",
                "content": "**Read this first**",
                "closeButtonLabel": "Close this notice ok",
            }),
            json!({
                "enabled": true,
                "header": "Retention notice",
                "content": "**Read this first**",
                "closeButtonLabel": "Close this notice ok",
            }),
        ),
        (
            "only the member the model requires",
            json!({ "enabled": true }),
            // "Defaults to \"Acknowledge\" if not provided."
            json!({ "enabled": true, "closeButtonLabel": CONSENT_POPUP_CLOSE_BUTTON_LABEL_DEFAULT }),
        ),
        (
            "a popup that is not displayed",
            json!({ "enabled": false, "header": "Off", "content": "" }),
            json!({
                "enabled": false,
                "header": "Off",
                "content": "",
                "closeButtonLabel": CONSENT_POPUP_CLOSE_BUTTON_LABEL_DEFAULT,
            }),
        ),
        (
            "every text member at its published maximum",
            json!({
                "enabled": true,
                "header": "h".repeat(POPUP_HEADER_MAX_CHARS),
                "content": "c".repeat(POPUP_CONTENT_MAX_CHARS),
                "closeButtonLabel": "l".repeat(POPUP_CLOSE_BUTTON_LABEL_MAX_CHARS),
            }),
            json!({
                "enabled": true,
                "header": "h".repeat(POPUP_HEADER_MAX_CHARS),
                "content": "c".repeat(POPUP_CONTENT_MAX_CHARS),
                "closeButtonLabel": "l".repeat(POPUP_CLOSE_BUTTON_LABEL_MAX_CHARS),
            }),
        ),
        (
            "multi-byte text",
            json!({ "enabled": true, "header": "Hinwéís", "closeButtonLabel": "Verstanden ✓" }),
            json!({
                "enabled": true,
                "header": "Hinwéís",
                "closeButtonLabel": "Verstanden ✓",
            }),
        ),
    ]
}

/// RULE: the consent popup is reported as ONE setting named `consentPopup` whose value is the
/// popup document serialized as JSON, so a client that configured a popup reads its own
/// configuration back out of the option it wrote under.
#[tokio::test]
async fn the_consent_popup_is_reported_as_one_setting_carrying_its_document() {
    let router = emulator();

    for (case, popup, expected) in popup_rows() {
        // A network of its own per row: a member a later request leaves out keeps the value
        // already stored, so a shared network would carry the earlier rows' text.
        let network_id = create_network(&router, "popup-net").await;
        let (status, body) =
            update_settings(&router, &network_id, json!({ "consentPopup": popup })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateNetworkSettings expected 200, got {status} with {body}"
        );

        for (reader, settings) in [
            ("UpdateNetworkSettings", reported(case, &body)),
            (
                "GetNetworkSettings",
                read_settings(&router, case, &network_id).await,
            ),
        ] {
            let (value, kind) = settings.get("consentPopup").cloned().unwrap_or_else(|| {
                panic!("case {case:?} via {reader}: no consentPopup setting in {settings:?}")
            });
            assert_eq!(
                kind, "string",
                "case {case:?} via {reader}: `Setting$value` is the value as a string, got \
                 type {kind:?}"
            );
            let document: Value = serde_json::from_str(&value).unwrap_or_else(|error| {
                panic!("case {case:?} via {reader}: the value must parse as the popup document, \
                        got {value:?} ({error})")
            });
            assert_eq!(
                document, expected,
                "case {case:?} via {reader}: expected the popup document {expected}, got \
                 {document}"
            );
            // No leaf of the popup is reported as a setting of its own.
            for leaf in settings.keys() {
                assert!(
                    !leaf.starts_with("consentPopup."),
                    "case {case:?} via {reader}: the popup is one setting, but {leaf} is \
                     reported beside it in {settings:?}"
                );
            }
        }
    }
}

/// One row of the refused-body table: the case, the `settings` the request carries, and
/// whether the model admits it.
type BodyRow = (&'static str, Value, bool);

/// The settings bodies the rule below is asserted over: for each modelled bound, the value AT
/// it (which the model admits) and the value one past it (which it does not), and a status
/// inside and outside the `Status` value set.
fn body_rows() -> Vec<BodyRow> {
    vec![
        (
            "a close-button label at its published maximum",
            json!({
                "consentPopup": {
                    "enabled": true,
                    "closeButtonLabel": "l".repeat(POPUP_CLOSE_BUTTON_LABEL_MAX_CHARS),
                }
            }),
            true,
        ),
        (
            "a close-button label one character past it",
            json!({
                "consentPopup": {
                    "enabled": true,
                    "closeButtonLabel": "l".repeat(POPUP_CLOSE_BUTTON_LABEL_MAX_CHARS + 1),
                }
            }),
            false,
        ),
        (
            "a header one character past its published maximum",
            json!({
                "consentPopup": {
                    "enabled": true,
                    "header": "h".repeat(POPUP_HEADER_MAX_CHARS + 1),
                }
            }),
            false,
        ),
        (
            "content one character past its published maximum",
            json!({
                "consentPopup": {
                    "enabled": true,
                    "content": "c".repeat(POPUP_CONTENT_MAX_CHARS + 1),
                }
            }),
            false,
        ),
        (
            "a status the value set declares",
            json!({ "readReceiptConfig": { "status": READ_RECEIPT_STATUSES[2] } }),
            true,
        ),
        (
            "a status outside the value set",
            json!({ "readReceiptConfig": { "status": "ALWAYS" } }),
            false,
        ),
        (
            "a status that is the empty string",
            json!({ "readReceiptConfig": { "status": "" } }),
            false,
        ),
    ]
}

/// RULE: a settings body outside the model's own rules is turned down by the layer in front of
/// the service — one status, one error code and one fixed sentence for every such body — and
/// the settings the network already held do not move; a body the model admits is applied.
#[tokio::test]
async fn a_settings_body_the_model_does_not_admit_is_turned_down_whole() {
    let router = emulator();

    for (case, settings, admitted) in body_rows() {
        let network_id = create_network(&router, "body-net").await;
        // Something stored to compare against, so a refusal that wrote half the body would
        // show up: the mode the network reports after a refusal must still be this one.
        let (status, body) = update_settings(
            &router,
            &network_id,
            json!({ "readReceiptConfig": { "status": READ_RECEIPT_STATUSES[1] } }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the setup write expected 200, got {status} with {body}"
        );
        let before = read_settings(&router, case, &network_id).await;

        let (status, answered) = update_settings(&router, &network_id, settings).await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: a body the model admits must be applied, got {status} with \
                 {answered}"
            );
            continue;
        }
        assert_eq!(
            status, INVALID_BODY_STATUS,
            "case {case:?}: expected {INVALID_BODY_STATUS}, got {status} with {answered}"
        );
        assert_eq!(
            answered["__type"].as_str(),
            Some(INVALID_BODY_CODE),
            "case {case:?}: expected the error code {INVALID_BODY_CODE}, got {answered}"
        );
        assert_eq!(
            answered["message"].as_str(),
            Some(INVALID_BODY_MESSAGE),
            "case {case:?}: expected the fixed sentence, got {answered}"
        );
        let after = read_settings(&router, case, &network_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused body must leave the stored settings as they were, \
             expected {before:?}, got {after:?}"
        );
    }
}
