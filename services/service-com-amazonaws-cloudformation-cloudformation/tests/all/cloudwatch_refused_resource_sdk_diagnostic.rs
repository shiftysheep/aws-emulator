// SPDX-License-Identifier: CC0-1.0

//! What a resource AMAZON CLOUDWATCH refused reports on its `CREATE_FAILED` event, end to end
//! over the awsQuery wire.
//!
//! RULE under test: **a resource provider reports a refused call as the exception ITS OWN SDK
//! client raised — the owning service's own sentence followed by that client's diagnostic of the
//! call — so the service, the status and the class of the failure are readable out of the
//! resource's `ResourceStatusReason`. Both the NAME that diagnostic states the called service
//! under and the SHAPE it is worded in belong to the provider rather than to the service, so two
//! providers of ONE service word two of them: the `AWS::CloudWatch::Alarm` provider words the
//! comma-separated attempt-counting shape under that model's own `sdkId` (`CloudWatch`), while
//! the composite alarm's words the semicolon-separated shape that names the error code and the
//! proxy, under the legacy client name (`AmazonCloudWatch`). The `HandlerErrorCode` travels with
//! the provider too: one that maps none of the owning service's own exceptions reports every
//! refusal carrying that service's code under the plugin's class for a downstream service that
//! failed, where one that maps them reports the class the code itself falls in.**
//!
//! Why it matters: tooling parses a rolled-back deployment's reason to decide whether the
//! rollback was caused by something the template can fix or by the downstream service saying no
//! — CDK and deployment pipelines branch on `GeneralServiceException` against `InvalidRequest`,
//! and on the comma-separated segments of the diagnostic. A reason naming a client the SDK never
//! held, separating its segments differently or carrying segments AWS does not emit makes that
//! parse and that branch diverge.
//!
//! The rows differ along what the rule generalises over: WHICH provider of that one service was
//! refused, WHICH declaration it refused and WHY — a composite alarm whose `AlarmRule` references
//! an alarm that does not exist, one whose `ActionsSuppressor` names an alarm that does not
//! exist, a metric alarm whose declared `ComparisonOperator` is outside the set the member
//! admits, one whose `Period` is no cadence an alarm evaluated over a wall-clock window may
//! carry, and one whose evaluation horizon reaches past the ceiling of its period's regime — and
//! so WHICH of that service's calls was refused. The `Proxy` field is the same for every
//! semicolon-separated row because every one of these calls is made directly, with no proxy
//! between.

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, failed_resource_reason, is_a_request_id, quoted_and_class,
    REGION,
};
use crate::stack_lifecycle::{create_stack, router, settled_stack, xml_text, ACCOUNT_ID};

/// The name the SDK client of Amazon CloudWatch's query-era surface carries, which is what the
/// COMPOSITE ALARM provider's exception states.
const LEGACY_CLOUDWATCH_SERVICE: &str = "AmazonCloudWatch";

/// That service's own `sdkId`, which is what the METRIC ALARM provider's exception states.
const CLOUDWATCH_SDK_ID: &str = "CloudWatch";

/// The HTTP status that service answers a call it will not carry out with.
const REFUSED_STATUS: u16 = 400;

/// The legacy query code that `awsQueryCompatible` service reports for the
/// request-validation class, which is what a client of it branches on.
const VALIDATION_ERROR: &str = "ValidationError";

/// The `HandlerErrorCode` classes those refusals fall in — values of the model's own
/// `HandlerErrorCode` enum (`smithy_query(query="shape",shape="HandlerErrorCode")`).
const INVALID_REQUEST: &str = "InvalidRequest";
const GENERAL_SERVICE_EXCEPTION: &str = "GeneralServiceException";

/// What the diagnostic states for a call made with no proxy configured, which every call this
/// emulator makes in process is.
const DIRECT_CALL_PROXY: &str = "Proxy: null";

/// The status a resource its provider could not create records.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The alarm an `AWS::CloudWatch::CompositeAlarm` references that no stack creates, and the ARN
/// Amazon CloudWatch names it by: "The ARN format of an alarm is
/// arn:aws:cloudwatch:Region:account-id:alarm:alarm-name" (`TagResourceInput$ResourceARN`).
const MISSING_ALARM: &str = "cw-reason-missing-alarm";

/// Which diagnostic a provider's own SDK client words around the refusal it passes on.
#[derive(Clone, Copy)]
enum Shape {
    /// `(Service: <service>; Status Code: <status>; Error Code: <code>; Request ID: <id>;
    /// Proxy: null)`.
    Proxied,
    /// `(Service: <service>, Status Code: <status>, Request ID: <id>) (SDK Attempt Count: <n>)`.
    Attempts,
}

/// One row: the stack to deploy, the resource that service refuses, and what its reason must
/// report.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    logical_id: &'static str,
    /// The name the refused provider's own SDK client reports that service under.
    service: &'static str,
    /// The diagnostic that client words around the refusal.
    shape: Shape,
    /// The `HandlerErrorCode` CloudFormation files the failure under.
    class: &'static str,
    /// A fragment of that service's own sentence the quoted message must carry — what says the
    /// refusal is the one the row asked for rather than another.
    sentence: &'static str,
}

/// A composite alarm whose rule references an alarm no stack creates, beside a metric alarm
/// that IS created: the valid alarm is what makes the refusal attributable to the reference
/// alone.
const DANGLING_RULE_TEMPLATE: &str = r#"{"Resources":{
    "ValidAlarm":{"Type":"AWS::CloudWatch::Alarm","Properties":{
      "Namespace":"MyApp/Reason","MetricName":"Requests","Statistic":"Sum","Period":"60",
      "EvaluationPeriods":"1","Threshold":"1","ComparisonOperator":"GreaterThanThreshold"}},
    "Composite":{"Type":"AWS::CloudWatch::CompositeAlarm","Properties":{
      "AlarmRule":"ALARM(\"cw-reason-missing-alarm\")"}}}}"#;

/// The same composite alarm, refused for its SUPPRESSOR instead: another member of the same
/// call, refused under the same class.
const DANGLING_SUPPRESSOR_TEMPLATE: &str = r#"{"Resources":{
    "ValidAlarm":{"Type":"AWS::CloudWatch::Alarm","Properties":{
      "Namespace":"MyApp/Reason","MetricName":"Requests","Statistic":"Sum","Period":"60",
      "EvaluationPeriods":"1","Threshold":"1","ComparisonOperator":"GreaterThanThreshold"}},
    "Composite":{"Type":"AWS::CloudWatch::CompositeAlarm","Properties":{
      "AlarmRule":{"Fn::Sub":"ALARM(\"${ValidAlarm}\")"},
      "ActionsSuppressor":"cw-reason-missing-alarm",
      "ActionsSuppressorWaitPeriod":"120",
      "ActionsSuppressorExtensionPeriod":"180"}}}}"#;

/// A metric alarm whose declared comparison is outside the set that member admits: a different
/// type, a different call of the same service, and a refusal its own boundary makes.
const UNKNOWN_COMPARISON_TEMPLATE: &str = r#"{"Resources":{
    "Alarm":{"Type":"AWS::CloudWatch::Alarm","Properties":{
      "Namespace":"MyApp/Reason","MetricName":"Requests","Statistic":"Sum","Period":"60",
      "EvaluationPeriods":"1","Threshold":"1","ComparisonOperator":"NotAnOperator"}}}}"#;

/// A metric alarm evaluated over a WALL-CLOCK window whose declared `Period` is no cadence such
/// an alarm may carry (the admissible ones are 60, 300, 3600, 86400 and 604800 seconds), though
/// it is a cadence a metric alarm may otherwise carry: the same provider, the same call, a
/// refusal another rule of that service makes.
const WALL_CLOCK_PERIOD_TEMPLATE: &str = r#"{"Resources":{
    "Alarm":{"Type":"AWS::CloudWatch::Alarm","Properties":{
      "Namespace":"MyApp/Reason","MetricName":"ProbeSignal","Statistic":"Average","Period":"600",
      "EvaluationPeriods":"1","Threshold":"50.0","ComparisonOperator":"GreaterThanThreshold",
      "EvaluationWindow":{"WallClockWindow":{}}}}}}"#;

/// A metric alarm whose evaluation horizon (`EvaluationPeriods` x `Period`) reaches past the
/// ceiling of its period's regime: the same provider and call again, refused by a third rule.
const LONG_HORIZON_TEMPLATE: &str = r#"{"Resources":{
    "Alarm":{"Type":"AWS::CloudWatch::Alarm","Properties":{
      "Namespace":"MyApp/Reason","MetricName":"Requests","Statistic":"Sum","Period":"60",
      "EvaluationPeriods":"1441","Threshold":"1","ComparisonOperator":"GreaterThanThreshold"}}}}"#;

const ROWS: &[Row] = &[
    Row {
        case: "a composite alarm whose rule references an alarm that does not exist",
        stack: "cw-reason-dangling-rule",
        template: DANGLING_RULE_TEMPLATE,
        logical_id: "Composite",
        service: LEGACY_CLOUDWATCH_SERVICE,
        shape: Shape::Proxied,
        class: INVALID_REQUEST,
        sentence: "in the alarm rule do not exist",
    },
    Row {
        case: "a composite alarm whose suppressor names an alarm that does not exist",
        stack: "cw-reason-dangling-suppressor",
        template: DANGLING_SUPPRESSOR_TEMPLATE,
        logical_id: "Composite",
        service: LEGACY_CLOUDWATCH_SERVICE,
        shape: Shape::Proxied,
        class: INVALID_REQUEST,
        sentence: "actions suppressor alarm",
    },
    Row {
        case: "a metric alarm whose declared comparison is outside the set the member admits",
        stack: "cw-reason-unknown-comparison",
        template: UNKNOWN_COMPARISON_TEMPLATE,
        logical_id: "Alarm",
        service: CLOUDWATCH_SDK_ID,
        shape: Shape::Attempts,
        class: GENERAL_SERVICE_EXCEPTION,
        sentence: "NotAnOperator",
    },
    Row {
        case: "a metric alarm whose period is no wall-clock cadence",
        stack: "cw-reason-wall-clock-period",
        template: WALL_CLOCK_PERIOD_TEMPLATE,
        logical_id: "Alarm",
        service: CLOUDWATCH_SDK_ID,
        shape: Shape::Attempts,
        class: GENERAL_SERVICE_EXCEPTION,
        sentence: "Wall Clock evaluation period must be",
    },
    Row {
        case: "a metric alarm whose evaluation horizon reaches past its regime's ceiling",
        stack: "cw-reason-long-horizon",
        template: LONG_HORIZON_TEMPLATE,
        logical_id: "Alarm",
        service: CLOUDWATCH_SDK_ID,
        shape: Shape::Attempts,
        class: GENERAL_SERVICE_EXCEPTION,
        sentence: "Metrics cannot be checked across more than a day",
    },
];

/// The owning service's own sentence and the diagnostic its provider's SDK appended, split
/// apart.
fn sentence_and_diagnostic(case: &str, quoted: &str) -> (String, String) {
    const OPENS: &str = " (Service: ";
    let (sentence, diagnostic) = quoted.rsplit_once(OPENS).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the SDK diagnostic after the service's own sentence, got \
             {quoted:?}"
        )
    });
    (sentence.to_string(), diagnostic.to_string())
}

/// Hold one semicolon-separated diagnostic to its shape: the service, the status, the error
/// code, the id of the call and the proxy it was made through — and nothing else.
fn assert_proxied_diagnostic(case: &str, diagnostic: &str, service: &str, code: &str) {
    let envelope = diagnostic.strip_suffix(')').unwrap_or_else(|| {
        panic!("case {case:?}: expected the diagnostic to close, got {diagnostic:?}")
    });
    let fields: Vec<&str> = envelope.split("; ").collect();
    assert_eq!(
        fields.len(),
        5,
        "case {case:?}: expected the service, the status, the error code, the call's id and the \
         proxy and nothing else, got {envelope:?}"
    );
    assert_eq!(
        fields[0], service,
        "case {case:?}: expected the name that provider's SDK client reports the service under, \
         got {:?}",
        fields[0]
    );
    assert_eq!(
        fields[1],
        format!("Status Code: {REFUSED_STATUS}"),
        "case {case:?}: expected the status the owning service answered, got {:?}",
        fields[1]
    );
    assert_eq!(
        fields[2],
        format!("Error Code: {code}"),
        "case {case:?}: expected the error code the owning service answered, got {:?}",
        fields[2]
    );
    let request_id = fields[3]
        .strip_prefix("Request ID: ")
        .unwrap_or_else(|| panic!("case {case:?}: expected a Request ID, got {:?}", fields[3]));
    assert!(
        is_a_request_id(request_id),
        "case {case:?}: expected the id of the call in the form that service's answers carry, \
         got {request_id:?}"
    );
    assert_eq!(
        fields[4], DIRECT_CALL_PROXY,
        "case {case:?}: expected the proxy of a direct call, got {:?}",
        fields[4]
    );
}

/// Hold one comma-separated diagnostic to its shape: the envelope and the attempts its SDK made,
/// and NONE of the segments the other shape carries.
///
/// `quoted` is the whole quoted exception, which is what the shared reading of that shape takes;
/// `diagnostic` is the part of it past the service's own sentence, which is where the segments
/// this shape does not word would be.
fn assert_attempt_counting_diagnostic(
    case: &str,
    quoted: &str,
    diagnostic: &str,
    service: &str,
) {
    assert_sdk_diagnostic_with_attempts(case, quoted, service, REFUSED_STATUS);
    assert!(
        !diagnostic.contains("Error Code:"),
        "case {case:?}: this shape states no error code, got {diagnostic:?}"
    );
    assert!(
        !diagnostic.contains("Proxy:"),
        "case {case:?}: this shape states no proxy, got {diagnostic:?}"
    );
    assert!(
        !diagnostic.contains("; "),
        "case {case:?}: this shape separates its segments with a comma, got {diagnostic:?}"
    );
}

#[tokio::test]
async fn a_resource_cloudwatch_refused_reports_its_own_providers_sdk_exception() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let (code, created) = create_stack(&router, row.stack, row.template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::ROLLBACK_COMPLETE),
            "case {case:?}: expected the refused create to roll back, got {described}"
        );

        let reason =
            failed_resource_reason(case, &router, REGION, row.stack, row.logical_id, CREATE_FAILED)
                .await;
        let (quoted, class) = quoted_and_class(case, &reason);
        let (sentence, diagnostic) = sentence_and_diagnostic(case, &quoted);
        assert!(
            sentence.contains(row.sentence),
            "case {case:?}: expected the owning service's own sentence carrying {:?}, got \
             {sentence:?}",
            row.sentence
        );
        match row.shape {
            Shape::Proxied => {
                assert_proxied_diagnostic(case, &diagnostic, row.service, VALIDATION_ERROR);
            }
            Shape::Attempts => {
                assert_attempt_counting_diagnostic(case, &quoted, &diagnostic, row.service);
            }
        }
        assert_eq!(
            class, row.class,
            "case {case:?}: expected the {:?} class, got {class:?} in {reason:?}",
            row.class
        );
    }
}

#[tokio::test]
async fn the_dangling_reference_names_the_alarm_that_is_not_there() {
    // The variable part of that service's own sentence: the ARN of the alarm the rule
    // references, which is what tells a client WHICH reference to fix.
    let case = "the alarm the rule references";
    let router = router();
    let stack = "cw-reason-dangling-arn";
    let (code, created) = create_stack(&router, stack, DANGLING_RULE_TEMPLATE, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );
    let described = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::ROLLBACK_COMPLETE),
        "case {case:?}: expected the refused create to roll back, got {described}"
    );
    let reason =
        failed_resource_reason(case, &router, REGION, stack, "Composite", CREATE_FAILED).await;
    let expected_arn = format!("arn:aws:cloudwatch:{REGION}:{ACCOUNT_ID}:alarm:{MISSING_ALARM}");
    assert!(
        reason.contains(&expected_arn),
        "case {case:?}: expected the reason to name {expected_arn:?}, got {reason:?}"
    );
    assert!(
        reason.contains(&format!("Error Code: {VALIDATION_ERROR}")),
        "case {case:?}: expected the reason to carry CloudWatch's {VALIDATION_ERROR}, got \
         {reason:?}"
    );
}
