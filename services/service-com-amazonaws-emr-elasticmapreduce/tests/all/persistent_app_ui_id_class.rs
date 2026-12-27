// SPDX-License-Identifier: CC0-1.0

//! Which refusal a persistent-application-UI or notebook-execution id gets, end to end over
//! the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the harness
//! `tests/all/job_flow_lifecycle.rs` owns, so these are the same bytes an SDK client sends.
//!
//! THE RULE. An input member that names a resource by an id Amazon EMR MINTED is judged
//! against the class those ids are drawn from — their characters as well as their width —
//! before any lookup, and the two outcomes are two different error CLASSES:
//!
//! 1. a value OUTSIDE that class names no resource the service could ever hold, and is
//!    refused as a bad REQUEST: HTTP 400 `ValidationException` stating the member as a
//!    validator member path spells it and the value as that member's refusals quote it —
//!    `<member> '<value>' is not valid.`;
//! 2. a value INSIDE it is an identifier, so it reaches the surface that resolves it, which
//!    answers in its own refusal class: the notebook-execution read and both
//!    persistent-application-UI reads answer their backend's own does-not-exist sentence
//!    under this service's modelled client error `InvalidRequestException` for an id OF the
//!    form that surface MINTS, while the presigned-URL read answers for the member the
//!    backend that serves it names such an id by (`ProfilerId is not valid.`) when the value
//!    is no id of that form at all. Either
//!    way the id is answered for before the request's other members are judged.
//!
//! The rows span what the rule generalises over: which member carries the id (the two
//! persistent-application-UI reads and the notebook-execution read), which characters put a
//! value outside the class (a control character, a tab the member's own `@pattern` admits, a
//! character outside the Basic Multilingual Plane), the width each side of the widest id its
//! surface serves and of the width it mints, and the members a request carries BESIDE the id
//! (the interface type, the application selector) at and past their own modelled bounds.

use serde_json::{json, Value};

use crate::input_refusals::error_message;
use crate::job_flow_lifecycle::{assert_refused, kept_alive_request, Emr};
use crate::refusal_messages::wrapped_request_id;

/// The request-validation envelope's `__type`: the layer that answers for a value no id of
/// the member it came in on could be.
const REQUEST_VALIDATION: &str = "ValidationException";

/// The client error Amazon EMR funnels its own resource refusals through.
const SERVICE_ERROR: &str = "InvalidRequestException";

/// The widest value the persistent-application-UI surface serves for the id it resolves:
/// RECORDED, and narrower than that member's modelled `@length` of 256.
const LONGEST_PERSISTENT_APP_UI_ID: usize = 130;

/// The width of an id the persistent-application-UI surface MINTS: its prefix and a body of
/// thirteen uppercase base-36 digits, which is what `CreatePersistentAppUI` hands back.
const MINTED_PERSISTENT_APP_UI_ID_WIDTH: usize = 15;

/// The `@length` maximum `XmlStringMaxLen256` declares, which the application selector
/// targets (`smithy_query(query="operation", operation="GetPersistentAppUIPresignedURL")`).
const XML_STRING_MAX_LEN_256: usize = 256;

/// Every `PersistentAppUIType` the model declares
/// (`smithy_query(query="shape", shape="PersistentAppUIType")`).
const PERSISTENT_APP_UI_TYPES: [&str; 3] = ["SHS", "TEZ", "YTS"];

/// The characters that put a value outside the class a minted id is drawn from: two control
/// characters the member's own `@pattern` also excludes, the TAB that pattern ADMITS, and a
/// character outside the Basic Multilingual Plane.
const OUTSIDE_THE_CLASS: [char; 5] = ['\u{7}', '\u{2}', '\t', '\u{ffff}', ' '];

/// `prefix` padded with the characters an EMR-minted id is drawn from until the whole value
/// is `characters` long.
fn id_of_length(prefix: &str, characters: usize) -> String {
    format!(
        "{prefix}{}",
        "Z".repeat(characters.saturating_sub(prefix.chars().count()))
    )
}

/// RULE 1 on each read that resolves such an id: a character outside the class refuses the
/// request, naming the member and quoting the value — the persistent-application-UI surface
/// under the cluster prefix it judges such an id as, every other member as the request sent
/// it.
#[tokio::test]
async fn an_id_carrying_a_character_outside_the_class_is_refused_naming_its_member() {
    let emr = Emr::new();

    for outside in OUTSIDE_THE_CLASS {
        // (the operation, the member, the member path, the id sent, the value quoted back)
        let rows: Vec<(&str, &str, &str, String, String)> = vec![
            (
                "DescribeNotebookExecution",
                "NotebookExecutionId",
                "notebookExecutionId",
                format!("ex-5NHW8Q{outside}Z3TRMB"),
                format!("ex-5NHW8Q{outside}Z3TRMB"),
            ),
            (
                "DescribePersistentAppUI",
                "PersistentAppUIId",
                "persistentAppUIId",
                format!("p-5NHW8Q{outside}Z3TRMB"),
                format!("j-5NHW8Q{outside}Z3TRMB"),
            ),
            (
                "GetPersistentAppUIPresignedURL",
                "PersistentAppUIId",
                "persistentAppUIId",
                format!("p-5NHW8Q{outside}Z3TRMB"),
                format!("j-5NHW8Q{outside}Z3TRMB"),
            ),
        ];

        for (operation, member, path, sent, quoted) in rows {
            let case = format!("{operation} with {outside:?} in its {member}");
            let (status, payload) = emr.call(operation, json!({ member: &sent })).await;
            assert_refused(&case, status, &payload, REQUEST_VALIDATION);
            assert_eq!(
                error_message(&payload),
                format!("{path} '{quoted}' is not valid."),
                "case {case:?}: expected the member-named refusal, got {payload}"
            );
        }
    }
}

/// RULE 1 and RULE 2 at the boundary between them: a persistent-application-UI id of admitted
/// characters reaches the SURFACE up to the widest value that surface serves, and is refused by
/// the shared class as an id that is not valid past it — on both reads of that resource, each
/// answering a value that reached it in its own refusal class.
#[tokio::test]
async fn a_persistent_app_ui_id_reaches_the_lookup_up_to_the_width_its_surface_serves() {
    let emr = Emr::new();

    for operation in ["DescribePersistentAppUI", "GetPersistentAppUIPresignedURL"] {
        // The widths span the surface's own: the prefix alone, the width this surface MINTS at,
        // one character wider than that, and the widest value the shared class admits.
        for width in [2, 15, 16, LONGEST_PERSISTENT_APP_UI_ID] {
            let id = id_of_length("p-", width);
            let case = format!("{operation} with a {width}-character id no account minted");
            let mut request = json!({ "PersistentAppUIId": &id });
            if operation == "GetPersistentAppUIPresignedURL" {
                request["PersistentAppUIType"] = json!("SHS");
            }
            let (status, payload) = emr.call(operation, request).await;
            let said = error_message(&payload);
            // The presigned-URL read judges the id on the FORM this surface mints BEFORE it
            // resolves it, so a value carrying no body at all names no profiler; an id OF that
            // form, at every width the class admits, reaches the lookup on both reads and is
            // answered for the user interface the account holds none of.
            if operation == "GetPersistentAppUIPresignedURL" && width == "p-".len() {
                assert_refused(&case, status, &payload, REQUEST_VALIDATION);
                assert_eq!(
                    said, "ProfilerId is not valid.",
                    "case {case:?}: expected the member-named refusal, got {payload}"
                );
                continue;
            }
            assert_refused(&case, status, &payload, SERVICE_ERROR);
            assert!(
                said.starts_with(&format!("PersistentAppUI with ID '{id}' does not exist")),
                "case {case:?}: expected the backend's does-not-exist refusal, got {said:?}"
            );
            assert!(
                said.contains("Service: EMRProfilers")
                    && said.contains("Error Code: InvalidRequestException")
                    && said.ends_with("; Proxy: null)"),
                "case {case:?}: expected the backend's own detail, got {said:?}"
            );
        }

        for width in [
            LONGEST_PERSISTENT_APP_UI_ID + 1,
            XML_STRING_MAX_LEN_256,
            XML_STRING_MAX_LEN_256 + 1,
        ] {
            let id = id_of_length("p-", width);
            let case = format!("{operation} with a {width}-character id");
            let mut request = json!({ "PersistentAppUIId": &id });
            if operation == "GetPersistentAppUIPresignedURL" {
                request["PersistentAppUIType"] = json!("SHS");
            }
            let (status, payload) = emr.call(operation, request).await;
            assert_refused(&case, status, &payload, REQUEST_VALIDATION);
            let quoted = format!("j-{}", &id["p-".len()..]);
            assert_eq!(
                error_message(&payload),
                format!("persistentAppUIId '{quoted}' is not valid."),
                "case {case:?}: expected the member-named refusal, got {payload}"
            );
        }
    }
}

/// RULE 2 on the members a presigned-URL read carries BESIDE the id: a member the request
/// itself got wrong is answered for before the id is resolved — an absent or out-of-set
/// `PersistentAppUIType` names no interface whatever the account holds — while every member
/// the request got RIGHT leaves the id's own refusal in place: each modelled interface type, an
/// application selector at its modelled maximum, past it, and carrying a character its
/// `@pattern` does not admit.
#[tokio::test]
async fn the_presigned_url_read_resolves_its_id_before_the_members_beside_it() {
    let emr = Emr::new();
    let id = id_of_length("p-", MINTED_PERSISTENT_APP_UI_ID_WIDTH);

    let mut requests: Vec<(String, Value)> = Vec::new();
    for ui_type in PERSISTENT_APP_UI_TYPES {
        requests.push((
            format!("the unknown id with the type {ui_type}"),
            json!({ "PersistentAppUIId": &id, "PersistentAppUIType": ui_type }),
        ));
    }
    for (what, application) in [
        (
            "an application at its modelled maximum",
            "a".repeat(XML_STRING_MAX_LEN_256),
        ),
        (
            "an application past its modelled maximum",
            "a".repeat(XML_STRING_MAX_LEN_256 + 1),
        ),
        (
            "an application carrying a control character",
            "application_1700000000000_0001\u{7}".to_string(),
        ),
    ] {
        requests.push((
            format!("the unknown id with {what}"),
            json!({
                "PersistentAppUIId": &id,
                "PersistentAppUIType": "SHS",
                "ApplicationId": application,
            }),
        ));
    }

    // Every member of the request being right leaves the ID as the only thing that did not
    // resolve, and an id of the minted form the account holds no interface under is a user
    // interface that does not exist — the backend's own sentence, under the modelled client
    // error, whatever the members beside the id carry.
    for (case, request) in &requests {
        let (status, payload) = emr
            .call("GetPersistentAppUIPresignedURL", request.clone())
            .await;
        assert_refused(case, status, &payload, SERVICE_ERROR);
        let said = error_message(&payload);
        assert!(
            said.starts_with(&format!("PersistentAppUI with ID '{id}' does not exist")),
            "case {case:?}: expected the backend's does-not-exist refusal, got {said:?}"
        );
    }

    // The other side of that boundary: an id that is no id of the minted form at all is
    // answered for the VALUE rather than for the interface, whatever the members beside it
    // carry.
    for malformed in ["p-", "p-lowercase00000"] {
        let case = format!("the malformed id {malformed:?}");
        let (status, payload) = emr
            .call(
                "GetPersistentAppUIPresignedURL",
                json!({ "PersistentAppUIId": malformed, "PersistentAppUIType": "SHS" }),
            )
            .await;
        assert_refused(&case, status, &payload, REQUEST_VALIDATION);
        assert_eq!(
            error_message(&payload),
            "ProfilerId is not valid.",
            "case {case:?}: expected the id's own refusal, got {payload}"
        );
    }

    // The other side of that boundary: a TYPE outside the modelled value set, and a request
    // naming no type at all, are refused for the member they came in on — before the id is
    // resolved, because no value of that member names an interface this call could open.
    for outside in ["SPARK", "shs"] {
        let case = format!("the unknown id with the type {outside:?}");
        let (status, payload) = emr
            .call(
                "GetPersistentAppUIPresignedURL",
                json!({ "PersistentAppUIId": &id, "PersistentAppUIType": outside }),
            )
            .await;
        assert_refused(&case, status, &payload, REQUEST_VALIDATION);
        assert_eq!(
            error_message(&payload),
            "PersistentAppUIType is not valid.",
            "case {case:?}: expected the type's own refusal, got {payload}"
        );
    }
    let case = "the unknown id with no type at all";
    let (status, payload) = emr
        .call(
            "GetPersistentAppUIPresignedURL",
            json!({ "PersistentAppUIId": &id }),
        )
        .await;
    assert_refused(case, status, &payload, REQUEST_VALIDATION);
    assert_eq!(
        error_message(&payload),
        "PersistentAppUIType is not valid.",
        "case {case:?}: expected the type's own refusal, got {payload}"
    );
}

/// RULE 2 stated on the FORM alone, on both reads of the resource: what decides which refusal
/// class a persistent-application-UI id draws is the prefix it carries and the characters of
/// its body — NOT how wide that body is. An id of the minted form the account holds no
/// interface under is a user interface that does not exist, which both reads answer with the
/// backend's own sentence under the modelled client error; a value whose body is of other
/// characters is no id that surface could have minted, which the presigned-URL read answers
/// for the member the backend names such an id by.
///
/// The rows span the widths each side of the one this surface MINTS at — one digit, the minted
/// width, one wider, and the widest the shared class admits — and the characters a body is
/// drawn from (all digits, all letters, mixed), against the bodies that put a value outside
/// that form: a lowercase letter, the punctuation a prefixed token joins with, and no body at
/// all.
#[tokio::test]
async fn the_form_of_a_persistent_app_ui_id_decides_its_refusal_class_at_every_width() {
    let emr = Emr::new();

    // (what the body shows, the body itself) — the id is this surface's prefix and that body.
    let widest_body = "Z".repeat(LONGEST_PERSISTENT_APP_UI_ID - "p-".len());
    let of_the_minted_form: Vec<(&str, &str)> = vec![
        ("a single digit", "0"),
        ("the width this surface mints at", "A1B2C3D4E5F6G"),
        ("one character wider than minted", "A1B2C3D4E5F6G7"),
        ("digits alone", "0000000000000"),
        ("letters alone", "ABCDEFGHIJKLM"),
        ("the widest the shared class admits", &widest_body),
    ];

    for (what, body) in of_the_minted_form {
        let id = format!("p-{body}");
        for operation in ["DescribePersistentAppUI", "GetPersistentAppUIPresignedURL"] {
            let case = format!("{operation} with an id of {what}");
            let mut request = json!({ "PersistentAppUIId": &id });
            if operation == "GetPersistentAppUIPresignedURL" {
                request["PersistentAppUIType"] = json!("SHS");
            }
            let (status, payload) = emr.call(operation, request).await;
            assert_refused(&case, status, &payload, SERVICE_ERROR);
            let said = error_message(&payload);
            assert!(
                said.starts_with(&format!("PersistentAppUI with ID '{id}' does not exist")),
                "case {case:?}: expected the backend's does-not-exist refusal, got {said:?}"
            );
            assert!(
                said.contains("Service: EMRProfilers")
                    && said.contains("Error Code: InvalidRequestException")
                    && said.ends_with("; Proxy: null)"),
                "case {case:?}: expected the backend's own detail, got {said:?}"
            );
        }
    }

    // The other side of the form: a body of other characters names no profiler at all, which
    // the presigned-URL read answers for ahead of the lookup, at any width.
    for (what, body) in [
        ("a lowercase letter", "a1b2c3d4e5f6g"),
        ("the punctuation a prefixed token joins with", "A1B2-C3D4_E5"),
        ("no body at all", ""),
    ] {
        let id = format!("p-{body}");
        let case = format!("GetPersistentAppUIPresignedURL with an id carrying {what}");
        let (status, payload) = emr
            .call(
                "GetPersistentAppUIPresignedURL",
                json!({ "PersistentAppUIId": &id, "PersistentAppUIType": "SHS" }),
            )
            .await;
        assert_refused(&case, status, &payload, REQUEST_VALIDATION);
        assert_eq!(
            error_message(&payload),
            "ProfilerId is not valid.",
            "case {case:?}: expected the id's own refusal, got {payload}"
        );
    }
}

/// RULE 1 and RULE 2 told apart on ONE id, against a user interface this account really holds:
/// a member the REQUEST itself got wrong is answered for before the id is resolved, so the
/// presigned-URL read refuses an id it never looked up in the request-validation class, with
/// the sentence naming that member and NOTHING of the request or of the backend's own
/// parenthesised detail in it, while the describe beside it — whose request carries no such
/// member — resolves the SAME id and answers the backend's does-not-exist refusal under the
/// modelled client error. The two reads therefore answer one id with two different error
/// CODES, which is how a client tells a validation refusal from a resource that is not there.
///
/// The rows span the ways a caller arrives at an id of the minted form this account holds no
/// interface under — the held id's prefix padded to its own width, its last digit changed, a
/// wider body, and a body of letters alone — and, for the member the request got wrong, both
/// the absent interface type and one outside the declared value set. The half that is NOT a
/// refusal is asserted too: the held id is served by both reads, so neither sentence above
/// comes from a blanket refusal of the operation.
#[tokio::test]
async fn the_two_persistent_app_ui_reads_answer_one_unknown_id_in_their_own_error_classes() {
    let emr = Emr::new();
    let live = emr
        .ok("RunJobFlow", kept_alive_request("ui-refusal-classes"))
        .await;
    let target = live["ClusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("RunJobFlow must answer a ClusterArn, got {live}"))
        .to_string();
    let created = emr
        .ok(
            "CreatePersistentAppUI",
            json!({ "TargetResourceArn": &target, "ProfilerType": "SHS" }),
        )
        .await;
    let held = created["PersistentAppUIId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreatePersistentAppUI must answer an id, got {created}"))
        .to_string();
    let body = held
        .strip_prefix("p-")
        .unwrap_or_else(|| panic!("the minted id {held:?} carries this surface's prefix"));

    // Ids of the minted form that this account holds no interface under, each derived from the
    // one it DOES hold rather than written out, so the rows stay ids of that form.
    let last_digit_changed = {
        let mut digits: Vec<char> = body.chars().collect();
        let last = digits.len() - 1;
        digits[last] = if digits[last] == '0' { '1' } else { '0' };
        format!("p-{}", digits.into_iter().collect::<String>())
    };
    let unknown_ids: Vec<(&str, String)> = vec![
        ("the held id's width padded with zeros", format!("p-{}", "0".repeat(body.len()))),
        ("the held id with its last digit changed", last_digit_changed),
        ("a body one character wider than minted", format!("p-{body}7")),
        ("a body of letters alone", format!("p-{}", "A".repeat(body.len()))),
    ];

    for (what, unknown) in &unknown_ids {
        assert_ne!(
            unknown, &held,
            "case {what:?}: the row must be an id this account holds no interface under"
        );

        // The presigned-URL read: the member the request got wrong is answered for ahead of the
        // lookup, so the id is never resolved and the sentence is the member's alone.
        for (how, request) in [
            (
                "no interface type at all",
                json!({ "PersistentAppUIId": unknown }),
            ),
            (
                "an interface type outside the declared value set",
                json!({ "PersistentAppUIId": unknown, "PersistentAppUIType": "SPARKUI" }),
            ),
        ] {
            let case = format!("GetPersistentAppUIPresignedURL on {what} with {how}");
            let (status, payload) = emr
                .call("GetPersistentAppUIPresignedURL", request)
                .await;
            assert_refused(&case, status, &payload, REQUEST_VALIDATION);
            let said = error_message(&payload);
            assert_eq!(
                said, "PersistentAppUIType is not valid.",
                "case {case:?}: expected the member's own sentence, got {payload}"
            );
            assert!(
                !said.contains(unknown.as_str()) && !said.contains("Service:"),
                "case {case:?}: the sentence states fixed text alone, got {said:?}"
            );
        }

        // The describe beside it carries no such member, so the SAME id IS resolved — and the
        // interface the account holds none of is what the refusal reports, under the modelled
        // client error rather than the request-validation one.
        let case = format!("DescribePersistentAppUI on {what}");
        let (status, payload) = emr
            .call(
                "DescribePersistentAppUI",
                json!({ "PersistentAppUIId": unknown }),
            )
            .await;
        assert_refused(&case, status, &payload, SERVICE_ERROR);
        assert!(
            error_message(&payload)
                .starts_with(&format!("PersistentAppUI with ID '{unknown}' does not exist")),
            "case {case:?}: expected the backend's does-not-exist refusal, got {payload}"
        );
    }

    // The id this account DOES hold is served by both reads, so the refusals above are about
    // the values sent and not about the operations.
    let described = emr
        .ok(
            "DescribePersistentAppUI",
            json!({ "PersistentAppUIId": &held }),
        )
        .await;
    assert_eq!(
        described["PersistentAppUI"]["PersistentAppUIId"].as_str(),
        Some(held.as_str()),
        "the held id must read back as itself, got {described}"
    );
    let answered = emr
        .ok(
            "GetPersistentAppUIPresignedURL",
            json!({ "PersistentAppUIId": &held, "PersistentAppUIType": "SHS" }),
        )
        .await;
    assert!(
        answered["PresignedURLReady"].as_bool().is_some(),
        "the held id must be answered for its readiness rather than refused, got {answered}"
    );
}

/// The whole sentence the backend that serves this surface refuses an id it resolves no user
/// interface for with: the statement that names the id, followed by that backend's own service
/// detail — its name, the wire fields of the error it raised, and the request id of the
/// RESPONSE carrying it.
fn does_not_exist(id: &str, request_id: &str) -> String {
    format!(
        "PersistentAppUI with ID '{id}' does not exist (Service: EMRProfilers; Status Code: \
         400; Error Code: InvalidRequestException; Request ID: {request_id}; Proxy: null)"
    )
}

/// What the presigned-URL read must answer one row with.
enum Refusal {
    /// The WHOLE sentence, which carries nothing of the call in it.
    Stated(String),
    /// The backend's does-not-exist sentence for this id, whose request id is the one that
    /// response reports and so is read off the answer ([`does_not_exist`]).
    DoesNotExist(String),
}

/// One row: what it shows, the request it sends, and the refusal class and sentence it must be
/// answered with.
struct Case {
    what: String,
    request: Value,
    code: &'static str,
    refusal: Refusal,
}

/// A row refused with a sentence that is fixed text alone.
fn stated(what: String, request: Value, code: &'static str, sentence: &str) -> Case {
    Case {
        what,
        request,
        code,
        refusal: Refusal::Stated(sentence.to_string()),
    }
}

/// THE RULE, pinned on the WHOLE sentence of each class: a presigned-URL read is refused for
/// the first thing the request got wrong, and the three things it can get wrong are three
/// different refusal CLASSES, each stated in its own words:
///
/// 1. a member the REQUEST itself got wrong — an interface type the model does not declare, or
///    none at all — names no interface whatever the account holds, and is refused ahead of the
///    id in the request-validation class with that member's own fixed sentence;
/// 2. a value outside the class of ids this service MINTS — wider than the widest id it serves,
///    or carrying a character no minted id is drawn from — names no resource it could ever
///    hold, and is refused in the same class, naming the member as a validator member path
///    spells it and quoting the value under the prefix this surface judges such an id as;
/// 3. a value of that class the account holds no interface under is a resource that does not
///    exist, which the backend serving this surface answers under the operation's own modelled
///    client error: its does-not-exist sentence naming the id the request sent, inside its own
///    service detail, whose request id is this response's — freshly minted per call, so no two
///    refusals are named by one id.
///
/// The rows span what the rule generalises over: which half of the request is wrong (the
/// interface type, the id's characters, the id's width, the id's form), the width each side of
/// the widest id the surface serves and of the width it mints, the characters that put a value
/// outside the minted class, each declared interface type, and the application selector at its
/// modelled maximum, past it, and carrying a character its `@pattern` does not admit.
#[tokio::test]
async fn the_presigned_url_read_states_each_of_its_three_refusals_whole() {
    let emr = Emr::new();
    let minted_width = id_of_length("p-", MINTED_PERSISTENT_APP_UI_ID_WIDTH);

    let mut rows: Vec<Case> = Vec::new();

    // 1. The member the request itself got wrong, answered for ahead of the id.
    rows.push(stated(
        "no interface type at all".to_string(),
        json!({ "PersistentAppUIId": &minted_width }),
        REQUEST_VALIDATION,
        "PersistentAppUIType is not valid.",
    ));
    for outside in ["SPARK", "shs", "SHS "] {
        rows.push(stated(
            format!("the interface type {outside:?}, which the model does not declare"),
            json!({ "PersistentAppUIId": &minted_width, "PersistentAppUIType": outside }),
            REQUEST_VALIDATION,
            "PersistentAppUIType is not valid.",
        ));
    }

    // 2a. A value outside the minted class by its WIDTH: one character past the widest id this
    // surface serves, and the modelled `@length` maximum and one past it.
    for width in [
        LONGEST_PERSISTENT_APP_UI_ID + 1,
        XML_STRING_MAX_LEN_256,
        XML_STRING_MAX_LEN_256 + 1,
    ] {
        let id = id_of_length("p-", width);
        let quoted = format!("j-{}", &id["p-".len()..]);
        rows.push(stated(
            format!("a {width}-character id"),
            json!({ "PersistentAppUIId": &id, "PersistentAppUIType": "SHS" }),
            REQUEST_VALIDATION,
            &format!("persistentAppUIId '{quoted}' is not valid."),
        ));
    }
    // 2b. And by its CHARACTERS, each appended to an id of the width this surface mints.
    for outside in OUTSIDE_THE_CLASS {
        let id = format!("{minted_width}{outside}");
        let quoted = format!("j-{}", &id["p-".len()..]);
        rows.push(stated(
            format!("a minted-width id carrying {outside:?}"),
            json!({ "PersistentAppUIId": &id, "PersistentAppUIType": "SHS" }),
            REQUEST_VALIDATION,
            &format!("persistentAppUIId '{quoted}' is not valid."),
        ));
    }
    // 2c. And by its FORM: a value of admitted characters and width that is no id this surface
    // could have minted, which the backend names by the profiler such an id identifies.
    for malformed in ["p-", "p-z1y2x3w4v5u6t", "x-Z1Y2X3W4V5U6T", "P-Z1Y2X3W4V5U6T"] {
        rows.push(stated(
            format!("the id {malformed:?}, which is no id of the minted form"),
            json!({ "PersistentAppUIId": malformed, "PersistentAppUIType": "SHS" }),
            REQUEST_VALIDATION,
            "ProfilerId is not valid.",
        ));
    }

    // 3. An id OF that class the account holds no interface under, at every width the class
    // admits and under every declared interface type.
    for width in [3, MINTED_PERSISTENT_APP_UI_ID_WIDTH, 16, LONGEST_PERSISTENT_APP_UI_ID] {
        let id = id_of_length("p-", width);
        rows.push(Case {
            what: format!("a {width}-character id no account minted"),
            request: json!({ "PersistentAppUIId": &id, "PersistentAppUIType": "SHS" }),
            code: SERVICE_ERROR,
            refusal: Refusal::DoesNotExist(id),
        });
    }
    for ui_type in PERSISTENT_APP_UI_TYPES {
        rows.push(Case {
            what: format!("an unknown id under the interface type {ui_type}"),
            request: json!({ "PersistentAppUIId": &minted_width, "PersistentAppUIType": ui_type }),
            code: SERVICE_ERROR,
            refusal: Refusal::DoesNotExist(minted_width.clone()),
        });
    }
    // The lookup precedes every member the request carries beside the id, so an application
    // selector at its modelled maximum, past it, or carrying a character its `@pattern` does
    // not admit leaves that refusal exactly where it is.
    for (what, application) in [
        (
            "an application selector at its modelled maximum",
            "a".repeat(XML_STRING_MAX_LEN_256),
        ),
        (
            "an application selector past its modelled maximum",
            "a".repeat(XML_STRING_MAX_LEN_256 + 1),
        ),
        (
            "an application selector carrying a control character",
            "application_1700000000000_0001\u{2}".to_string(),
        ),
    ] {
        rows.push(Case {
            what: format!("an unknown id with {what}"),
            request: json!({
                "PersistentAppUIId": &minted_width,
                "PersistentAppUIType": "SHS",
                "ApplicationId": application,
            }),
            code: SERVICE_ERROR,
            refusal: Refusal::DoesNotExist(minted_width.clone()),
        });
    }

    let mut stated_request_ids: Vec<String> = Vec::new();
    for Case {
        what,
        request,
        code,
        refusal,
    } in rows
    {
        let case = format!("GetPersistentAppUIPresignedURL with {what}");
        let (status, payload) = emr.call("GetPersistentAppUIPresignedURL", request).await;
        assert_refused(&case, status, &payload, code);
        let said = error_message(&payload);
        match refusal {
            Refusal::Stated(sentence) => assert_eq!(
                said, sentence,
                "case {case:?}: expected the refusal to state {sentence:?}, got {payload}"
            ),
            Refusal::DoesNotExist(id) => {
                let request_id = wrapped_request_id(&case, &said);
                assert_eq!(
                    said,
                    does_not_exist(&id, &request_id),
                    "case {case:?}: expected the backend's does-not-exist refusal, got {payload}"
                );
                assert!(
                    !stated_request_ids.contains(&request_id),
                    "case {case:?}: each refusal is named by its own request, got the \
                     already-stated {request_id:?}"
                );
                stated_request_ids.push(request_id);
            }
        }
    }
}
