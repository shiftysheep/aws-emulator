// SPDX-License-Identifier: CC0-1.0

//! What a call addressed AT a MicroVM image version answers for the `imageVersion` LABEL
//! itself.
//!
//! RULE: the `imageVersion` label is an ADDRESS, not a FORM this service judges. Every label
//! naming a generation this service can hold — the `major.minor` pair it mints, and every
//! other spelling the member's own modelled constraints admit (`NonBlankString`,
//! `@length(1..2048)` and `@pattern ^[^\s]+$`; `smithy_query(query="operation",
//! operation="GetMicrovmImageVersion,UpdateMicrovmImageVersion")`, which the request boundary
//! already enforces) — is looked up under, so a call addressed at a version
//! (`GetMicrovmImageVersion`, `UpdateMicrovmImageVersion`) answers about the RECORDS: the
//! record for a generation the image holds, and the modelled 404 for every other label,
//! whatever shape that label is written in and whatever width it runs to. A label naming a
//! generation number PAST the count this service holds is the one refusal of the label itself,
//! which `version_label_constraints` owns. The IMAGE half of the address is answered for
//! FIRST, so a value that is no identifier of this API and one outside this account's
//! namespace each keep their own verdict whatever the label beside them says.
//!
//! Each test states that rule and exercises it over a SET of labels — the `major.minor` form
//! every version this service mints carries, and every way a label departs from it — rather
//! than the one value any row happens to carry. The wire harness (`emulator`, `call`, …) is the
//! one `microvm_lifecycle` owns.

use serde_json::Value;
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    image_not_found_message, image_version_not_found_message, invalid_arn_format_message,
    version_address_image_not_found_message, FIRST_IMAGE_VERSION, VERSION_STATUS_INACTIVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::image_version_deletion::image_with_versions;
use crate::image_version_status_publication::publish_status;
use crate::microvm_lifecycle::{
    as_uri_value, call, call_for_error_type, emulator, expected_image_arn, ACCOUNT,
    ERROR_TYPE_LOCATOR, REGION,
};
use crate::version_absence_and_port_range_refusals::read_version_absence_sentence;

/// The maximum `@length` the `imageVersion` label's own target declares
/// (`NonBlankString`, `@length(1..2048)`; `smithy_query(query="operation",
/// operation="GetMicrovmImageVersion")`), so a row AT it is a label the request boundary
/// still admits and the handler must answer for.
const MAX_LABEL_LENGTH: usize = 2048;

/// `GET /2025-09-09/microvm-images/{imageIdentifier}/versions/{imageVersion}`.
async fn get_version(
    router: &MultiServiceRouter,
    identifier: &str,
    image_version: &str,
) -> (u16, Value) {
    let uri = format!(
        "/2025-09-09/microvm-images/{}/versions/{}",
        as_uri_value(identifier),
        as_uri_value(image_version)
    );
    call(router, "GET", &uri, None).await
}

/// Both calls addressed at ONE version of a MicroVM image, each as the operation the model
/// names and the answer it gave for the address.
async fn version_addressed(
    router: &MultiServiceRouter,
    identifier: &str,
    image_version: &str,
) -> Vec<(&'static str, (u16, Value))> {
    vec![
        (
            "GetMicrovmImageVersion",
            get_version(router, identifier, image_version).await,
        ),
        (
            "UpdateMicrovmImageVersion",
            publish_status(router, identifier, image_version, VERSION_STATUS_INACTIVE).await,
        ),
    ]
}

/// Every way a label departs from the `major.minor` generation this service mints: no minor at
/// all (a bare counter, and the long run of digits a client sends when it means a counter), a
/// word that is no version, more than two components, an empty component either side, and a
/// component that is not decimal. None of them is a bad REQUEST — each is an address nothing is
/// held under.
fn labels_in_no_version_form() -> Vec<(&'static str, String)> {
    vec![
        ("a bare generation counter", "9".to_string()),
        (
            "a run of digits at the width the member admits, with no minor",
            "0".repeat(MAX_LABEL_LENGTH),
        ),
        ("a word that is no version at all", "latest".to_string()),
        ("three components", "1.0.1".to_string()),
        ("a major with an empty minor", "1.".to_string()),
        ("an empty major", ".1".to_string()),
        ("a minor that is not decimal", "1.x".to_string()),
        ("a major that is not decimal", "v1.0".to_string()),
        ("a signed major", "-1.0".to_string()),
    ]
}

/// Labels of the minted form, differing in the width and the spelling of their components: the
/// one this service mints, a generation nothing built, the same generation written another
/// way, one below the first, and components run out to the width the member admits.
fn labels_in_version_form() -> Vec<(&'static str, String)> {
    let widest_minor = MAX_LABEL_LENGTH - "1.".len();
    vec![
        ("the generation this service mints", FIRST_IMAGE_VERSION.to_string()),
        ("a generation nothing built", "2.0".to_string()),
        ("the first generation written another way", "1.00".to_string()),
        ("a generation below the first", "0.9".to_string()),
        ("wide counters either side", format!("{}.{}", u64::MAX, u64::MAX)),
        (
            "a minor run out to the width the member admits",
            format!("1.{}", "0".repeat(widest_minor)),
        ),
    ]
}

/// Every label a row drives the rule over: the minted form and every departure from it, which
/// the rule treats alike.
fn every_label() -> Vec<(&'static str, String)> {
    let mut labels = labels_in_version_form();
    labels.extend(labels_in_no_version_form());
    labels
}

/// Assert `answer` is this read's own not-found for the address `identifier`/`image_version`.
fn assert_version_address_not_found(case: &str, answer: &(u16, Value), expected: &str) {
    let (status, body) = answer;
    assert_eq!(
        *status, 404,
        "case {case:?}: a label nothing is held under is the modelled not-found, got {status} \
         {body}"
    );
    assert_eq!(
        body["__type"].as_str(),
        Some("ResourceNotFoundException"),
        "case {case:?}: expected ResourceNotFoundException, got {body}"
    );
    let actual = body["message"].as_str().unwrap_or_default();
    assert_eq!(
        actual, expected,
        "case {case:?}: expected the not-found sentence naming the address, got {actual:?}"
    );
}

/// RULE: a label in NO `major.minor` form is still an address — both calls answer about the
/// records under it, never a bad request about its shape, whether or not the image half
/// resolves to anything.
#[tokio::test]
async fn a_label_in_no_version_form_is_answered_about_the_records() {
    let router = emulator();
    let case = "the labels in no version form";

    let held = image_with_versions(&router, case, "held", 1).await;
    let absent = expected_image_arn("never-created");

    // Rows differ in what the IMAGE half of the address resolves to as well: an image this
    // account holds, and an own-account identifier nothing was created under.
    for (form, image_version) in labels_in_no_version_form() {
        for (operation, answer) in version_addressed(&router, &held, &image_version).await {
            let row = format!("{operation} on an image this account holds with {form}");
            let expected = match operation == "GetMicrovmImageVersion" {
                true => version_address_image_not_found_message(&held, &image_version),
                false => image_version_not_found_message(&held, &image_version),
            };
            assert_version_address_not_found(&row, &answer, &expected);
        }

        for (operation, answer) in version_addressed(&router, &absent, &image_version).await {
            let row = format!("{operation} on an absent own-account image with {form}");
            let expected = match operation == "GetMicrovmImageVersion" {
                true => version_address_image_not_found_message(&absent, &image_version),
                false => image_not_found_message(&absent),
            };
            assert_version_address_not_found(&row, &answer, &expected);
        }
    }

    // The not-found quotes the label WHOLE — a long one is echoed byte for byte, with none
    // of the framework's own elision of a long value in it.
    let long = "0".repeat(MAX_LABEL_LENGTH);
    let (_, body) = get_version(&router, &held, &long).await;
    let message = body["message"].as_str().unwrap_or_default().to_string();
    assert!(
        message.contains(long.as_str()),
        "case {case:?}: the refusal must quote the whole label, got {} characters",
        message.len()
    );
    for marker in ["... [", " bytes]"] {
        assert!(
            !message.contains(marker),
            "case {case:?}: the refusal must carry no {marker:?} of the framework's own, got \
             {} characters",
            message.len()
        );
    }

    // The positive control: the version the held image carries is still served and still
    // publishable through the same two paths, so the rows above are answered by the lookup
    // and not by a dead path.
    for (operation, (status, body)) in version_addressed(&router, &held, FIRST_IMAGE_VERSION).await
    {
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} on the held version expected 200, got {status} {body}"
        );
    }
}

/// RULE: a label OF the minted form is addressed and answered about the records the same way —
/// whatever width its components run to — so the two halves of the table are one rule.
#[tokio::test]
async fn a_major_minor_label_is_answered_about_the_records() {
    let router = emulator();
    let case = "the labels of the minted form";

    let held = image_with_versions(&router, case, "held", 1).await;
    let absent = expected_image_arn("never-created");

    for (form, image_version) in labels_in_version_form() {
        // On an image this account holds, the answer is about the VERSION: the record for
        // the generation it carries, the modelled 404 for every other.
        let (status, body) = get_version(&router, &held, &image_version).await;
        let row = format!("GetMicrovmImageVersion on the held image with {form}");
        match image_version == FIRST_IMAGE_VERSION {
            true => assert_eq!(
                status, 200,
                "case {row:?}: the generation the image carries is served, got {status} {body}"
            ),
            false => {
                let expected = version_address_image_not_found_message(&held, &image_version);
                assert_version_address_not_found(&row, &(status, body), &expected);
            }
        }

        // The version status update answers the same way about the same records.
        let (status, body) =
            publish_status(&router, &held, &image_version, VERSION_STATUS_INACTIVE).await;
        let row = format!("UpdateMicrovmImageVersion on the held image with {form}");
        match image_version == FIRST_IMAGE_VERSION {
            true => assert_eq!(
                status, 200,
                "case {row:?}: the generation the image carries is published, got {status} {body}"
            ),
            false => {
                let expected = image_version_not_found_message(&held, &image_version);
                assert_version_address_not_found(&row, &(status, body), &expected);
            }
        }

        // And on an own-account identifier nothing was created under, the answer is about
        // the IMAGE half.
        for (operation, answer) in version_addressed(&router, &absent, &image_version).await {
            let row = format!("{operation} on an absent image with {form}");
            let expected = match operation == "GetMicrovmImageVersion" {
                true => version_address_image_not_found_message(&absent, &image_version),
                false => image_not_found_message(&absent),
            };
            assert_version_address_not_found(&row, &answer, &expected);
        }
    }
}

/// RULE: the whole WIRE ENVELOPE of that answer is the modelled not-found one — HTTP 404,
/// the `ResourceNotFoundException` shape named in `x-amzn-errortype` in the qualified form as
/// well as in the body, and this read's own address sentence filled from the request — for a
/// label in no `major.minor` form, whichever of the identifier's two spellings addressed the
/// image, so a client keyed on the absence of a version is never handed a bad request about
/// the label's shape.
#[tokio::test]
async fn a_label_in_no_version_form_is_not_found_on_the_wire() {
    let router = emulator();
    let case = "the wire envelope of an absent label";

    // One image this account holds, addressed BOTH ways `MicrovmImageIdentifier` admits —
    // the name the create was given and the ARN this service minted for it — so the row
    // pins that the sentence echoes the identifier as the REQUEST spelled it.
    let name = "held";
    let arn = image_with_versions(&router, case, name, 1).await;

    for (form, image_version) in labels_in_no_version_form() {
        for identifier in [name, arn.as_str()] {
            let row = format!("GetMicrovmImageVersion on {identifier:?} with {form}");
            let (status, error_type, body) = call_for_error_type(
                &router,
                REGION,
                "GET",
                &format!(
                    "/2025-09-09/microvm-images/{}/versions/{}",
                    as_uri_value(identifier),
                    as_uri_value(&image_version)
                ),
                None,
            )
            .await;
            assert_version_address_not_found(
                &row,
                &(status, body.clone()),
                &read_version_absence_sentence(identifier, &image_version),
            );
            let expected = format!("ResourceNotFoundException{ERROR_TYPE_LOCATOR}");
            assert_eq!(
                error_type, expected,
                "case {row:?}: expected x-amzn-errortype {expected:?}, got {error_type:?}"
            );
        }
    }

    // The positive control: the generation the image holds is still served through the same
    // path, with no error shape named anywhere, so the rows above are answered by the lookup.
    let (status, error_type, served) = call_for_error_type(
        &router,
        REGION,
        "GET",
        &format!(
            "/2025-09-09/microvm-images/{}/versions/{FIRST_IMAGE_VERSION}",
            as_uri_value(&arn)
        ),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the held version is served, got {status} {served}"
    );
    assert_eq!(
        error_type, "",
        "case {case:?}: a success names no error shape, got {error_type:?}"
    );
}

/// RULE: the IMAGE half of the address is answered for first, so a value that is no
/// identifier of this API, and one outside this account's namespace, each keep their own
/// verdict whatever label stands beside them.
#[tokio::test]
async fn the_identifier_verdict_comes_before_the_label() {
    let router = emulator();
    let case = "the identifier verdicts";

    // Rows differ in HOW the identifier half fails: a value that is no identifier this API
    // can address at all (the bad request the identifier's own form gives), and an
    // identifier outside this account's own image namespace (the authorization verdict
    // every customer-facing call addressed at one takes).
    let rows: Vec<(&str, String, u16, Option<String>)> = vec![
        (
            "a value that is no identifier of this API",
            "not-an-identifier".to_string(),
            400,
            Some(invalid_arn_format_message("not-an-identifier")),
        ),
        (
            "another account's ARN for an image name",
            format!("arn:aws:lambda:{REGION}:210987654321:microvm-image:held"),
            403,
            None,
        ),
    ];

    for (form, identifier, expected_status, expected_message) in &rows {
        for (label_form, image_version) in every_label() {
            for (operation, (status, body)) in
                version_addressed(&router, identifier, &image_version).await
            {
                let row = format!("{operation} on {form} with {label_form}");
                assert_eq!(
                    status, *expected_status,
                    "case {row:?}: the identifier's own verdict stands, got {status} {body}"
                );
                let message = body["message"].as_str().unwrap_or_default();
                if let Some(expected) = expected_message {
                    assert_eq!(
                        message,
                        expected.as_str(),
                        "case {row:?}: expected {expected:?}, got {message:?}"
                    );
                }
                assert!(
                    !message.contains("Invalid microVMImageVersion"),
                    "case {row:?}: no label of the member's own is refused for its shape, got \
                     {message:?}"
                );
            }
        }
    }

    // The control: the same labels on an identifier of this account's OWN namespace are
    // answered about the records, so the rows above are answered by the identifier.
    let own = format!("arn:aws:lambda:{REGION}:{ACCOUNT}:microvm-image:never-created");
    for (label_form, image_version) in every_label() {
        for (operation, answer) in version_addressed(&router, &own, &image_version).await {
            let row = format!("{case}: {operation} on an own-account ARN with {label_form}");
            let expected = match operation == "GetMicrovmImageVersion" {
                true => version_address_image_not_found_message(&own, &image_version),
                false => image_not_found_message(&own),
            };
            assert_version_address_not_found(&row, &answer, &expected);
        }
    }
}
