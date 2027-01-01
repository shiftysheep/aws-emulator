// SPDX-License-Identifier: CC0-1.0

//! In what ORDER a definition's problems are reported, and what an object the language
//! does not recognise says about the states it holds. Driven end to end over this
//! service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production router, so what
//! is asserted is what a signed SDK request observes.
//!
//! The two rules under test, each over a table whose rows differ along what the rule
//! generalises over rather than along the one definition that exposed it:
//!
//! 1. a definition is judged in two passes — what each NODE of the document declares (the
//!    members an object carries and the values they hold, reported as a defect of the
//!    language's schema) and then what the states a machine declares FORM (the graph its
//!    transitions make, reported as a transition target that resolves to nothing or a
//!    workflow that cannot stop) — and everything the first pass found is reported before
//!    anything the second found, whichever member of the document each sits at. Within one
//!    pass the order stays the submitted document's, which is what
//!    `definition_report_order_and_published_bounds` pins.
//!
//! 2. an object carrying a field the language does not declare THERE is reported for that
//!    field, and what the object HOLDS is not judged: the fields an object carries are
//!    what say what the object is, so the state list held by an object the language does
//!    not recognise describes the states of nothing. Each row is paired with the same
//!    definition carrying no such field, which is what shows the suppression is the
//!    undeclared field's doing and not a general silence.
//!
//! `maxResults` is read beside them, because the two rules decide WHAT a definition
//! carries and `truncated` reports whether all of it was returned.
//!
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    MISSING_END_STATE, MISSING_TRANSITION_TARGET, SCHEMA_VALIDATION_FAILED,
};
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    INVALID_STATE_MACHINE_DEFINITION, VALIDATION_RESULT_FAIL,
};

use crate::definition_validation::{diagnostics, members, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// One diagnostic as the tables below state it: the code it is reported under and where
/// it sits in the submitted document — `None` for one about the workflow as a whole,
/// which sits at no position in it.
type Located = (&'static str, Option<&'static str>);

/// One row of the ordering table: the case, the definition as submitted, and the
/// diagnostics it earns, in order.
type OrderRow = (&'static str, &'static str, Vec<Located>);

/// One row of the undeclared-field table: the case, the object carrying a field the
/// language does not declare and what that earns, then the same object without that
/// field and what THAT earns.
type PairedRow = (
    &'static str,
    &'static str,
    Vec<Located>,
    &'static str,
    Vec<Located>,
);

/// A definition carrying an undeclared field at the state machine object, beside a state
/// whose `Type` names no state type and a transition that resolves to nothing.
const UNDECLARED_MACHINE_FIELD: &str =
    r#"{"Unknown":1,"StartAt":"A","States":{"A":{"Type":"Pass","Next":"Gone"},"C":{"Type":"Bogus"}}}"#;

/// The same definition with the undeclared field removed and nothing else changed.
const DECLARED_MACHINE_FIELDS: &str =
    r#"{"StartAt":"A","States":{"A":{"Type":"Pass","Next":"Gone"},"C":{"Type":"Bogus"}}}"#;

/// What `ValidateStateMachineDefinition` reports for `definition`, as the pairs
/// `(code, location)` of the diagnostics it reports, in the order it reports them.
async fn reported(
    emulator: &Emulator,
    case: &str,
    definition: &str,
) -> Vec<(String, Option<String>)> {
    let body = validate(emulator, case, &json!({ "definition": definition })).await;
    diagnostics(&body)
        .iter()
        .map(|diagnostic| {
            (
                diagnostic
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or("<absent>")
                    .to_string(),
                diagnostic
                    .get("location")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            )
        })
        .collect()
}

/// The table's own rows as the reader answers them.
fn wanted(rows: &[Located]) -> Vec<(String, Option<String>)> {
    rows.iter()
        .map(|(code, location)| ((*code).to_string(), location.map(str::to_string)))
        .collect()
}

// ---------------------------------------------------------------------------
// Rule 1: what the document's nodes earn is reported before what its graph earns
// ---------------------------------------------------------------------------

/// Every problem read off the document's own nodes is reported before every problem read
/// off the transition graph the states form, whichever member of the definition each of
/// them sits at.
///
/// The rows differ along which pass each problem belongs to (a state type the language
/// does not define, a field a type does not declare, a transition naming no state, a
/// workflow that cannot stop), along the ORDER the document writes the states the
/// problems sit at (each pair of rows is one definition with its two states written the
/// other way round), along how many problems of each pass there are, and along the LEVEL
/// the problem sits at (the definition's own states, and the states of a machine nested
/// in one of them).
#[tokio::test]
async fn the_documents_own_problems_are_reported_before_the_graphs() {
    let emulator = Emulator::new();

    // (case, the definition AS SUBMITTED, the diagnostics it earns, in order)
    let rows: Vec<OrderRow> = vec![
        (
            "a state type the language does not define, written after a dangling transition",
            DECLARED_MACHINE_FIELDS,
            vec![
                (SCHEMA_VALIDATION_FAILED, Some("/States/C/Type")),
                (MISSING_TRANSITION_TARGET, Some("/States/A/Next")),
                (MISSING_TRANSITION_TARGET, Some("/States/C")),
                (MISSING_END_STATE, None),
            ],
        ),
        (
            // The same two states the other way round: the document decides the order
            // WITHIN a pass, so the state type keeps the first place and the graph's own
            // findings keep theirs.
            "the same two states written the other way round",
            r#"{"StartAt":"A","States":{"C":{"Type":"Bogus"},"A":{"Type":"Pass","Next":"Gone"}}}"#,
            vec![
                (SCHEMA_VALIDATION_FAILED, Some("/States/C/Type")),
                (MISSING_TRANSITION_TARGET, Some("/States/A/Next")),
                (MISSING_TRANSITION_TARGET, Some("/States/C")),
                (MISSING_END_STATE, None),
            ],
        ),
        (
            "two problems of the document's own nodes, in the order it writes the states",
            r#"{"StartAt":"A","States":{"A":{"Type":"Pass","Bogus":1,"End":true},"B":{"Type":"Nope"}}}"#,
            vec![
                (SCHEMA_VALIDATION_FAILED, Some("/States/A")),
                (SCHEMA_VALIDATION_FAILED, Some("/States/B/Type")),
                (MISSING_TRANSITION_TARGET, Some("/States/B")),
            ],
        ),
        (
            "the same two states written the other way round",
            r#"{"StartAt":"A","States":{"B":{"Type":"Nope"},"A":{"Type":"Pass","Bogus":1,"End":true}}}"#,
            vec![
                (SCHEMA_VALIDATION_FAILED, Some("/States/B/Type")),
                (SCHEMA_VALIDATION_FAILED, Some("/States/A")),
                (MISSING_TRANSITION_TARGET, Some("/States/B")),
            ],
        ),
        (
            // The pass a problem belongs to is not a property of the machine it was found
            // in: a field a state of a NESTED machine may not carry is the document's own
            // problem, and the enclosing machine's dangling transition is the graph's.
            "a nested machine's field problem beside the enclosing machine's graph problem",
            r#"{"StartAt":"M","States":{"M":{"Type":"Map","ItemProcessor":{"StartAt":"I","States":{"I":{"Type":"Pass","Bogus":1,"End":true}}},"Next":"Gone"}}}"#,
            vec![
                (
                    SCHEMA_VALIDATION_FAILED,
                    Some("/States/M/ItemProcessor/States/I"),
                ),
                (MISSING_TRANSITION_TARGET, Some("/States/M/Next")),
                (MISSING_END_STATE, None),
            ],
        ),
        (
            "a definition whose every problem belongs to the graph",
            r#"{"StartAt":"A","States":{"A":{"Type":"Pass","Next":"Gone"}}}"#,
            vec![
                (MISSING_TRANSITION_TARGET, Some("/States/A/Next")),
                (MISSING_END_STATE, None),
            ],
        ),
    ];

    for (case, definition, expected) in rows {
        let found = reported(&emulator, case, definition).await;
        let expected = wanted(&expected);
        assert_eq!(
            found, expected,
            "case {case:?}: expected the diagnostics {expected:?}, got {found:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 2: an object the language does not recognise holds nothing it judges
// ---------------------------------------------------------------------------

/// An object carrying a field the language does not declare there is reported for that
/// field alone, and the states it declares are not judged; the same object without that
/// field has every one of its states judged.
///
/// The rows differ along WHERE the object sits (the definition itself, a `Map` state's
/// `ItemProcessor`, a `Parallel` state's branch), along what the states it holds carry (a
/// state type the language does not define, a field the type does not declare, a
/// transition naming no state, no terminal state at all) and along how many undeclared
/// fields the object carries.
#[tokio::test]
async fn an_object_the_language_does_not_recognise_holds_no_states_it_judges() {
    let emulator = Emulator::new();

    // (case, the object WITH the undeclared field, what it earns, the same object
    // WITHOUT it, what that earns)
    let rows: Vec<PairedRow> = vec![
        (
            "the definition itself",
            UNDECLARED_MACHINE_FIELD,
            vec![(SCHEMA_VALIDATION_FAILED, Some("/"))],
            DECLARED_MACHINE_FIELDS,
            vec![
                (SCHEMA_VALIDATION_FAILED, Some("/States/C/Type")),
                (MISSING_TRANSITION_TARGET, Some("/States/A/Next")),
                (MISSING_TRANSITION_TARGET, Some("/States/C")),
                (MISSING_END_STATE, None),
            ],
        ),
        (
            "a Map state's processor",
            r#"{"StartAt":"M","States":{"M":{"Type":"Map","ItemProcessor":{"Nope":true,"StartAt":"I","States":{"I":{"Type":"Pass","Bogus":1,"End":true}}},"Next":"Gone"}}}"#,
            vec![
                (SCHEMA_VALIDATION_FAILED, Some("/States/M/ItemProcessor")),
                (MISSING_TRANSITION_TARGET, Some("/States/M/Next")),
                (MISSING_END_STATE, None),
            ],
            r#"{"StartAt":"M","States":{"M":{"Type":"Map","ItemProcessor":{"StartAt":"I","States":{"I":{"Type":"Pass","Bogus":1,"End":true}}},"Next":"Gone"}}}"#,
            vec![
                (
                    SCHEMA_VALIDATION_FAILED,
                    Some("/States/M/ItemProcessor/States/I"),
                ),
                (MISSING_TRANSITION_TARGET, Some("/States/M/Next")),
                (MISSING_END_STATE, None),
            ],
        ),
        (
            "a Parallel state's branch",
            r#"{"StartAt":"P","States":{"P":{"Type":"Parallel","Branches":[{"Nope":true,"StartAt":"I","States":{"I":{"Type":"Pass","Bogus":1,"End":true}}}],"End":true}}}"#,
            vec![(
                SCHEMA_VALIDATION_FAILED,
                Some("/States/P/Branches[0]"),
            )],
            r#"{"StartAt":"P","States":{"P":{"Type":"Parallel","Branches":[{"StartAt":"I","States":{"I":{"Type":"Pass","Bogus":1,"End":true}}}],"End":true}}}"#,
            vec![(
                SCHEMA_VALIDATION_FAILED,
                Some("/States/P/Branches[0]/States/I"),
            )],
        ),
    ];

    for (case, undeclared, expected, declared, complement) in rows {
        let found = reported(&emulator, case, undeclared).await;
        let expected = wanted(&expected);
        assert_eq!(
            found, expected,
            "case {case:?}: expected the diagnostics {expected:?}, got {found:?}"
        );

        let found = reported(&emulator, case, declared).await;
        let complement = wanted(&complement);
        assert_eq!(
            found, complement,
            "case {case:?}: with the field removed, expected the diagnostics {complement:?}, got \
             {found:?}"
        );
    }

    // Every undeclared field of such an object is reported, one diagnostic each, in the
    // order the document writes them — what is suppressed is what the object HOLDS and
    // nothing of the object itself.
    let two_fields = r#"{"Unknown":1,"Alpha":2,"StartAt":"A","States":{"A":{"Type":"Bogus"}}}"#;
    let body = validate(
        &emulator,
        "two undeclared fields",
        &json!({ "definition": two_fields }),
    )
    .await;
    assert_eq!(
        members(&body, "message"),
        vec![
            "Field 'Unknown' is not supported".to_string(),
            "Field 'Alpha' is not supported".to_string(),
        ],
        "case \"two undeclared fields\": expected one diagnostic per field, in the order the \
         definition writes them, got {body:?}"
    );
    assert_eq!(
        result_of(&body),
        VALIDATION_RESULT_FAIL,
        "case \"two undeclared fields\": a field the language does not declare fails the \
         definition, got {body:?}"
    );

    // And what a create refuses such a definition for is what the validation reports
    // about it: one subject per diagnostic, so the two cannot disagree.
    let (status, body) = emulator
        .call(
            "CreateStateMachine",
            &json!({
                "name": "undeclared-machine-field",
                "definition": UNDECLARED_MACHINE_FIELD,
                "roleArn": ROLE_ARN,
            }),
        )
        .await;
    let code = error_code(&body);
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidDefinition"),
        "case \"the create refusal\": expected 400 InvalidDefinition, got {status} {code} with \
         {body:?}"
    );
    assert_eq!(
        string(&body, "message"),
        format!(
            "{INVALID_STATE_MACHINE_DEFINITION}: '{SCHEMA_VALIDATION_FAILED}: Field 'Unknown' is \
             not supported at /'"
        ),
        "case \"the create refusal\": expected the one subject the validation reports, got \
         {body:?}"
    );
}

// ---------------------------------------------------------------------------
// `truncated`: whether everything the definition carries was returned
// ---------------------------------------------------------------------------

/// `truncated` is true exactly when the definition carries more diagnostics than the
/// effective `maxResults`, which is what the two rules above decide: a definition whose
/// every diagnostic fits is reported as complete however few were asked for.
///
/// The rows differ along how many diagnostics the definition carries (one, four), along
/// how many were asked for (one, two, five, and 0, which asks for the documented default
/// of 100) and along whether the list was cut.
#[tokio::test]
async fn truncated_reports_whether_every_diagnostic_was_returned() {
    let emulator = Emulator::new();

    // (case, the definition, how many were asked for, how many are reported, whether the
    // list was cut)
    let rows: Vec<(&str, &str, usize, usize, bool)> = vec![
        (
            "the one diagnostic such a definition carries, one asked for",
            UNDECLARED_MACHINE_FIELD,
            1,
            1,
            false,
        ),
        (
            "the same definition with the default asked for",
            UNDECLARED_MACHINE_FIELD,
            0,
            1,
            false,
        ),
        (
            "four diagnostics, one asked for",
            DECLARED_MACHINE_FIELDS,
            1,
            1,
            true,
        ),
        (
            "four diagnostics, two asked for",
            DECLARED_MACHINE_FIELDS,
            2,
            2,
            true,
        ),
        (
            "four diagnostics, five asked for",
            DECLARED_MACHINE_FIELDS,
            5,
            4,
            false,
        ),
        (
            "four diagnostics with the default asked for",
            DECLARED_MACHINE_FIELDS,
            0,
            4,
            false,
        ),
    ];

    for (case, definition, asked, reported, cut) in rows {
        let body = validate(
            &emulator,
            case,
            &json!({ "definition": definition, "maxResults": asked }),
        )
        .await;
        let found = diagnostics(&body);
        assert_eq!(
            found.len(),
            reported,
            "case {case:?}: expected {reported} diagnostics, got {found:?}"
        );
        assert_eq!(
            body.get("truncated").and_then(Value::as_bool),
            Some(cut),
            "case {case:?}: expected truncated {cut}, got {body:?}"
        );
    }
}
