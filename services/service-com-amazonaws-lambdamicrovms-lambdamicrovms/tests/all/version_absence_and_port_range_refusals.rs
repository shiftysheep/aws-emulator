// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the REFUSALS this service answers when a version-addressed call
//! resolves to no version record, and when an `allowedPorts` range is not a range —
//! driven over the same router the emulator boots.
//!
//! RULE: a version-addressed call answers for the version RECORD, so once the removal a
//! delete owed has taken it the address resolves to nothing and every such call — the
//! `@idempotent` `DeleteMicrovmImageVersion` included — is refused with the modelled
//! `ResourceNotFoundException` (HTTP 404, the error shape named in `x-amzn-errortype`),
//! exactly as it is for a version the image never held; the documented idempotency covers
//! only the window in which the record is still there with its deletion in flight.
//!
//! RULE: each version-addressed operation words its own not-found sentence — the delete
//! names the resolved image's ARN and the version with `, version: `, while the version
//! READ names the whole address it was given, the `imageIdentifier` in the form the
//! request spelled it and the version with `, Version: ` — and the read answers that one
//! sentence whichever half of the address resolves to nothing.
//!
//! RULE: `CreateMicrovmAuthToken` refuses an `allowedPorts` entry whose `range` starts
//! past where it ends — the one rule `PortRange` cannot express, since the model
//! constrains each endpoint to a `PortNumber` but not their ordering — with HTTP 400
//! `ValidationException` naming both endpoints the request carried.
//!
//! Each test states that rule and exercises it over a SET of inputs; the values any one
//! row happens to carry are examples, not the specification. The expected sentences are
//! written out here rather than taken from the crate, so the assertion is the recorded
//! wire text and not whatever the crate formats. The wire harness (`emulator`, `call`,
//! `poll_until`, …) is the one `microvm_lifecycle` owns, the version read is
//! `image_build_outcome`'s and the delete, its poll and the multi-version image are
//! `image_version_deletion`'s.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    service_state, FIRST_IMAGE_VERSION, MICROVM_STATE_RUNNING, VERSION_STATE_DELETING,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::image_build_outcome::get_version;
use crate::image_version_deletion::{
    delete_version, image_with_versions, poll_until_version_gone,
};
use crate::microvm_lifecycle::{
    as_uri_value, call, call_for_error_type, emulator, emulator_with_engine, expected_image_arn,
    poll_until_microvm_state, run_microvm, ERROR_TYPE_LOCATOR, REGION,
};

/// How long a held-back deletion is parked for: long enough that no host, however loaded,
/// makes it due while the case that holds it runs.
const HELD_BACK: Duration = Duration::from_secs(3_600);

/// The sentence `DeleteMicrovmImageVersion` (and the other version-addressed calls that
/// resolve an image first) answers for a version the resolved image does not hold: the
/// image's ARN and the version label the request carried.
fn delete_version_absence_sentence(image_arn: &str, image_version: &str) -> String {
    format!("MicroVM image version not found: {image_arn}, version: {image_version}")
}

/// The sentence `GetMicrovmImageVersion` answers for an address that resolves to no
/// version record: the `imageIdentifier` in the form the request spelled it and the
/// version label it named. Note the capital-V `Version: ` — this is NOT the delete's
/// sentence above, and neither operation answers the other's.
///
/// Written out here rather than taken from the crate, so a suite asserting it pins the
/// recorded wording independently of the helper that produces it.
pub(crate) fn read_version_absence_sentence(identifier: &str, image_version: &str) -> String {
    format!("MicroVMImage not found for MicroVMImage: {identifier}, Version: {image_version}")
}

/// The same delete as [`delete_version`], with the `x-amzn-errortype` header of the answer
/// beside its status and body — how a `restJson1` client resolves the error shape a
/// refusal names.
async fn delete_version_for_error_type(
    router: &MultiServiceRouter,
    identifier: &str,
    image_version: &str,
) -> (u16, String, Value) {
    let uri = format!(
        "/2025-09-09/microvm-images/{}/versions/{}",
        as_uri_value(identifier),
        as_uri_value(image_version)
    );
    call_for_error_type(router, REGION, "DELETE", &uri, None).await
}

/// `POST /2025-09-09/microvms/{microvmIdentifier}/auth-token`.
async fn auth_token(
    router: &MultiServiceRouter,
    microvm_identifier: &str,
    body: Value,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!(
            "/2025-09-09/microvms/{}/auth-token",
            as_uri_value(microvm_identifier)
        ),
        Some(body),
    )
    .await
}

/// One row of [`a_delete_of_a_version_that_is_not_there_is_the_modelled_not_found`]: the
/// version label the refused delete addresses and the identifier form it addresses the
/// image by.
struct AbsentVersionCase {
    case: &'static str,
    target: &'static str,
    by_arn: bool,
}

/// RULE: a delete addressed at a version the resolved image does not hold is refused with
/// the modelled `ResourceNotFoundException` — HTTP 404, the error shape named in
/// `x-amzn-errortype`, the message naming the image's ARN and the version label — whether
/// the image never held that version or an earlier delete has already taken it, because
/// either way the address resolves to no version record.
#[tokio::test]
async fn a_delete_of_a_version_that_is_not_there_is_the_modelled_not_found() {
    let router = emulator();
    let case = "the absent versions";

    // An image holding three settled versions, so every row below is refused for the
    // version it addresses rather than for the last-version rule.
    let arn = image_with_versions(&router, case, "absent-versions", 3).await;

    // One version the image DID hold, taken by a delete that has settled: from here its
    // label is a label the image no longer holds, like the never-held ones beside it.
    let (status, taken) = delete_version(&router, &arn, FIRST_IMAGE_VERSION).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the earlier delete expected 200, got {status} {taken}"
    );
    poll_until_version_gone(&router, case, &arn, FIRST_IMAGE_VERSION).await;

    // Rows differ in HOW the label fails to be a version the image holds — one an earlier
    // delete took, a generation never built, a held generation written another way, a bare
    // major, and a label that is no version of this service at all — and in the identifier
    // form the request carries. `imageVersion` is `@length(1..2048)` with pattern
    // `^[^\s]+$` (`smithy_query(query="operation", operation="DeleteMicrovmImageVersion")`),
    // so every label is one the boundary admits and the handler must answer for.
    let rows = vec![
        AbsentVersionCase {
            case: "a version an earlier delete took, by ARN",
            target: FIRST_IMAGE_VERSION,
            by_arn: true,
        },
        AbsentVersionCase {
            case: "a version an earlier delete took, by name",
            target: FIRST_IMAGE_VERSION,
            by_arn: false,
        },
        AbsentVersionCase {
            case: "a generation never built",
            target: "9.9",
            by_arn: true,
        },
        AbsentVersionCase {
            case: "a held generation written another way",
            target: "2.00",
            by_arn: false,
        },
        AbsentVersionCase {
            case: "a bare major",
            target: "3",
            by_arn: true,
        },
        AbsentVersionCase {
            case: "no version of this service at all",
            target: "latest",
            by_arn: false,
        },
    ];

    for AbsentVersionCase {
        case,
        target,
        by_arn,
    } in rows
    {
        let identifier = match by_arn {
            true => arn.clone(),
            false => "absent-versions".to_string(),
        };
        let (status, error_type, body) =
            delete_version_for_error_type(&router, &identifier, target).await;
        assert_eq!(
            status, 404,
            "case {case:?}: {identifier}/{target} expected HTTP 404, got {status} {body}"
        );
        assert_eq!(
            body["__type"].as_str(),
            Some("ResourceNotFoundException"),
            "case {case:?}: expected the body to name ResourceNotFoundException, got {body}"
        );
        let qualified = format!("ResourceNotFoundException{ERROR_TYPE_LOCATOR}");
        assert_eq!(
            error_type, qualified,
            "case {case:?}: expected x-amzn-errortype {qualified:?}, got {error_type:?}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(delete_version_absence_sentence(&arn, target).as_str()),
            "case {case:?}: expected the delete's version-absence sentence, got {:?}",
            body["message"]
        );
        assert!(
            body["state"].is_null(),
            "case {case:?}: a refusal reports no deletion state, got {body}"
        );
    }

    // The positive control: a version the image still holds deletes through the same path,
    // so the rows above are refused by the lookup and not by a dead path.
    let (status, accepted) = delete_version(&router, &arn, "2.0").await;
    assert_eq!(
        status, 200,
        "case {case:?}: a version the image holds still deletes, got {status} {accepted}"
    );
}

/// RULE: the delete's documented idempotency is the window in which the record is still
/// THERE with its removal in flight — a repeat inside it reports that same `DELETING`
/// state and schedules nothing new — and past it, once the record is gone, the same repeat
/// is the modelled 404.
#[tokio::test]
async fn a_version_delete_is_idempotent_only_while_the_removal_is_in_flight() {
    let (router, engine) = emulator_with_engine();
    let case = "the idempotency window";
    let name = "in-flight-window";

    // Two settled versions, so the delete below is accepted rather than refused as the
    // image's last version.
    let arn = image_with_versions(&router, case, name, 2).await;

    let (status, started) = delete_version(&router, &arn, FIRST_IMAGE_VERSION).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the delete expected 200, got {status} {started}"
    );
    assert_eq!(
        started["state"].as_str(),
        Some(VERSION_STATE_DELETING),
        "case {case:?}: the deletion is asynchronous, got {:?}",
        started["state"]
    );

    // Hold the removal back in the store, so the window the idempotency covers is open
    // for as long as this case needs rather than for as long as the host takes.
    park_version_deletion(&engine, name, FIRST_IMAGE_VERSION, HELD_BACK, case);

    for repeat in 1..=2 {
        let (status, again) = delete_version(&router, &arn, FIRST_IMAGE_VERSION).await;
        assert_eq!(
            status, 200,
            "case {case:?}: repeat {repeat} inside the window expected 200, got {status} {again}"
        );
        assert_eq!(
            again["state"].as_str(),
            Some(VERSION_STATE_DELETING),
            "case {case:?}: repeat {repeat} reports the deletion already in flight, got {:?}",
            again["state"]
        );
        assert_eq!(
            again["imageVersion"].as_str(),
            Some(FIRST_IMAGE_VERSION),
            "case {case:?}: repeat {repeat} names the version the request carried, got {:?}",
            again["imageVersion"]
        );
    }

    // Let the clock owe the removal again: once it has taken the record, the address
    // resolves to nothing and the very same repeat is refused.
    park_version_deletion(&engine, name, FIRST_IMAGE_VERSION, Duration::ZERO, case);
    poll_until_version_gone(&router, case, &arn, FIRST_IMAGE_VERSION).await;

    let (status, settled) = delete_version(&router, &arn, FIRST_IMAGE_VERSION).await;
    assert_eq!(
        status, 404,
        "case {case:?}: past the window the repeat is refused, got {status} {settled}"
    );
    assert_eq!(
        settled["message"].as_str(),
        Some(delete_version_absence_sentence(&arn, FIRST_IMAGE_VERSION).as_str()),
        "case {case:?}: expected the delete's version-absence sentence, got {:?}",
        settled["message"]
    );

    // The version the delete never addressed is untouched by any of it.
    let (status, kept) = get_version(&router, &arn, "2.0").await;
    assert_eq!(
        status, 200,
        "case {case:?}: the other version is still served, got {status} {kept}"
    );
}

/// Move the instant at which the removal of `image_version` of the image `name` becomes
/// due to `from_now` from this instant, writing the record the handlers read.
///
/// The span a transition is owed is the emulator's own, so a case that needs the window it
/// opens to be open — or closed — says so in the store rather than waiting on the host.
fn park_version_deletion(
    engine: &engine::InMemoryEngine,
    name: &str,
    image_version: &str,
    from_now: Duration,
    case: &str,
) {
    let state = service_state(engine).unwrap_or_else(|| panic!("case {case:?}: the service's own store"));
    let mut store = state.lock();
    let version = store
        .image_mut(REGION, name)
        .and_then(|image| image.versions.get_mut(image_version))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the image {name:?} holds version {image_version}")
        });
    version.delete_due_at = Some(std::time::Instant::now() + from_now);
}

/// RULE: the version READ is addressed at an image AND a version, so every address that
/// resolves to no version record — a version the resolved image does not hold, one a
/// settled delete took, or an own-account image the clock has already removed — is the
/// modelled 404 carrying that read's ONE not-found sentence, built from the identifier in
/// the form the request spelled it and the version it named.
#[tokio::test]
async fn a_version_read_answers_one_not_found_sentence_for_the_address_it_was_given() {
    let router = emulator();
    let case = "the unresolvable version addresses";
    let name = "read-absence";

    let arn = image_with_versions(&router, case, name, 2).await;
    let (status, taken) = delete_version(&router, &arn, FIRST_IMAGE_VERSION).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the earlier delete expected 200, got {status} {taken}"
    );
    poll_until_version_gone(&router, case, &arn, FIRST_IMAGE_VERSION).await;

    // Rows differ in WHICH half of the address resolves to nothing and in how: a version
    // a settled delete took, one the image never held, one written with a wider minor — and,
    // for the image half, an own-account identifier naming no record at all. Each is
    // addressed by both identifier forms, because the sentence carries the form the request
    // spelled. Every label is in the `major.minor` form a version is NAMED in, which is what
    // this read addresses by; a label in no such form is an address as well, answered the
    // same way, which `version_label_form` owns.
    let absent_image = expected_image_arn("never-created");
    let rows: Vec<(&str, Vec<String>, &str)> = vec![
        (
            "a version a settled delete took",
            vec![name.to_string(), arn.clone()],
            FIRST_IMAGE_VERSION,
        ),
        (
            "a generation never built",
            vec![name.to_string(), arn.clone()],
            "9.9",
        ),
        (
            "a held generation written another way",
            vec![name.to_string(), arn.clone()],
            "2.00",
        ),
        (
            "a generation written with a wider minor",
            vec![name.to_string(), arn.clone()],
            "1.0000",
        ),
        (
            "an own-account image naming no record",
            vec![absent_image.clone()],
            FIRST_IMAGE_VERSION,
        ),
        (
            "an own-account image naming no record, a version nothing ever held",
            vec![absent_image.clone()],
            "9.9",
        ),
    ];

    for (case, identifiers, image_version) in rows {
        for identifier in identifiers {
            let row = format!("{case:?} on {identifier:?} version {image_version}");
            let (status, body) = get_version(&router, &identifier, image_version).await;
            assert_eq!(
                status, 404,
                "case {row}: expected HTTP 404, got {status} {body}"
            );
            assert_eq!(
                body["__type"].as_str(),
                Some("ResourceNotFoundException"),
                "case {row}: expected ResourceNotFoundException, got {body}"
            );
            assert_eq!(
                body["message"].as_str(),
                Some(read_version_absence_sentence(&identifier, image_version).as_str()),
                "case {row}: expected the read's own not-found sentence, got {:?}",
                body["message"]
            );
            // The two operations' sentences are different text, so the read never answers
            // the delete's.
            assert_ne!(
                body["message"].as_str(),
                Some(delete_version_absence_sentence(&arn, image_version).as_str()),
                "case {row}: the read must not answer the delete's sentence, got {:?}",
                body["message"]
            );
        }
    }

    // The positive control: the version the image still holds is served through the same
    // path.
    let (status, served) = get_version(&router, name, "2.0").await;
    assert_eq!(
        status, 200,
        "case {case:?}: the held version is served, got {status} {served}"
    );
}

/// RULE: an `allowedPorts` entry whose `range` starts past where it ends is refused with
/// HTTP 400 `ValidationException` naming both endpoints the request carried, wherever in
/// the list the entry sits; a range whose start does not pass its end is accepted.
#[tokio::test]
async fn an_inverted_allowed_ports_range_is_refused_naming_both_endpoints() {
    let router = emulator();
    let case = "the port ranges";

    let arn = image_with_versions(&router, case, "port-ranges", 1).await;
    let (status, run) = run_microvm(&router, json!({"imageIdentifier": arn})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: running a MicroVM expected 200, got {status} {run}"
    );
    let microvm_id = run["microvmId"].as_str().unwrap_or_default().to_string();
    poll_until_microvm_state(&router, case, &microvm_id, MICROVM_STATE_RUNNING).await;

    // `PortRange$startPort`/`$endPort` are both `PortNumber @range(1..65535)`
    // (`smithy_query(query="shape", shape="PortRange")`), so the rows span the inversions
    // the boundary admits: adjacent endpoints, the published bounds inverted, the top of
    // the range, and an inverted entry sitting after a well-formed one in the list.
    let rows: Vec<(&str, i64, i64, Value)> = vec![
        (
            "adjacent endpoints, inverted",
            9_001,
            9_000,
            json!([{"range": {"startPort": 9_001, "endPort": 9_000}}]),
        ),
        (
            "the published bounds, inverted",
            65_535,
            1,
            json!([{"range": {"startPort": 65_535, "endPort": 1}}]),
        ),
        (
            "the top of the published range, inverted",
            65_535,
            65_534,
            json!([{"range": {"startPort": 65_535, "endPort": 65_534}}]),
        ),
        (
            "the bottom of the published range, inverted",
            2,
            1,
            json!([{"range": {"startPort": 2, "endPort": 1}}]),
        ),
        (
            "an inverted range after a single port and a well-formed range",
            443,
            80,
            json!([
                {"port": 8_080},
                {"range": {"startPort": 1, "endPort": 1_024}},
                {"range": {"startPort": 443, "endPort": 80}},
            ]),
        ),
    ];

    for (case, start_port, end_port, allowed_ports) in rows {
        let (status, refused) = auth_token(
            &router,
            &microvm_id,
            json!({"expirationInMinutes": 15, "allowedPorts": allowed_ports}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            refused["__type"].as_str(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {refused}"
        );
        let expected = format!("startPort ({start_port}) must be <= endPort ({end_port})");
        assert_eq!(
            refused["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {:?}",
            refused["message"]
        );
    }

    // The controls: a range whose start does not pass its end is a range, including the
    // single-port one where the two endpoints meet, so each is accepted and the refusals
    // above are the ordering check and not a dead path.
    let accepted: Vec<(&str, Value)> = vec![
        (
            "a well-ordered range",
            json!([{"range": {"startPort": 8_000, "endPort": 9_000}}]),
        ),
        (
            "endpoints that meet",
            json!([{"range": {"startPort": 443, "endPort": 443}}]),
        ),
        (
            "the published bounds in order",
            json!([{"range": {"startPort": 1, "endPort": 65_535}}]),
        ),
    ];
    for (case, allowed_ports) in accepted {
        let (status, minted) = auth_token(
            &router,
            &microvm_id,
            json!({"expirationInMinutes": 15, "allowedPorts": allowed_ports}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} {minted}"
        );
    }
}
