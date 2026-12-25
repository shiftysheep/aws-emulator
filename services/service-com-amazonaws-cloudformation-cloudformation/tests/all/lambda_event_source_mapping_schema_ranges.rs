// SPDX-License-Identifier: CC0-1.0

//! The numbers an `AWS::Lambda::EventSourceMapping` declaration states are held to the closed
//! ranges that type's schema publishes for them — end to end over the awsQuery wire, with AWS
//! Lambda and Amazon DynamoDB mounted beside CloudFormation on the one engine the shared harness
//! builds.
//!
//! RULE under test: **a resource provider validates the declaration it is handed against its
//! type's schema BEFORE it calls the service that owns the type, so a property carrying a number
//! outside the closed range that schema publishes fails THAT resource with the schema validator's
//! own sentence naming the property's location and the bound keyword the number broke — nothing is
//! asked of the owning service and the stack rolls back — while a number the range admits, each
//! published bound included, is carried to that service, which judges it under its own rules.**
//! The sentence is quoted in the envelope every handler refusal is reported in: `Resource handler
//! returned message: "<message>" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)`.
//!
//! Why it matters: a client triaging a rolled-back deployment matches CloudFormation's
//! `Model validation failed (#/<property>: …)` form to point at the offending TEMPLATE property. A
//! reason that instead relays the owning API's parameter refusal attributes the failure to a call
//! the template never made and names the API's member spelling rather than the property, so that
//! triage cannot find what to fix.
//!
//! The rows differ along what the rule generalises over: which of the type's six bounded
//! properties states the number, which end of the range it breaks, by how much (one past it and
//! far past it), the FORM the template states it in (a JSON number and the quoted scalar a YAML
//! template gives one), whether the broken bound is positive, zero or negative, and the published
//! bounds themselves — plus the controls, each published bound, which this stage admits and the
//! owning service then answers for.
//!
//! The last test is the whole estate the report that led here describes: a stream, its consumer
//! and the trigger between them, deployed once with a factor past the ceiling (nothing reaches AWS
//! Lambda, which ends up holding no mapping at all) and once at the ceiling (the mapping is really
//! created, and that service reports the declared factor back).
//!
//! Nothing here waits out a span: every stack is polled to its terminal status, and every read of
//! the owning service is looked for again until it answers.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    create_stack, failed_resource_reason, physical_resource_id, quoted_and_class, router,
    settled_stack_status, stack_event_reasons, REGION,
};
use crate::hotswapped_function_code::lambda;
use crate::stack_lifecycle::acknowledging_iam;

/// The logical id every template here declares its mapping under.
const TRIGGER: &str = "Trigger";

/// The type under test, as a template declares it.
const EVENT_SOURCE_MAPPING: &str = "AWS::Lambda::EventSourceMapping";

/// The six bounded properties of the type.
const BATCH_SIZE: &str = "BatchSize";
const BATCHING_WINDOW: &str = "MaximumBatchingWindowInSeconds";
const RECORD_AGE: &str = "MaximumRecordAgeInSeconds";
const RETRY_ATTEMPTS: &str = "MaximumRetryAttempts";
const PARALLELIZATION_FACTOR: &str = "ParallelizationFactor";
const TUMBLING_WINDOW: &str = "TumblingWindowInSeconds";

/// The bounds that type's schema publishes for each of them, which are the `@range` AWS Lambda
/// states on the member each property is carried onto
/// (`smithy_query(query="operation",operation="CreateEventSourceMapping",
/// model_path="services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/\
/// com-amazonaws-lambda-awsgirapiservice.json")`). Source of the pairs below: the `Minimum`/
/// `Maximum` the type's entry in the "AWS resource and property types reference" publishes, which
/// the crate's own catalogue carries in
/// `state::provisioning::model_validation::BOUNDED_PROPERTIES`.
const MIN_BATCH_SIZE: i64 = 1;
const MAX_BATCH_SIZE: i64 = 10_000;
const MIN_BATCHING_WINDOW: i64 = 0;
const MAX_BATCHING_WINDOW: i64 = 300;
const MIN_RECORD_AGE: i64 = -1;
const MAX_RECORD_AGE: i64 = 604_800;
const MIN_RETRY_ATTEMPTS: i64 = -1;
const MAX_RETRY_ATTEMPTS: i64 = 10_000;
const MIN_PARALLELIZATION_FACTOR: i64 = 1;
const MAX_PARALLELIZATION_FACTOR: i64 = 10;
const MIN_TUMBLING_WINDOW: i64 = 0;
const MAX_TUMBLING_WINDOW: i64 = 900;

/// The two JSON-schema keywords a numeric range is stated with, which are the names the
/// validator's sentence carries for a value that broke one of them.
const MINIMUM_KEYWORD: &str = "minimum";
const MAXIMUM_KEYWORD: &str = "maximum";

/// The class a refused REQUEST is reported under (`HandlerErrorCode`, whose values the model
/// publishes).
const INVALID_REQUEST: &str = "InvalidRequest";

/// The opener of the sentence the schema validator states, which no answer of the OWNING service
/// ever carries: what says the declaration was stopped by the provider's model validation rather
/// than relayed from a call.
const MODEL_VALIDATION_OPENS: &str = "Model validation failed (";

/// The diagnostic the SDK appends to an exception the owning service raised, naming that service:
/// what says a declaration this stage ADMITTED really was carried to AWS Lambda.
const LAMBDA_DIAGNOSTIC: &str = "(Service: Lambda, Status Code: ";

/// The sentence the schema validator states for a property whose value is outside the bounds its
/// type's schema publishes, at the location of that property in the validated document: the
/// keyword it failed, the validator quoting no part of the value.
fn model_validation_message(property: &str, keyword: &str) -> String {
    format!(
        "Model validation failed (#/{property}: failed validation constraint for keyword \
         [{keyword}])"
    )
}

/// The event source every cheap row declares: a well-formed DynamoDB stream ARN, so what decides
/// the row is the NUMBER it states and not the shape of the source.
const DECLARED_STREAM: &str =
    "arn:aws:dynamodb:us-east-1:000000000000:table/esm-ranges/stream/2026-01-01T00:00:00.000";

/// The function every cheap row names: one this endpoint holds nothing under, so a declaration
/// this stage ADMITS is refused by AWS Lambda itself — which is the evidence the number was
/// carried to that service rather than stopped here.
const ABSENT_FUNCTION: &str = "esm-ranges-no-such-function";

/// What the stage must make of one declared number: the verdict the schema's range owes it.
#[derive(Debug)]
enum Verdict {
    /// The range admits the value, so the declaration reaches AWS Lambda.
    Admitted,
    /// The value broke one of the two bound keywords, which is what the validator names.
    Broke(&'static str),
}

/// One row: which property the declaration states, the value it states for it as the template
/// spells it, and the verdict the published range owes that value.
struct Row {
    case: &'static str,
    stack: &'static str,
    property: &'static str,
    declared: Value,
    verdict: Verdict,
}

/// A row stating its number as a JSON number, which is how a template usually spells one.
fn numeric(
    case: &'static str,
    stack: &'static str,
    property: &'static str,
    value: i64,
    verdict: Verdict,
) -> Row {
    Row {
        case,
        stack,
        property,
        declared: Value::from(value),
        verdict,
    }
}

/// A row stating the same number as the quoted scalar a YAML template gives one.
fn quoted_scalar(
    case: &'static str,
    stack: &'static str,
    property: &'static str,
    value: i64,
    verdict: Verdict,
) -> Row {
    Row {
        case,
        stack,
        property,
        declared: Value::from(value.to_string()),
        verdict,
    }
}

fn rows() -> Vec<Row> {
    vec![
        // The reported shape: a parallelization factor one past the ceiling the schema states.
        numeric(
            "a parallelization factor one past the ceiling the schema states",
            "esm-ranges-factor-one-above",
            PARALLELIZATION_FACTOR,
            MAX_PARALLELIZATION_FACTOR + 1,
            Verdict::Broke(MAXIMUM_KEYWORD),
        ),
        numeric(
            "a parallelization factor far past that ceiling",
            "esm-ranges-factor-far-above",
            PARALLELIZATION_FACTOR,
            MAX_PARALLELIZATION_FACTOR * 100,
            Verdict::Broke(MAXIMUM_KEYWORD),
        ),
        quoted_scalar(
            "the same factor past the ceiling written as a quoted scalar",
            "esm-ranges-factor-text-above",
            PARALLELIZATION_FACTOR,
            MAX_PARALLELIZATION_FACTOR + 1,
            Verdict::Broke(MAXIMUM_KEYWORD),
        ),
        numeric(
            "a parallelization factor that IS the ceiling",
            "esm-ranges-factor-at-ceiling",
            PARALLELIZATION_FACTOR,
            MAX_PARALLELIZATION_FACTOR,
            Verdict::Admitted,
        ),
        numeric(
            "a parallelization factor one below the floor the schema states",
            "esm-ranges-factor-one-below",
            PARALLELIZATION_FACTOR,
            MIN_PARALLELIZATION_FACTOR - 1,
            Verdict::Broke(MINIMUM_KEYWORD),
        ),
        numeric(
            "a parallelization factor that IS the floor",
            "esm-ranges-factor-at-floor",
            PARALLELIZATION_FACTOR,
            MIN_PARALLELIZATION_FACTOR,
            Verdict::Admitted,
        ),
        // The other five bounded properties of the same type, none of which the report cited:
        // judged at their own location and against their own bounds.
        numeric(
            "a batch one past its own ceiling",
            "esm-ranges-batch-above",
            BATCH_SIZE,
            MAX_BATCH_SIZE + 1,
            Verdict::Broke(MAXIMUM_KEYWORD),
        ),
        numeric(
            "a batch below its own floor",
            "esm-ranges-batch-below",
            BATCH_SIZE,
            MIN_BATCH_SIZE - 1,
            Verdict::Broke(MINIMUM_KEYWORD),
        ),
        numeric(
            "a batch that IS its own floor",
            "esm-ranges-batch-at-floor",
            BATCH_SIZE,
            MIN_BATCH_SIZE,
            Verdict::Admitted,
        ),
        numeric(
            "a batching window one past its own ceiling",
            "esm-ranges-window-above",
            BATCHING_WINDOW,
            MAX_BATCHING_WINDOW + 1,
            Verdict::Broke(MAXIMUM_KEYWORD),
        ),
        // A floor of ZERO, broken downwards: the bound is not positive, so a row states the
        // value one below it.
        numeric(
            "a batching window one below its own floor of zero",
            "esm-ranges-window-below",
            BATCHING_WINDOW,
            MIN_BATCHING_WINDOW - 1,
            Verdict::Broke(MINIMUM_KEYWORD),
        ),
        numeric(
            "a batching window that IS its own floor of zero",
            "esm-ranges-window-at-floor",
            BATCHING_WINDOW,
            MIN_BATCHING_WINDOW,
            Verdict::Admitted,
        ),
        numeric(
            "a record age one past its own ceiling",
            "esm-ranges-age-above",
            RECORD_AGE,
            MAX_RECORD_AGE + 1,
            Verdict::Broke(MAXIMUM_KEYWORD),
        ),
        // A NEGATIVE floor: the sentinel the member publishes for an infinite age is itself the
        // floor, so one below it is outside the range.
        numeric(
            "a record age one below its own negative floor",
            "esm-ranges-age-below",
            RECORD_AGE,
            MIN_RECORD_AGE - 1,
            Verdict::Broke(MINIMUM_KEYWORD),
        ),
        numeric(
            "a record age that IS its own negative floor",
            "esm-ranges-age-at-floor",
            RECORD_AGE,
            MIN_RECORD_AGE,
            Verdict::Admitted,
        ),
        numeric(
            "a retry count one past its own ceiling",
            "esm-ranges-retries-above",
            RETRY_ATTEMPTS,
            MAX_RETRY_ATTEMPTS + 1,
            Verdict::Broke(MAXIMUM_KEYWORD),
        ),
        numeric(
            "a retry count one below its own negative floor",
            "esm-ranges-retries-below",
            RETRY_ATTEMPTS,
            MIN_RETRY_ATTEMPTS - 1,
            Verdict::Broke(MINIMUM_KEYWORD),
        ),
        numeric(
            "a tumbling window one past its own ceiling",
            "esm-ranges-tumbling-above",
            TUMBLING_WINDOW,
            MAX_TUMBLING_WINDOW + 1,
            Verdict::Broke(MAXIMUM_KEYWORD),
        ),
        numeric(
            "a tumbling window that IS its own ceiling",
            "esm-ranges-tumbling-at-ceiling",
            TUMBLING_WINDOW,
            MAX_TUMBLING_WINDOW,
            Verdict::Admitted,
        ),
        numeric(
            "a tumbling window one below its own floor of zero",
            "esm-ranges-tumbling-below",
            TUMBLING_WINDOW,
            MIN_TUMBLING_WINDOW - 1,
            Verdict::Broke(MINIMUM_KEYWORD),
        ),
    ]
}

/// The template one row deploys: ONE mapping, stating the row's number beside the two properties
/// the type requires a value for, so the only thing that can decide the row is that number.
fn template(row: &Row) -> String {
    let mut properties = json!({
        "FunctionName": ABSENT_FUNCTION,
        "EventSourceArn": DECLARED_STREAM,
        "StartingPosition": "TRIM_HORIZON",
    });
    properties
        .as_object_mut()
        .expect("the declared properties are an object")
        .insert(row.property.to_string(), row.declared.clone());
    json!({
        "Resources": {TRIGGER: {"Type": EVENT_SOURCE_MAPPING, "Properties": properties}},
    })
    .to_string()
}

#[tokio::test]
async fn a_mapping_number_outside_its_schemas_range_fails_before_lambda_is_called() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let (code, created) = create_stack(&router, row.stack, &template(&row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} with body {created}"
        );

        // Either way the stack rolls back: a broken bound fails the resource here, and a number
        // the range admits is carried to AWS Lambda, which holds no function under the declared
        // name and refuses the create.
        let settled = settled_stack_status(case, &router, REGION, row.stack).await;
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the refused create to roll back, got {settled:?} with {:?}",
            stack_event_reasons(&router, REGION, row.stack).await
        );
        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            row.stack,
            TRIGGER,
            resource_status::CREATE_FAILED,
        )
        .await;
        let (quoted, class) = quoted_and_class(case, &reason);

        match row.verdict {
            Verdict::Broke(keyword) => {
                let expected = model_validation_message(row.property, keyword);
                assert_eq!(
                    quoted, expected,
                    "case {case:?}: expected the provider's message {expected:?}, got {quoted:?}"
                );
                assert_eq!(
                    class, INVALID_REQUEST,
                    "case {case:?}: expected the {INVALID_REQUEST} class, got {class:?} in \
                     {reason:?}"
                );
                // Nothing was asked of the owning service, so no answer of its SDK is in the
                // reason at all.
                assert!(
                    !quoted.contains(LAMBDA_DIAGNOSTIC),
                    "case {case:?}: expected no call to the owning service, got {quoted:?}"
                );
            }
            Verdict::Admitted => {
                assert!(
                    !quoted.contains(MODEL_VALIDATION_OPENS),
                    "case {case:?}: expected a number the published range admits to pass this \
                     stage, got {quoted:?}"
                );
                assert!(
                    quoted.contains(LAMBDA_DIAGNOSTIC),
                    "case {case:?}: expected the declaration to reach the owning service, got \
                     {quoted:?}"
                );
            }
        }
    }
}

/// The logical ids the end-to-end estate declares: the streamed table, the consumer's execution
/// role and the consumer itself, beside the mapping every row declares.
const SOURCE: &str = "Source";
const ROLE: &str = "Role";
const WORKER: &str = "Worker";

/// The partition key the source table is declared with.
const PARTITION_KEY: &str = "pk";

/// The handler the consumer is deployed with: the mapping under test never fires, so the source
/// only has to be a function AWS Lambda accepts.
const HANDLER_SOURCE: &str = "def handler(event, context):\n    return {}\n";

/// The stream reads a mapping's own poller makes, which is the grant a role consuming a table's
/// stream is written.
const GRANT_STREAM_READ: &[&str] = &[
    "dynamodb:DescribeStream",
    "dynamodb:GetRecords",
    "dynamodb:GetShardIterator",
    "dynamodb:ListStreams",
];

/// The whole estate the report that led here describes, with `factor` as the mapping's declared
/// `ParallelizationFactor`.
fn estate_template(factor: i64) -> String {
    json!({
        "Resources": {
            SOURCE: {
                "Type": "AWS::DynamoDB::Table",
                "Properties": {
                    "KeySchema": [{"AttributeName": PARTITION_KEY, "KeyType": "HASH"}],
                    "AttributeDefinitions": [
                        {"AttributeName": PARTITION_KEY, "AttributeType": "S"},
                    ],
                    "BillingMode": "PAY_PER_REQUEST",
                    "StreamSpecification": {"StreamViewType": "NEW_AND_OLD_IMAGES"},
                },
            },
            ROLE: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "lambda.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "read-the-stream",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": GRANT_STREAM_READ,
                                "Resource": "*",
                            }],
                        },
                    }],
                },
            },
            WORKER: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": {"Fn::GetAtt": [ROLE, "Arn"]},
                    "Code": {"ZipFile": HANDLER_SOURCE},
                },
            },
            TRIGGER: {
                "Type": EVENT_SOURCE_MAPPING,
                "Properties": {
                    "FunctionName": {"Ref": WORKER},
                    "EventSourceArn": {"Fn::GetAtt": [SOURCE, "StreamArn"]},
                    "StartingPosition": "TRIM_HORIZON",
                    "BatchSize": 1,
                    "ParallelizationFactor": factor,
                },
            },
        },
    })
    .to_string()
}

/// Every mapping AWS Lambda holds for this account, read over that service's own wire.
async fn held_mappings(router: &MultiServiceRouter) -> Vec<Value> {
    let answer = lambda(
        router,
        "GET",
        &format!("https://lambda.{REGION}.amazonaws.com/2015-03-31/event-source-mappings"),
        &[],
        &[],
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "expected AWS Lambda to list its mappings, got {} with {}",
        answer.status, answer.body
    );
    answer
        .body
        .get("EventSourceMappings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

#[tokio::test]
async fn a_stream_trigger_past_the_ceiling_attaches_nothing_and_one_at_it_attaches() {
    let router = router();

    // 1. A factor past the published ceiling: the trigger fails with the validator's own
    //    sentence, the stack rolls back, and AWS Lambda ends up holding no mapping at all —
    //    nothing of the declaration was ever asked of it.
    let case = "a stream trigger whose factor is one past the published ceiling";
    let stack = "esm-ranges-estate-above";
    let (code, created) = create_stack(
        &router,
        stack,
        &estate_template(MAX_PARALLELIZATION_FACTOR + 1),
        &acknowledging_iam(&[]),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} with body {created}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::ROLLBACK_COMPLETE,
        "case {case:?}: expected the refused create to roll back, got {settled:?} with {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );
    let reason = failed_resource_reason(
        case,
        &router,
        REGION,
        stack,
        TRIGGER,
        resource_status::CREATE_FAILED,
    )
    .await;
    let (quoted, class) = quoted_and_class(case, &reason);
    let expected = model_validation_message(PARALLELIZATION_FACTOR, MAXIMUM_KEYWORD);
    assert_eq!(
        quoted, expected,
        "case {case:?}: expected the provider's message {expected:?}, got {quoted:?}"
    );
    assert_eq!(
        class, INVALID_REQUEST,
        "case {case:?}: expected the {INVALID_REQUEST} class, got {class:?} in {reason:?}"
    );
    let held = held_mappings(&router).await;
    assert!(
        held.is_empty(),
        "case {case:?}: expected AWS Lambda to hold no mapping, got {held:?}"
    );

    // 2. The same estate at the ceiling deploys, and the mapping AWS Lambda minted carries the
    //    declared factor — read back through that service's own wire, by the id the stack
    //    published.
    let case = "the same stream trigger whose factor IS the published ceiling";
    let stack = "esm-ranges-estate-at-ceiling";
    let (code, created) = create_stack(
        &router,
        stack,
        &estate_template(MAX_PARALLELIZATION_FACTOR),
        &acknowledging_iam(&[]),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} with body {created}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the estate to deploy, got {settled:?} with {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );
    let uuid = physical_resource_id(&router, case, stack, TRIGGER).await;
    let held = held_mappings(&router).await;
    let mapping = held
        .iter()
        .find(|mapping| mapping.get("UUID").and_then(Value::as_str) == Some(uuid.as_str()))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected AWS Lambda to hold the mapping {uuid}, got {held:?}")
        });
    assert_eq!(
        mapping.get(PARALLELIZATION_FACTOR).and_then(Value::as_i64),
        Some(MAX_PARALLELIZATION_FACTOR),
        "case {case:?}: expected the declared factor on the mapping AWS Lambda minted, got \
         {mapping}"
    );
}
