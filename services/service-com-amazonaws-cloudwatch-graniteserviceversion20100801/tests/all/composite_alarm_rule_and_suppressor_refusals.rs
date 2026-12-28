// SPDX-License-Identifier: CC0-1.0

//! What `PutCompositeAlarm` refuses about the RULE and the SUPPRESSOR one request carries.
//!
//! Two rules, each asserted over a table whose rows differ along what the rule generalises over
//! rather than along a name:
//!
//! 1. **The rule language's tokens are the words the member's own documentation spells them as**
//!    — `ALARM("<alarm-name>")`, `OK(…)`, `INSUFFICIENT_DATA(…)`, `TRUE`, `FALSE` and the
//!    operators `AND`, `OR` and `NOT`
//!    (`smithy_query(query="doc",shape="PutCompositeAlarmInput",member="AlarmRule")`) — so a word
//!    in another case is no token of the language and the rule carrying it is diagnosed at that
//!    word, in the `Error in AlarmRule [...]` envelope, with nothing stored. A rule that carries
//!    more of the language than this service evaluates is refused in the same envelope, as a rule
//!    too complex to support. The `AT_LEAST(<count>, <state>, (<alarm>, …))` quantifier the
//!    service's own diagnosis lists among the tokens a term may start with is one of those terms,
//!    and every alarm it lists is a reference of the rule that carries it.
//! 2. **An `ActionsSuppressor` names an ALARM, and its two periods stand or fall with it**:
//!    "ActionsSuppressor can be an AlarmName or an Amazon Resource Name (ARN) from an existing
//!    alarm." and "WaitPeriod is required only when ActionsSuppressor is specified." / the same
//!    for `ExtensionPeriod` (`PutCompositeAlarmInput$ActionsSuppressor`,
//!    `$ActionsSuppressorWaitPeriod`, `$ActionsSuppressorExtensionPeriod`) — so an ARN of another
//!    resource is refused, a period stated with no suppressor is refused, and a suppressor
//!    missing either period is refused, each before anything is written.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    build_router, call, described_alarm, error_code, error_message, metric_alarm_request, ok,
    AlarmKind, DEFAULT_REGION,
};

/// The error class a refused composite-alarm write carries in the body of its answer.
const VALIDATION: &str = "ValidationException";

/// The alarm the rules below reference and the one they suppress with: a composite alarm's
/// children and its suppressor are alarms, and the suppressor has to exist for a row that is
/// ACCEPTED to be accepted.
const CHILD: &str = "orders-latency";
const SUPPRESSOR: &str = "deployment-window";

/// The tokens the diagnosis lists where a rule can only carry a TERM, as the service spells them.
const MUST_BE: &str = "'(', 'NOT', AT_LEAST, TRUE or FALSE, ALARM, OK, or INSUFFICIENT_DATA";

/// The diagnosis for `token` sitting at `at_char` of the submitted rule, where a term belongs.
fn unsupported_term(token: &str, at_char: usize) -> String {
    format!("Error in AlarmRule [Unsupported token '{token}' at char {at_char}, must be: {MUST_BE}]")
}

/// Put a composite alarm named `name` with `members` merged into the minimum request.
async fn put_composite(
    router: &MultiServiceRouter,
    name: &str,
    rule: &str,
    members: &Value,
) -> (u16, Value) {
    let mut request = json!({"AlarmName": name, "AlarmRule": rule});
    if let (Value::Object(into), Some(from)) = (&mut request, members.as_object()) {
        for (member, value) in from {
            into.insert(member.clone(), value.clone());
        }
    }
    call(router, "PutCompositeAlarm", &request).await
}

#[tokio::test]
async fn a_rule_token_is_spelled_the_way_the_language_spells_it() {
    let router = build_router();
    ok(&router, "PutMetricAlarm", &metric_alarm_request(CHILD)).await;

    // The rows differ along WHICH token is mis-cased (each state function, each literal, the
    // unary operator) and along how it is mis-cased (all lower case, a leading capital), not
    // along the alarm it names: the diagnosis names the word and the character it starts at.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a lower-case state function",
            format!("alarm(\"{CHILD}\")"),
            "alarm",
        ),
        (
            "a capitalised state function",
            format!("Alarm(\"{CHILD}\")"),
            "Alarm",
        ),
        ("a lower-case OK", format!("ok(\"{CHILD}\")"), "ok"),
        (
            "a lower-case INSUFFICIENT_DATA",
            format!("insufficient_data(\"{CHILD}\")"),
            "insufficient_data",
        ),
        ("a lower-case TRUE", "true".to_string(), "true"),
        ("a lower-case FALSE", "false".to_string(), "false"),
        (
            "a lower-case NOT",
            format!("not ALARM(\"{CHILD}\")"),
            "not",
        ),
    ];

    for (index, (case, rule, token)) in rows.iter().enumerate() {
        let name = format!("mis-cased-{index}");
        let (status, body) = put_composite(&router, &name, rule, &json!({})).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION} for {rule:?}, got {status} with {body}"
        );
        let expected = unsupported_term(token, 0);
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?} for {rule:?}, got {message:?}"
        );
        let stored = described_alarm(&router, AlarmKind::Composite, &name).await;
        assert_eq!(
            stored, None,
            "case {case:?}: a refused rule must store no composite alarm, got {stored:?}"
        );
    }

    // The same words in the spelling the language uses are read, so the diagnosis above is about
    // the CASE rather than about the word: one row per token spelled as documented.
    for (index, rule) in [
        format!("ALARM(\"{CHILD}\")"),
        format!("OK(\"{CHILD}\")"),
        format!("INSUFFICIENT_DATA(\"{CHILD}\")"),
        format!("NOT ALARM(\"{CHILD}\")"),
        format!("ALARM(\"{CHILD}\") AND TRUE"),
        format!("ALARM(\"{CHILD}\") OR FALSE"),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("spelled-{index}");
        let (status, body) = put_composite(&router, &name, &rule, &json!({})).await;
        assert_eq!(
            status, 200,
            "the rule {rule:?} is the language's own spelling, got {status} with {body}"
        );
        assert!(
            described_alarm(&router, AlarmKind::Composite, &name)
                .await
                .is_some(),
            "the rule {rule:?} must leave its composite alarm readable"
        );
    }
}

#[tokio::test]
async fn a_rule_carrying_more_of_the_language_than_is_evaluated_is_refused_as_too_complex() {
    let router = build_router();

    // A chain of literals: the rows differ along HOW MANY functions and operators the rule is
    // built from, from a long rule the service evaluates to one it does not, with every row
    // inside the member's modelled length (`AlarmRule`, `@length 1..10240`).
    let chain = |terms: usize| -> String {
        std::iter::repeat_n("TRUE", terms)
            .collect::<Vec<&str>>()
            .join(" OR ")
    };

    let accepted = chain(200);
    assert!(
        accepted.len() <= 10_240,
        "the accepted chain must fit the member's modelled length, got {}",
        accepted.len()
    );
    let (status, body) = put_composite(&router, "chain-evaluated", &accepted, &json!({})).await;
    assert_eq!(
        status, 200,
        "a rule of 200 terms is one the service evaluates, got {status} with {body}"
    );

    // A chain filling the member to its modelled length carries thousands of them, which is more
    // than this service evaluates.
    let refused = chain(1_280);
    assert!(
        refused.len() <= 10_240,
        "the refused chain must still fit the member's modelled length, got {}",
        refused.len()
    );
    let (status, body) = put_composite(&router, "chain-too-complex", &refused, &json!({})).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, VALIDATION),
        "a rule past what the service evaluates is refused, got {status} with {body}"
    );
    let message = error_message(&body);
    assert_eq!(
        message, "Error in AlarmRule [Rule expression is too complex and cannot be supported]",
        "expected the too-complex diagnosis, got {message:?}"
    );
    let stored = described_alarm(&router, AlarmKind::Composite, "chain-too-complex").await;
    assert_eq!(
        stored, None,
        "a refused rule must store no composite alarm, got {stored:?}"
    );
}

#[tokio::test]
async fn a_quantified_rule_is_read_and_every_alarm_it_lists_is_a_child() {
    let router = build_router();
    ok(&router, "PutMetricAlarm", &metric_alarm_request(CHILD)).await;
    ok(&router, "PutMetricAlarm", &metric_alarm_request(SUPPRESSOR)).await;

    // The quantifier is a term of the language, so the rows differ along how many alarms it
    // counts, which state it counts them in, how they are named and where in a bigger rule the
    // quantifier sits.
    for (index, rule) in [
        format!("AT_LEAST(1, ALARM, (\"{CHILD}\"))"),
        format!("AT_LEAST(2, ALARM, (\"{CHILD}\", \"{SUPPRESSOR}\"))"),
        format!("AT_LEAST(1, OK, ({CHILD}, {SUPPRESSOR}))"),
        format!("AT_LEAST(1, INSUFFICIENT_DATA, (\"{CHILD}\")) OR OK(\"{SUPPRESSOR}\")"),
        format!("NOT AT_LEAST(1, ALARM, (\"{CHILD}\"))"),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("quantified-{index}");
        let (status, body) = put_composite(&router, &name, &rule, &json!({})).await;
        assert_eq!(
            status, 200,
            "the rule {rule:?} is one the language reads, got {status} with {body}"
        );
        assert!(
            described_alarm(&router, AlarmKind::Composite, &name)
                .await
                .is_some(),
            "the rule {rule:?} must leave its composite alarm readable"
        );
    }

    // Every alarm the quantifier lists is a reference of the rule, so one that does not exist is
    // refused exactly as it is outside a quantifier: the refusal names the alarm's ARN.
    let absent = "no-such-alarm";
    let rule = format!("AT_LEAST(1, ALARM, (\"{CHILD}\", \"{absent}\"))");
    let (status, body) = put_composite(&router, "quantified-absent", &rule, &json!({})).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, VALIDATION),
        "a quantifier listing an alarm that does not exist is refused, got {status} with {body}"
    );
    let message = error_message(&body);
    assert!(
        message.contains(absent) && message.contains("do not exist"),
        "expected the existence refusal to name {absent:?}, got {message:?}"
    );
}

#[tokio::test]
async fn a_suppressor_names_an_alarm_and_carries_both_of_its_periods() {
    let router = build_router();
    ok(&router, "PutMetricAlarm", &metric_alarm_request(CHILD)).await;
    ok(&router, "PutMetricAlarm", &metric_alarm_request(SUPPRESSOR)).await;
    let rule = format!("ALARM(\"{CHILD}\")");
    let suppressor_arn =
        format!("arn:aws:cloudwatch:{DEFAULT_REGION}:000000000000:alarm:{SUPPRESSOR}");

    // The rows differ along which half of the suppressor the request gets wrong: a period with no
    // suppressor (either period), a suppressor that is the ARN of another kind of resource
    // (either vendor), and a suppressor missing either of its periods. The accepted rows carry
    // the suppressor in each of the two forms the member admits.
    //
    // (case, the suppressor members, the refusal — `None` for a row that is accepted)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "a wait period with no suppressor",
            json!({"ActionsSuppressorWaitPeriod": 120}),
            Some("ActionsSuppressorWaitPeriod requires an ActionSuppressor"),
        ),
        (
            "an extension period with no suppressor",
            json!({"ActionsSuppressorExtensionPeriod": 120}),
            Some("ActionsSuppressorExtensionPeriod requires an ActionSuppressor"),
        ),
        (
            "an SNS topic as the suppressor",
            json!({
                "ActionsSuppressor": format!("arn:aws:sns:{DEFAULT_REGION}:000000000000:ops"),
                "ActionsSuppressorWaitPeriod": 120,
                "ActionsSuppressorExtensionPeriod": 120,
            }),
            Some("ActionsSuppressor must be a valid CloudWatch Alarm ARN or an Alarm name"),
        ),
        (
            "a Lambda function as the suppressor",
            json!({
                "ActionsSuppressor":
                    format!("arn:aws:lambda:{DEFAULT_REGION}:000000000000:function:page"),
                "ActionsSuppressorWaitPeriod": 120,
                "ActionsSuppressorExtensionPeriod": 120,
            }),
            Some("ActionsSuppressor must be a valid CloudWatch Alarm ARN or an Alarm name"),
        ),
        (
            "a CloudWatch resource that is not an alarm as the suppressor",
            json!({
                "ActionsSuppressor":
                    format!("arn:aws:cloudwatch:{DEFAULT_REGION}:000000000000:insight-rule/top"),
                "ActionsSuppressorWaitPeriod": 120,
                "ActionsSuppressorExtensionPeriod": 120,
            }),
            Some("ActionsSuppressor must be a valid CloudWatch Alarm ARN or an Alarm name"),
        ),
        (
            "a suppressor with no extension period",
            json!({
                "ActionsSuppressor": SUPPRESSOR,
                "ActionsSuppressorWaitPeriod": 120,
            }),
            Some("ActionsSuppressorExtensionPeriod must not be null"),
        ),
        (
            "a suppressor with no wait period",
            json!({
                "ActionsSuppressor": SUPPRESSOR,
                "ActionsSuppressorExtensionPeriod": 120,
            }),
            Some("ActionsSuppressorWaitPeriod must not be null"),
        ),
        (
            "a suppressor named by its alarm name",
            json!({
                "ActionsSuppressor": SUPPRESSOR,
                "ActionsSuppressorWaitPeriod": 120,
                "ActionsSuppressorExtensionPeriod": 180,
            }),
            None,
        ),
        (
            "a suppressor named by its alarm ARN",
            json!({
                "ActionsSuppressor": suppressor_arn,
                "ActionsSuppressorWaitPeriod": 120,
                "ActionsSuppressorExtensionPeriod": 180,
            }),
            None,
        ),
    ];

    for (index, (case, members, refusal)) in rows.iter().enumerate() {
        let name = format!("suppressed-{index}");
        let (status, body) = put_composite(&router, &name, &rule, members).await;
        let stored = described_alarm(&router, AlarmKind::Composite, &name).await;
        let Some(expected) = refusal else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the composite alarm to be created, got {status} with \
                 {body}"
            );
            assert!(
                stored.is_some(),
                "case {case:?}: an accepted write must leave the alarm readable, got {stored:?}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION}, got {status} with {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            &message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert_eq!(
            stored, None,
            "case {case:?}: a refused write must store no composite alarm, got {stored:?}"
        );
    }
}
