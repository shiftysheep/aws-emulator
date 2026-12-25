// SPDX-License-Identifier: CC0-1.0

//! What a call addressed AT a MicroVM image version answers for an `imageVersion` label
//! that names no GENERATION this service can hold.
//!
//! RULE: a MicroVM image version NAMES a generation as a decimal count — the `major.minor`
//! pair this service mints and reads back as a pair of counts — so a component of the label
//! written as a decimal run carries a NUMBER, and a number past the count this service holds
//! names a generation this API can never address. A call addressed at such a label is
//! refused as a bad REQUEST, HTTP 400 `ValidationException` carrying `Invalid
//! microVMImageVersion '<the label as sent>'`, before the address is looked up; every label
//! the service CAN hold stays an address and is answered about the records — leading zeros
//! carry no value, so a run of them is the generation `0` however wide it is written, and a
//! component that is no decimal run at all names no generation number to be out of range.
//! `imageVersion` is `NonBlankString`, `@length(1..2048)` with `@pattern ^[^\s]+$`
//! (`smithy_query(query="operation", operation="GetMicrovmImageVersion,
//! UpdateMicrovmImageVersion,DeleteMicrovmImageVersion,GetMicrovmImageBuild,
//! ListMicrovmImageBuilds")`), and the operations bind `ValidationException` (400) beside
//! `ResourceNotFoundException` (404), so both answers below are modelled ones.
//!
//! Each test drives that rule over a SET of labels — the published count's own bound and one
//! past it, a run of digits at the width the member admits, a wide run of zeros, and the
//! same numbers in each half of a `major.minor` pair — across every operation that binds the
//! label, rather than the one value any row happens to carry. The wire harness (`emulator`,
//! `call_for_error_type`, …) is the one `microvm_lifecycle` owns.

use serde_json::{json, Value};
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    invalid_image_version_message, FIRST_IMAGE_VERSION, VERSION_STATUS_INACTIVE,
};
use crate::image_version_deletion::image_with_versions;
use crate::microvm_lifecycle::{call_for_error_type, emulator, expected_image_arn, ACCOUNT, REGION};

/// The form this service's wire qualifies every error shape with in `x-amzn-errortype`, as
/// the `error_type_locator_form` suite states it.
const LOCATOR: &str = ":http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/";

/// The widest `imageVersion` label the member's own `@length` maximum admits
/// (`NonBlankString`, `@length(1..2048)`), so a row AT that width is one the request
/// boundary still hands to the handler.
const MAX_LABEL_LENGTH: usize = 2048;

/// A build id of the form this service mints, so a row addressed at a build differs from
/// its siblings only in the version label beside it.
const SOME_BUILD_ID: &str = "build-0000000000000000";

/// Every call this model binds the `imageVersion` path label on, as the operation the model
/// names and the request that addresses it.
fn calls_addressed_at_a_version(
    identifier: &str,
    label: &str,
) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    let version_uri = format!("/2025-09-09/microvm-images/{identifier}/versions/{label}");
    vec![
        ("GetMicrovmImageVersion", "GET", version_uri.clone(), None),
        (
            "UpdateMicrovmImageVersion",
            "PATCH",
            version_uri.clone(),
            Some(json!({"status": VERSION_STATUS_INACTIVE})),
        ),
        (
            "DeleteMicrovmImageVersion",
            "DELETE",
            version_uri.clone(),
            None,
        ),
        (
            "GetMicrovmImageBuild",
            "GET",
            format!("{version_uri}/builds/{SOME_BUILD_ID}"),
            None,
        ),
        (
            "ListMicrovmImageBuilds",
            "GET",
            format!("{version_uri}/builds"),
            None,
        ),
    ]
}

/// The widest generation this service holds, as a decimal count: the `u64` its own
/// `major.minor` parse reads a component back as (`crate::state::version_order`).
fn widest_generation() -> String {
    u64::MAX.to_string()
}

/// One past that count, as a decimal run: the same digits with one more place.
fn past_the_widest_generation() -> String {
    format!("{}0", u64::MAX)
}

/// Labels naming a generation number PAST the count this service holds, each a different way
/// of running past it: one place over the bound, the bound exceeded in the major, in the
/// minor, and a run of digits at the width the member's `@length` admits (which is what a
/// client sends when it means a counter and keeps typing).
fn labels_past_the_count() -> Vec<(&'static str, String)> {
    vec![
        (
            "one place past the widest generation",
            past_the_widest_generation(),
        ),
        (
            "a major past the widest generation",
            format!("{}.0", past_the_widest_generation()),
        ),
        (
            "a minor past the widest generation",
            format!("1.{}", past_the_widest_generation()),
        ),
        (
            "a run of digits at the width the member admits",
            "1".repeat(MAX_LABEL_LENGTH),
        ),
        (
            "both halves run out to the width the member admits",
            format!(
                "{}.{}",
                "9".repeat(MAX_LABEL_LENGTH / 2 - 1),
                "8".repeat(MAX_LABEL_LENGTH / 2)
            ),
        ),
    ]
}

/// Labels naming a generation the service CAN hold, each one answering a row above: the
/// widest generation itself, that generation in either half of a pair, a wide run of zeros
/// (a value of `0`, however wide), and a wide run of zeros carrying a generation at the end.
fn labels_within_the_count() -> Vec<(&'static str, String)> {
    vec![
        ("the widest generation", widest_generation()),
        (
            "the widest generation as the major",
            format!("{}.0", widest_generation()),
        ),
        (
            "the widest generation as the minor",
            format!("1.{}", widest_generation()),
        ),
        (
            "a run of zeros at the width the member admits",
            "0".repeat(MAX_LABEL_LENGTH),
        ),
        (
            "a minor whose leading zeros run to the width the member admits",
            format!("1.{}9", "0".repeat(MAX_LABEL_LENGTH - 3)),
        ),
    ]
}

/// Assert `answer` is the refusal a label naming no holdable generation takes, quoting the
/// label as the request carried it.
fn assert_invalid_image_version(case: &str, answer: &(u16, String, Value), label: &str) {
    let (status, error_type, body) = answer;
    assert_eq!(
        *status, 400,
        "case {case:?}: a label naming no generation this service holds is a bad request, \
         got {status} with {} characters of message",
        body["message"].as_str().unwrap_or_default().len()
    );
    assert_eq!(
        body["__type"].as_str(),
        Some("ValidationException"),
        "case {case:?}: expected ValidationException, got {:?}",
        body["__type"]
    );
    assert_eq!(
        error_type,
        &format!("ValidationException{LOCATOR}"),
        "case {case:?}: expected the ValidationException error type, got {error_type:?}"
    );
    let expected = invalid_image_version_message(label);
    let actual = body["message"].as_str().unwrap_or_default();
    assert_eq!(
        actual,
        expected.as_str(),
        "case {case:?}: expected this refusal's own sentence quoting the label whole, got \
         {} characters: {:?}",
        actual.len(),
        actual.chars().take(80).collect::<String>()
    );
}

/// RULE: every call addressed at a version refuses a label whose decimal components name a
/// generation past the count this service holds — before the address is looked up, so
/// whatever the image half of the address resolves to and whatever the operation would have
/// answered for an address holding nothing.
#[tokio::test]
async fn a_label_past_the_count_this_service_holds_is_refused_before_the_lookup() {
    let router = emulator();
    let case = "the labels past the count";

    let held = image_with_versions(&router, case, "held", 1).await;
    // Rows differ in what the IMAGE half of the address resolves to as well: an image this
    // account holds, and an own-account identifier nothing was created under — the label is
    // refused either way, because no lookup can follow it.
    let identifiers: Vec<(&str, String)> = vec![
        ("an image this account holds", held.clone()),
        (
            "an own-account identifier nobody created",
            expected_image_arn("never-created"),
        ),
    ];

    for (image_form, identifier) in &identifiers {
        for (label_form, label) in labels_past_the_count() {
            for (operation, method, uri, body) in calls_addressed_at_a_version(identifier, &label) {
                let answer = call_for_error_type(&router, REGION, method, &uri, body).await;
                let row = format!("{operation} on {image_form} with {label_form}");
                assert_invalid_image_version(&row, &answer, &label);
            }
        }
    }

    // The positive control: the generation the held image carries is still served through
    // the same path, so the rows above are refused by the label and not by a dead path.
    let served = format!("/2025-09-09/microvm-images/{held}/versions/{FIRST_IMAGE_VERSION}");
    let (status, _, body) = call_for_error_type(&router, REGION, "GET", &served, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the held version is still served, got {status} {body}"
    );
}

/// RULE: the other side of that bound — a label naming a generation the service CAN hold is
/// an ADDRESS, answered about the records (the modelled 404, or the empty page the builds
/// listing answers an address holding nothing with) and never with this refusal, however
/// wide the label is written.
#[tokio::test]
async fn a_label_within_the_count_this_service_holds_is_an_address() {
    let router = emulator();
    let case = "the labels within the count";

    let held = image_with_versions(&router, case, "held", 1).await;

    for (label_form, label) in labels_within_the_count() {
        for (operation, method, uri, body) in calls_addressed_at_a_version(&held, &label) {
            let (status, _, answered) =
                call_for_error_type(&router, REGION, method, &uri, body).await;
            let row = format!("{operation} on an image this account holds with {label_form}");
            let message = answered["message"].as_str().unwrap_or_default();
            assert!(
                !message.contains("Invalid microVMImageVersion"),
                "case {row:?}: a generation this service can hold is an address, got {status} \
                 with {:?}",
                message.chars().take(80).collect::<String>()
            );
            let expected = match operation == "ListMicrovmImageBuilds" {
                // The builds listing refuses nothing: an address holding no builds is an
                // empty page.
                true => 200,
                false => 404,
            };
            assert_eq!(
                status, expected,
                "case {row:?}: expected the answer about the records, got {status} {answered}"
            );
        }
    }
}

/// RULE: the authorization verdict on the `imageIdentifier` still comes FIRST — an
/// identifier outside this account's own image namespace, and a value that is no identifier
/// of this API at all, each keep their own verdict whatever label stands beside them — so
/// the label's refusal never tells a caller with no permission on an identifier anything
/// about it.
#[tokio::test]
async fn the_identifier_verdict_comes_before_the_label_refusal() {
    let router = emulator();

    // Rows differ in HOW the identifier half fails: outside this account's own namespace
    // (the authorization verdict), and no identifier of this API at all (the identifier's own
    // bad request).
    let rows: Vec<(&str, String, u16, &str)> = vec![
        (
            "another account's ARN for an image name",
            format!("arn:aws:lambda:{REGION}:210987654321:microvm-image:held"),
            403,
            "AccessDeniedException",
        ),
        (
            "a value that is no identifier of this API",
            "not-an-identifier".to_string(),
            400,
            "ValidationException",
        ),
    ];

    for (image_form, identifier, expected_status, expected_shape) in &rows {
        for (label_form, label) in labels_past_the_count() {
            for (operation, method, uri, body) in calls_addressed_at_a_version(identifier, &label) {
                let (status, _, answered) =
                    call_for_error_type(&router, REGION, method, &uri, body).await;
                let row = format!("{operation} on {image_form} with {label_form}");
                assert_eq!(
                    status, *expected_status,
                    "case {row:?}: the identifier's own verdict stands, got {status} {:?}",
                    answered["message"]
                        .as_str()
                        .unwrap_or_default()
                        .chars()
                        .take(80)
                        .collect::<String>()
                );
                assert_eq!(
                    answered["__type"].as_str(),
                    Some(*expected_shape),
                    "case {row:?}: expected {expected_shape}, got {:?}",
                    answered["__type"]
                );
            }
        }
    }

    // The control: the same labels on an identifier of this account's OWN namespace are
    // refused for the label, so the rows above are answered by the identifier.
    let own = format!("arn:aws:lambda:{REGION}:{ACCOUNT}:microvm-image:never-created");
    for (label_form, label) in labels_past_the_count() {
        for (operation, method, uri, body) in calls_addressed_at_a_version(&own, &label) {
            let answer = call_for_error_type(&router, REGION, method, &uri, body).await;
            let row = format!("{operation} on an own-account ARN with {label_form}");
            assert_invalid_image_version(&row, &answer, &label);
        }
    }
}
