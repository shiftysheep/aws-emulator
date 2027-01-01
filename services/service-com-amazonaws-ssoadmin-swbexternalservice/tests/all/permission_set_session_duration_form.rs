// SPDX-License-Identifier: CC0-1.0

//! The FORM a permission set's `SessionDuration` has to take, end to end over the
//! `awsJson1_1` wire.
//!
//! THE RULE: a value outside the `@pattern` its member declares is a REQUEST-validation
//! refusal — HTTP 400 `ValidationException` whose message is this service's one constraint
//! clause, naming the member (`sessionDuration`) and the expression as the service publishes
//! it (without the `^`/`$` pair the model wraps it in) — and it is stated before every rule
//! the operation's own semantics state: the window the span has to fall in
//! (`permission_set_session_duration.rs` owns that window), the account-instance restriction
//! the permission-set surface asks, and the authorization decision an `InstanceArn` that
//! resolves to nothing earns. Nothing is minted or written by a refused call.
//!
//! WHY it needs a suite: `Duration`
//! (`smithy_query(query="shape",shape="Duration")`) states that form with the look-ahead
//! `(?=\d|T\d)`, which the engine the framework's validating walk compiles every expression
//! with cannot read — so the walk treats the expression as satisfied and the requirement the
//! model states for the member reaches no request unless the handler asks it
//! (`service::declared_patterns`).
//!
//! The rows span what the rule generalises over: WHAT is wrong with the value (no leading
//! designator, a designator with no digit behind it, the designator alone, a bare number, the
//! lower-case spelling, trailing and leading text, a sign with no designator), crossed with
//! both writes that take the member, and against the forms the expression DOES admit (hours,
//! every designator at once, a fractional second, the week and signed forms) — of which the
//! ones outside the window earn the window's own refusal rather than this one. The recorded
//! case (`"1H"`) is one row.
//!
//! Every call goes through `MultiServiceRouter::dispatch`, the one path a socket-served
//! request takes; the harness is the one `ssoadmin_permission_sets.rs` owns.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ssoadmin_permission_sets::{
    account_instance_router, assert_refused, call, organization_router, UNKNOWN_INSTANCE_ARN,
};

/// The clause AWS refuses an off-form `SessionDuration` with, written out here rather than
/// read from the crate, so a wording that drifted fails.
///
/// SOURCE: the fixed text of this service's constraint clause, the member path
/// `sessionDuration`, and the `Duration` `@pattern`
/// (`smithy_query(query="shape",shape="Duration")`) quoted without the anchors the model
/// wraps it in.
const OFF_FORM_REFUSAL: &str = r"Value of input 'sessionDuration' failed to satisfy constraint: Member must satisfy regular expression pattern: (-?)P(?=\d|T\d)(?:(\d+)Y)?(?:(\d+)M)?(?:(\d+)([DW]))?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+(?:\.\d+)?)S)?)?";

/// The values the expression does NOT admit, each with what is wrong with it.
const OFF_FORM_DURATIONS: [(&str, &str); 8] = [
    ("hours with no leading designator, the recorded case", "1H"),
    ("a time designator with no digit behind it", "PT"),
    ("the duration designator alone", "P"),
    ("a bare number of seconds", "3600"),
    ("the lower-case spelling", "pt1h"),
    ("a well-formed duration with trailing text", "PT1H or so"),
    ("a well-formed duration behind a space", " PT1H"),
    ("a sign with no duration designator", "-1H"),
];

/// Values the expression DOES admit, and whether the window then serves the span they name.
const ON_FORM_DURATIONS: [(&str, &str, bool); 5] = [
    ("an hour", "PT1H", true),
    ("hours, minutes and seconds", "PT2H15M30S", true),
    ("a fractional second", "PT1H0.5S", true),
    ("a week, which the expression admits", "P1W", false),
    ("the signed form the expression admits", "-PT1H", false),
];

/// The `Message` an error body carries, whichever member the renderer put it in.
fn message_of(body: &Value) -> String {
    body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or_default()
        .to_string()
}

/// Assert `body` is the off-form refusal, stated in this service's one clause form.
fn assert_off_form_refusal(case: &str, what: &str, status: u16, body: &Value) {
    assert_refused(case, what, "ValidationException", status, body);
    let message = message_of(body);
    assert_eq!(
        message, OFF_FORM_REFUSAL,
        "case {case:?}: {what} expected {OFF_FORM_REFUSAL:?}, got {message:?}"
    );
}

/// How many permission sets the instance holds, read the way a client reads it.
async fn permission_set_count(router: &MultiServiceRouter, case: &str, instance_arn: &str) -> usize {
    let (status, body) = call(
        router,
        "ListPermissionSets",
        &json!({"InstanceArn": instance_arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListPermissionSets expected 200, got {status} {body}"
    );
    body["PermissionSets"].as_array().map(Vec::len).unwrap_or(0)
}

/// THE RULE on `CreatePermissionSet`: a value the expression does not admit earns the clause
/// naming the member and the expression, and mints nothing.
#[tokio::test]
async fn create_refuses_a_session_duration_outside_the_declared_form() {
    let (router, instance_arn) = organization_router();

    for (index, (case, value)) in OFF_FORM_DURATIONS.into_iter().enumerate() {
        let before = permission_set_count(&router, case, &instance_arn).await;
        let (status, body) = call(
            &router,
            "CreatePermissionSet",
            &json!({
                "InstanceArn": instance_arn,
                "Name": format!("form{index}"),
                "SessionDuration": value,
            }),
        )
        .await;
        assert_off_form_refusal(case, "CreatePermissionSet", status, &body);
        assert_eq!(
            permission_set_count(&router, case, &instance_arn).await,
            before,
            "case {case:?}: a refused create must mint no permission set"
        );
    }
}

/// The contrast that makes this a rule about the FORM: a value the expression ADMITS is never
/// refused for the form — it is served when the window serves the span it names, and refused
/// by the WINDOW (a different message, naming the duration and the two bounds) when it does
/// not.
#[tokio::test]
async fn a_value_the_expression_admits_is_never_refused_for_its_form() {
    let (router, instance_arn) = organization_router();

    for (index, (case, value, served)) in ON_FORM_DURATIONS.into_iter().enumerate() {
        let (status, body) = call(
            &router,
            "CreatePermissionSet",
            &json!({
                "InstanceArn": instance_arn,
                "Name": format!("admitted{index}"),
                "SessionDuration": value,
            }),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: CreatePermissionSet expected 200, got {status} {body}"
            );
            assert_eq!(
                body["PermissionSet"]["SessionDuration"].as_str(),
                Some(value),
                "case {case:?}: the create must answer with the duration it stored, got {body}"
            );
            continue;
        }
        assert_refused(case, "CreatePermissionSet", "ValidationException", status, &body);
        let message = message_of(&body);
        assert_ne!(
            message, OFF_FORM_REFUSAL,
            "case {case:?}: a value the expression admits is refused by the window, not by the \
             form, got {message:?}"
        );
        assert!(
            message.contains(value),
            "case {case:?}: the window refusal names the duration it refused, got {message:?}"
        );
    }
}

/// THE SAME RULE on `UpdatePermissionSet`, the other write that takes the member: the clause
/// is the same one, and the stored duration is left exactly as it was.
#[tokio::test]
async fn update_refuses_a_session_duration_outside_the_declared_form() {
    let (router, instance_arn) = organization_router();
    let stored = "PT2H";
    let (status, created) = call(
        &router,
        "CreatePermissionSet",
        &json!({
            "InstanceArn": instance_arn,
            "Name": "FormChecked",
            "SessionDuration": stored,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the seeding CreatePermissionSet expected 200, got {status} {created}"
    );
    let permission_set_arn = created["PermissionSet"]["PermissionSetArn"]
        .as_str()
        .unwrap_or_else(|| panic!("the create minted no ARN: {created}"))
        .to_string();

    for (case, value) in OFF_FORM_DURATIONS {
        let (status, body) = call(
            &router,
            "UpdatePermissionSet",
            &json!({
                "InstanceArn": instance_arn,
                "PermissionSetArn": permission_set_arn,
                "SessionDuration": value,
            }),
        )
        .await;
        assert_off_form_refusal(case, "UpdatePermissionSet", status, &body);

        let (status, described) = call(
            &router,
            "DescribePermissionSet",
            &json!({"InstanceArn": instance_arn, "PermissionSetArn": permission_set_arn}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribePermissionSet expected 200, got {status} {described}"
        );
        assert_eq!(
            described["PermissionSet"]["SessionDuration"].as_str(),
            Some(stored),
            "case {case:?}: a refused update must leave the stored duration alone, got \
             {described}"
        );
    }
}

/// The form refusal PRECEDES every semantic decision of the operation: the same request earns
/// it on an instance the permission-set surface is withdrawn on (an account instance, which
/// otherwise refuses the call as unsupported) and on an `InstanceArn` this account holds no
/// instance under (which otherwise earns the authorization refusal) — so a caller is told
/// what is wrong with the value it sent rather than something about the instance it named.
#[tokio::test]
async fn the_form_refusal_precedes_every_semantic_decision() {
    let (account_router, account_instance_arn) = account_instance_router().await;
    let (organization, _organization_instance_arn) = organization_router();
    // (case, the router to call, the InstanceArn, the error code a WELL-FORMED duration earns
    // on the same request)
    let rows: [(&str, &MultiServiceRouter, &str, &str); 2] = [
        (
            "an account instance, where the permission-set surface is withdrawn",
            &account_router,
            account_instance_arn.as_str(),
            "ValidationException",
        ),
        (
            "an InstanceArn this account holds no instance under",
            &organization,
            UNKNOWN_INSTANCE_ARN,
            "AccessDeniedException",
        ),
    ];

    for (case, router, instance_arn, semantic_code) in rows {
        // The same request with a duration the expression ADMITS reaches the semantic rule…
        let (status, body) = call(
            router,
            "CreatePermissionSet",
            &json!({
                "InstanceArn": instance_arn,
                "Name": "Precedence",
                "SessionDuration": "PT1H",
            }),
        )
        .await;
        assert_refused(
            case,
            "CreatePermissionSet (a well-formed duration)",
            semantic_code,
            status,
            &body,
        );
        let semantic_message = message_of(&body);

        // …and with one it does not, the form is what is reported, whatever that rule says.
        for (value_case, value) in OFF_FORM_DURATIONS {
            let case = format!("{case} / {value_case}");
            let (status, body) = call(
                router,
                "CreatePermissionSet",
                &json!({
                    "InstanceArn": instance_arn,
                    "Name": "Precedence",
                    "SessionDuration": value,
                }),
            )
            .await;
            assert_off_form_refusal(&case, "CreatePermissionSet", status, &body);
            assert_ne!(
                message_of(&body),
                semantic_message,
                "case {case:?}: the form refusal must precede the semantic refusal, got {body}"
            );
        }
    }
}
