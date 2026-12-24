// SPDX-License-Identifier: CC0-1.0

//! What the AWS SAM transform puts on the TARGET of the `AWS::Events::Rule` it expands an
//! EventBridge-rule event source into, read back off the processed template.
//!
//! The rule every row here holds the service to: **a `AWS::Serverless::Function` event source
//! that becomes an `AWS::Events::Rule` expands into a rule whose single target names the
//! function and carries every member the event declares ABOUT THAT TARGET — the payload the
//! invocation is handed (`Input`), the part of the matched event it is handed (`InputPath`),
//! the retry budget a failed delivery gets (`RetryPolicy`), the queue an undeliverable one is
//! parked on (`DeadLetterConfig`) and the target id a declaration names for itself — while an
//! event that declares none of them expands into a target carrying nothing but the function it
//! invokes and the id the transform generated.** None of those members is one EventBridge takes
//! at `PutRule`: each is a member of `Target`
//! (`smithy_query(query="shape", shape="Target")`, the eventbridge model), so each belongs on
//! the rule's one target rather than on the rule.
//!
//! The rows differ along what the rule generalises over: WHICH target member the event declares
//! (an input, an input path, a retry policy, a dead-letter queue, a target id, several at once,
//! none at all), which event type the rule is expanded from (`Schedule`, `CloudWatchEvent`,
//! `EventBridgeRule`) and so whether the rule is driven by a schedule
//! expression or by an event pattern, and the shape of the declared value (a JSON text, a
//! JSONPath, a structure, an ARN).
//!
//! Every expected target is computed here from what the row declares, never read back out of
//! the answer being checked. What the DEPLOYED rule then holds — the resolved function ARN and
//! the same input, as `events ListTargetsByRule` reports them — is
//! `core/router/tests/all/cloudformation_sam_rule_event_target_is_invocable.rs`, since that
//! needs EventBridge beside CloudFormation.

use ::serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::settle_the_store;
use crate::stack_lifecycle::{call, member, router_with_engine, xml_text, xml_unescape};

/// The change set every row plans its template in.
const CHANGE_SET: &str = "plan";

/// One row of the table: one `AWS::Serverless::Function` with one EventBridge-rule event, and
/// what the generated rule's single target must then carry beyond the function it invokes.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The function's logical id, and the name the event is declared under: the rule the
    /// transform adds carries the two concatenated as its own logical id.
    function: &'static str,
    event: &'static str,
    /// The event's `Type`, as the AWS SAM event-source reference spells it.
    event_type: &'static str,
    /// The event's `Properties`, as this row declares them.
    properties: Value,
    /// The `Id` the target must carry: the generated one unless the row names its own.
    expected_id: &'static str,
    /// The members the target must carry beside `Arn` and `Id` — empty for a row that
    /// declares nothing about the target.
    expected_members: Value,
}

/// The payload a scheduled invocation is handed, as `Target$Input` carries one: "valid JSON
/// text passed to the target", so the template states the TEXT of a document.
const REPORT_INPUT: &str = r#"{"report":"weekly"}"#;
const DIGEST_INPUT: &str = r#"{"digest":true,"limit":25}"#;

/// The dead-letter queue a row parks undeliverable invocations on: "the ARN of the SQS queue
/// specified as the target for the dead-letter queue" (`DeadLetterConfig$Arn`).
const DEAD_LETTER_QUEUE_ARN: &str = "arn:aws:sqs:us-east-1:000000000000:tick-overflow";

/// The event pattern the pattern-driven rows match on.
fn pattern() -> Value {
    json!({ "source": ["aws.s3"], "detail-type": ["Object Created"] })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Schedule event declaring the input its invocation carries",
            stack: "samtarget-schedule-input",
            function: "Reporter",
            event: "Tick",
            event_type: "Schedule",
            properties: json!({ "Schedule": "rate(1 minute)", "Input": REPORT_INPUT }),
            expected_id: "ReporterTickLambdaTarget",
            expected_members: json!({ "Input": REPORT_INPUT }),
        },
        Row {
            case: "a Schedule event declaring an input and a retry budget",
            stack: "samtarget-schedule-retry",
            function: "Nightly",
            event: "Run",
            event_type: "Schedule",
            properties: json!({
                "Schedule": "cron(0 8 * * ? *)",
                "Input": DIGEST_INPUT,
                "RetryPolicy": {"MaximumRetryAttempts": 4, "MaximumEventAgeInSeconds": 600},
            }),
            expected_id: "NightlyRunLambdaTarget",
            expected_members: json!({
                "Input": DIGEST_INPUT,
                "RetryPolicy": {"MaximumRetryAttempts": 4, "MaximumEventAgeInSeconds": 600},
            }),
        },
        Row {
            case: "a Schedule event declaring nothing about the target",
            stack: "samtarget-schedule-bare",
            function: "Bare",
            event: "Tick",
            event_type: "Schedule",
            properties: json!({ "Schedule": "rate(5 minutes)" }),
            expected_id: "BareTickLambdaTarget",
            expected_members: json!({}),
        },
        Row {
            case: "a Schedule event parking undeliverable invocations on a queue",
            stack: "samtarget-schedule-dlq",
            function: "Parked",
            event: "Tick",
            event_type: "Schedule",
            properties: json!({
                "Schedule": "rate(1 hour)",
                "DeadLetterConfig": {"Arn": DEAD_LETTER_QUEUE_ARN},
            }),
            expected_id: "ParkedTickLambdaTarget",
            expected_members: json!({ "DeadLetterConfig": {"Arn": DEAD_LETTER_QUEUE_ARN} }),
        },
        Row {
            case: "a CloudWatchEvent event declaring the part of the event the target receives",
            stack: "samtarget-cwe-inputpath",
            function: "Watcher",
            event: "Changes",
            event_type: "CloudWatchEvent",
            properties: json!({ "Pattern": pattern(), "InputPath": "$.detail" }),
            expected_id: "WatcherChangesLambdaTarget",
            expected_members: json!({ "InputPath": "$.detail" }),
        },
        Row {
            case: "an EventBridgeRule event naming the target's own id beside an input",
            stack: "samtarget-ebr-target-id",
            function: "Router",
            event: "Objects",
            event_type: "EventBridgeRule",
            properties: json!({
                "Pattern": pattern(),
                "Input": REPORT_INPUT,
                "Target": {"Id": "objects-to-router"},
            }),
            expected_id: "objects-to-router",
            expected_members: json!({ "Input": REPORT_INPUT }),
        },
    ]
}

impl Row {
    /// The logical id the transform gives the rule this row's event becomes.
    fn rule_id(&self) -> String {
        format!("{}{}", self.function, self.event)
    }

    /// The whole target the generated rule must carry: the function it invokes, the id, and
    /// the members the row declares about the target.
    fn expected_target(&self) -> Value {
        let mut target = Map::new();
        target.insert(
            "Arn".to_string(),
            json!({ "Fn::GetAtt": [self.function, "Arn"] }),
        );
        target.insert("Id".to_string(), json!(self.expected_id));
        for (name, value) in self.expected_members.as_object().into_iter().flatten() {
            target.insert(name.clone(), value.clone());
        }
        Value::Object(target)
    }

    /// The template this row submits: one function whose one event is the row's.
    fn template(&self) -> String {
        let mut events = Map::new();
        events.insert(
            self.event.to_string(),
            json!({ "Type": self.event_type, "Properties": self.properties.clone() }),
        );
        let mut resources = Map::new();
        resources.insert(
            self.function.to_string(),
            json!({
                "Type": "AWS::Serverless::Function",
                "Properties": {
                    "Handler": "index.handler",
                    "Runtime": "python3.12",
                    "InlineCode": "def handler(event, context):\n    return 1\n",
                    "Events": Value::Object(events),
                }
            }),
        );
        json!({
            "Transform": "AWS::Serverless-2016-10-31",
            "Resources": Value::Object(resources),
        })
        .to_string()
    }
}

/// The processed template of the change set `CHANGE_SET` on `stack` — the macro's output,
/// which is what CloudFormation plans and deploys — as the document a client parses.
async fn processed_template(router: &MultiServiceRouter, case: &str, stack: &str) -> Value {
    let (code, body) = call(
        router,
        "GetTemplate",
        &[
            member("StackName", stack),
            member("ChangeSetName", CHANGE_SET),
            member("TemplateStage", "Processed"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected GetTemplate to answer the processed stage, got {code} {body}"
    );
    let template = xml_text(&body, "TemplateBody")
        .map(|template| xml_unescape(&template))
        .unwrap_or_else(|| panic!("case {case:?}: expected a processed template body, got {body}"));
    ::serde_json::from_str(&template).unwrap_or_else(|error| {
        panic!("case {case:?}: expected a JSON processed template, got {error} on {template}")
    })
}

#[tokio::test]
async fn an_event_sources_target_members_reach_the_generated_rules_target() {
    let (router, engine) = router_with_engine();
    for row in rows() {
        let case = row.case;
        let (code, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", row.stack),
                member("ChangeSetName", CHANGE_SET),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &row.template()),
                member("Capabilities.member.1", "CAPABILITY_IAM"),
                member("Capabilities.member.2", "CAPABILITY_AUTO_EXPAND"),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateChangeSet to be accepted, got {code} {body}"
        );
        settle_the_store(&router, &engine).await;

        let processed = processed_template(&router, case, row.stack).await;
        let rule_id = row.rule_id();
        let generated = processed
            .get("Resources")
            .and_then(|resources| resources.get(&rule_id))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            generated.get("Type").and_then(Value::as_str),
            Some("AWS::Events::Rule"),
            "case {case:?}: expected the processed template to declare {rule_id:?} as a rule, \
             got {processed}"
        );
        let targets = generated
            .get("Properties")
            .and_then(|properties| properties.get("Targets"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            targets.len(),
            1,
            "case {case:?}: expected {rule_id:?} to carry exactly one target, got {generated}"
        );
        assert_eq!(
            targets[0],
            row.expected_target(),
            "case {case:?}: expected the target {}, got {}",
            row.expected_target(),
            targets[0]
        );
    }
}
