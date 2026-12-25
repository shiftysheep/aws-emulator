// SPDX-License-Identifier: CC0-1.0

//! WHEN the detector a request's URI path names decides the answer: before the request is
//! refused for a member its BODY does not carry, over the restJson1 wire.
//!
//! The rule under test: a detector-scoped call whose `detectorId` label this account and
//! Region do not hold is refused on that detector — HTTP 400 under the
//! `InvalidInputException` class, carried in both the body's `__type` and its modelled
//! `type` member and enveloped in the `BadRequestException` shape the `x-amzn-errortype`
//! header names — rather than for a member its body omits: an absent member says nothing
//! about the detector the request addressed, so it is refused only once that detector
//! resolves. A value the request DID supply that the service will not take keeps its own
//! refusal ahead of the detector, which is where this service's other refusal suites pin
//! it (`modeled_constraint_refusals`, `entity_set_id_refusal_classes`).
//!
//! The rows differ along what the rule generalises over: the operation and the shape of
//! its request (a GET with no body, a POST whose body omits one required member, a POST
//! whose body omits several, a POST whose body is complete, a POST whose body carries a
//! value outside a modelled bound), the depth of the path under the label, and the FORM of
//! the detector id (a well-formed minted id nothing minted, the same upper-cased, and a
//! value that could not be a detector id at all — which is the parameter failure rather
//! than the ownership one).
//!
//! Every request goes over the wire through `MultiServiceRouter::dispatch`, so this suite
//! exercises routing, the modelled-constraint walk and the handlers together. WHAT each
//! operation answers a held detector with beyond its status is its own suite's rule
//! (`detector_lifecycle`, `ip_set_lifecycle`, `investigation_listing`); this one owns which
//! of the two answers — the detector's or the body's — the service gives.

use serde_json::{json, Value};

use crate::detector_lifecycle::{
    call, error_code, error_shape, investigation_detector, new_router, Router, ABSENT_DETECTOR_ID,
};

/// The error CLASS this service answers an unacceptable input with, in both the body's
/// `__type` and its `type` member.
const INVALID_INPUT: &str = "InvalidInputException";

/// The modelled error SHAPE every 400 of this service is enveloped in, which restJson1
/// resolves the error shape from (`x-amzn-errortype`), and the class the request BOUNDARY
/// names in the body of a refusal it made itself.
const ENVELOPE: &str = "BadRequestException";

/// The sentence a well-formed `detectorId` this account and Region do not hold is refused
/// with, written out here rather than read from the service so this suite pins the words.
const NOT_OWNED: &str =
    "The request is rejected because the input detectorId is not owned by the current account.";

/// The sentence a value that could not be a `detectorId` at all is refused with. See
/// [`NOT_OWNED`].
const INVALID_VALUE: &str =
    "The request is rejected because the parameter detectorId has an invalid value.";

/// The one sentence the request BOUNDARY refuses a value outside a bound the model
/// declares with, naming neither the member nor the bound. See [`NOT_OWNED`].
const INVALID_INPUT_PARAMETERS: &str =
    "The request is rejected because the one or more input parameters have invalid values.";

/// An `InvestigationId` of the modelled form (`pattern ^[a-fA-F0-9\-]+$`,
/// `smithy_query(operation="GetInvestigation")`) that no create ever minted.
const ABSENT_INVESTIGATION_ID: &str = "7f1d2c3b-4a59-4e6f-8a0b-1c2d3e4f5a6b";

/// What the service answers a request naming a detector this endpoint does NOT hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unheld {
    /// The detector decides: the ownership or parameter refusal about `detectorId`.
    DetectorRefused,
    /// The request supplied a value the service will not take, which is refused on that
    /// value whatever the detector.
    ValueRefused,
}

/// What the operation itself answers a request naming a detector this endpoint DOES hold —
/// the answer a request naming one it does not never reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    /// The request is complete and the operation serves it.
    Served,
    /// The body is unacceptable, so the request is refused on the BODY: a 400 that says
    /// nothing about the detector.
    BodyRefused,
    /// The request is complete and names a sub-resource the detector does not hold.
    NotFound,
}

/// One detector-scoped request: the operation's path under the detector label, the body it
/// carries, and what the service answers for a detector it does and does not hold.
struct Case {
    operation: &'static str,
    method: &'static str,
    /// The path UNDER `/detector/{detectorId}`, empty for the detector itself.
    suffix: String,
    body: Option<Value>,
    unheld: Unheld,
    held: Held,
}

/// One request's path, with `detector_id` in the label.
fn path(detector_id: &str, suffix: &str) -> String {
    format!("/detector/{detector_id}{suffix}")
}

/// The requests under test: operations bound at four different depths under the detector
/// label, with bodies of every shape the request boundary treats differently.
fn cases() -> Vec<Case> {
    vec![
        // The recorded shape of the defect: a body that omits a member the operation
        // requires (`ListInvestigationRecords.InvestigationId`,
        // `smithy_query(operation="ListInvestigationRecords")`), which the request
        // boundary refuses before a handler runs.
        Case {
            operation: "ListInvestigationRecords (no investigationId)",
            method: "POST",
            suffix: "/investigation/records".to_string(),
            body: Some(json!({})),
            unheld: Unheld::DetectorRefused,
            held: Held::BodyRefused,
        },
        // The same operation with the member supplied: the detector still decides, and a
        // held detector reaches the operation's own answer about the investigation.
        Case {
            operation: "ListInvestigationRecords (investigationId supplied)",
            method: "POST",
            suffix: "/investigation/records".to_string(),
            body: Some(json!({"investigationId": ABSENT_INVESTIGATION_ID})),
            unheld: Unheld::DetectorRefused,
            held: Held::NotFound,
        },
        // The boundary of the rule: a value the request DID supply, outside the bound the
        // model declares for it (`MaxResults`, `range 1..50`), is refused on that value
        // whether or not the detector resolves.
        Case {
            operation: "ListInvestigationRecords (maxResults past its bound)",
            method: "POST",
            suffix: "/investigation/records".to_string(),
            body: Some(json!({"investigationId": ABSENT_INVESTIGATION_ID, "maxResults": 999})),
            unheld: Unheld::ValueRefused,
            held: Held::BodyRefused,
        },
        // A GET carrying no body at all, two labels deep.
        Case {
            operation: "GetInvestigation",
            method: "GET",
            suffix: format!("/investigation/{ABSENT_INVESTIGATION_ID}"),
            body: None,
            unheld: Unheld::DetectorRefused,
            held: Held::NotFound,
        },
        // The detector itself: the shallowest detector-scoped path there is.
        Case {
            operation: "GetDetector",
            method: "GET",
            suffix: String::new(),
            body: None,
            unheld: Unheld::DetectorRefused,
            held: Held::Served,
        },
        // A listing whose body carries nothing it requires.
        Case {
            operation: "ListInvestigations",
            method: "POST",
            suffix: "/investigation/list".to_string(),
            body: Some(json!({})),
            unheld: Unheld::DetectorRefused,
            held: Held::Served,
        },
        // A create whose body omits every member it requires
        // (`smithy_query(operation="CreateIPSet")`: Name, Format, Location, Activate).
        Case {
            operation: "CreateIPSet (empty body)",
            method: "POST",
            suffix: "/ipset".to_string(),
            body: Some(json!({})),
            unheld: Unheld::DetectorRefused,
            held: Held::BodyRefused,
        },
        // The same create with a complete body: served for a held detector, refused on the
        // detector for one this endpoint does not hold.
        Case {
            operation: "CreateIPSet (complete body)",
            method: "POST",
            suffix: "/ipset".to_string(),
            body: Some(json!({
                "name": "detector-scope-suite",
                "format": "TXT",
                "location": "https://s3.amazonaws.com/example-bucket/ipset.txt",
                "activate": true,
            })),
            unheld: Unheld::DetectorRefused,
            held: Held::Served,
        },
        // A create of a different sub-resource family, likewise missing its required
        // members (`smithy_query(operation="CreateFilter")`: Name, FindingCriteria).
        Case {
            operation: "CreateFilter (empty body)",
            method: "POST",
            suffix: "/filter".to_string(),
            body: Some(json!({})),
            unheld: Unheld::DetectorRefused,
            held: Held::BodyRefused,
        },
        // And one off the member surface (`smithy_query(operation="CreateMembers")`:
        // AccountDetails), so the rule is not read off the Investigation surface alone.
        Case {
            operation: "CreateMembers (empty body)",
            method: "POST",
            suffix: "/member".to_string(),
            body: Some(json!({})),
            unheld: Unheld::DetectorRefused,
            held: Held::BodyRefused,
        },
    ]
}

/// Assert `body` is the refusal this service answers an unresolved `detectorId` with:
/// the class in `__type` AND in the modelled `type` member, the envelope shape in the
/// header, and the sentence the id's form calls for.
fn assert_refused_on_the_detector(case: &str, status: u16, body: &Value, expected: &str) {
    assert_eq!(
        (status, error_code(body).as_str()),
        (400, INVALID_INPUT),
        "case {case:?}: expected 400 {INVALID_INPUT} about the detector, got {status} {body:?}"
    );
    assert_eq!(
        body["type"].as_str(),
        Some(INVALID_INPUT),
        "case {case:?}: expected the modelled `type` member to carry the class, got {body:?}"
    );
    assert_eq!(
        error_shape(body),
        ENVELOPE,
        "case {case:?}: expected the refusal enveloped in {ENVELOPE}, got {body:?}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(expected),
        "case {case:?}: expected the detector sentence, got {body:?}"
    );
}

/// RULE: for every detector-scoped operation, a `detectorId` this account and Region do
/// not hold is refused on the detector — the `InvalidInputException` class in both
/// `__type` and `type` — rather than for a member the body omits, so the same call whose
/// body is incomplete gets the same answer as the one whose body is complete.
#[tokio::test]
async fn an_unheld_detector_decides_the_refusal_of_an_absent_member() {
    let router = new_router();
    // Well-formed ids nothing minted (the ownership failure, whatever their case), and a
    // value that could not be a detector id at all (the parameter failure).
    let unresolved: [(&str, &str); 4] = [
        (ABSENT_DETECTOR_ID, NOT_OWNED),
        ("0123456789abcdef0123456789abcdef", NOT_OWNED),
        ("DEADBEEFDEADBEEFDEADBEEFDEADBEEF", NOT_OWNED),
        ("not-a-detector-id", INVALID_VALUE),
    ];

    for case in cases() {
        for (detector_id, expected) in unresolved {
            let name = format!("{} with detectorId {detector_id:?}", case.operation);
            let (status, body) = call(
                &router,
                case.method,
                &path(detector_id, &case.suffix),
                case.body.clone(),
            )
            .await;
            match case.unheld {
                Unheld::DetectorRefused => {
                    assert_refused_on_the_detector(&name, status, &body, expected);
                }
                // The value the request supplied is refused on that value, so the answer
                // is the request boundary's own: the modelled error SHAPE in `__type`, and
                // the one sentence this service answers an unacceptable value with —
                // nothing about the detector.
                Unheld::ValueRefused => {
                    assert_eq!(
                        (status, error_code(&body).as_str()),
                        (400, ENVELOPE),
                        "case {name:?}: expected the value's own refusal, got {status} {body:?}"
                    );
                    assert_eq!(
                        body["message"].as_str(),
                        Some(INVALID_INPUT_PARAMETERS),
                        "case {name:?}: a supplied value the service will not take is refused \
                         on that value, got {body:?}"
                    );
                }
            }
        }
    }
}

/// RULE, the other half: the detector decides nothing a request naming a HELD detector
/// asks for — the body's own refusals, the operation's answers about its sub-resources and
/// its successes are all reached, so the stage decides the absent member's refusal and
/// nothing else.
#[tokio::test]
async fn a_held_detector_reaches_the_operations_own_answer() {
    let router = new_router();
    let detector_id = investigation_detector(&router).await;

    for case in cases() {
        let (status, body) = call(
            &router,
            case.method,
            &path(&detector_id, &case.suffix),
            case.body.clone(),
        )
        .await;
        let name = case.operation;
        match case.held {
            Held::Served => assert!(
                (200..300).contains(&status),
                "case {name:?}: expected the operation's own success for a held detector, got \
                 {status} {body:?}"
            ),
            Held::NotFound => assert_eq!(
                (status, error_code(&body).as_str()),
                (404, "ResourceNotFoundException"),
                "case {name:?}: expected the operation's own answer about the investigation, got \
                 {status} {body:?}"
            ),
            Held::BodyRefused => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, ENVELOPE),
                    "case {name:?}: expected the body's own refusal for a held detector, got \
                     {status} {body:?}"
                );
                assert!(
                    ![NOT_OWNED, INVALID_VALUE]
                        .contains(&body["message"].as_str().unwrap_or_default()),
                    "case {name:?}: a held detector must not be refused on the detector, got \
                     {body:?}"
                );
            }
        }
    }
}

/// RULE: the stage decides a refusal and writes nothing, so a refused call leaves the
/// account exactly as it was — the sub-resource its body asked for was never created, and
/// the detector it named still does not exist.
#[tokio::test]
async fn a_refused_call_writes_nothing() {
    let router = new_router();
    let detector_id = investigation_detector(&router).await;

    for case in cases() {
        let (status, _) = call(
            &router,
            case.method,
            &path(ABSENT_DETECTOR_ID, &case.suffix),
            case.body.clone(),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {:?}: expected the request refused, got {status}",
            case.operation
        );
    }

    // The account still holds exactly the one detector its create minted, and that
    // detector holds no IPSet: the complete `CreateIPSet` row above was refused on the
    // detector it named, so nothing of it landed anywhere.
    let (status, listed) = call(&router, "GET", "/detector", None).await;
    assert_eq!(
        (status, listed["detectorIds"].as_array().map(Vec::len)),
        (200, Some(1)),
        "case \"the detectors after the refusals\": expected only the created detector, got \
         {status} {listed:?}"
    );
    let (status, sets) = ip_sets(&router, &detector_id).await;
    assert_eq!(
        (status, sets.as_array().map(Vec::len)),
        (200, Some(0)),
        "case \"the IPSets after the refusals\": expected none, got {status} {sets:?}"
    );
}

/// The `ipSetIds` a listing reports for `detector_id`.
async fn ip_sets(router: &Router, detector_id: &str) -> (u16, Value) {
    let (status, body) = call(router, "GET", &path(detector_id, "/ipset"), None).await;
    (status, body["ipSetIds"].clone())
}
