// SPDX-License-Identifier: CC0-1.0

//! The level of `AWS::Lambda::EventSourceMapping` declarations a stack that wires ONE function
//! to several stream-enabled `AWS::DynamoDB::Table`s ends on.
//!
//! RULE under test: **"a resource that depends on another is scheduled only once that one has
//! finished" is the whole of the ordering a stack operation follows, so the resources of one
//! LEVEL of that relation are started together — a stack declaring several event source
//! mappings that depend on nothing of each other opens every mapping's creation before any of
//! them is reported `CREATE_COMPLETE`, so the operation costs about one coming-up window for
//! the whole mapping level however many mappings it declares — and once the stack reports
//! `CREATE_COMPLETE`, AWS Lambda itself holds every declared mapping, polling the stream of the
//! table that mapping names, with the `StartingPosition`, `BatchSize` and `MaximumRetryAttempts`
//! the declaration stated.**
//!
//! Why the mapping level and not another: an event source mapping is the one resource of such an
//! estate whose readiness is a question for the owning service rather than a span this crate
//! assumed — AWS Lambda reports a mapping `Creating` before it reports it polling
//! (`smithy_query(query="shape",shape="EventSourceMappingConfiguration")`: `State` is documented
//! as one of `Creating`, `Enabling`, `Enabled`, `Disabling`, `Disabled`, `Updating`,
//! `Deleting`) — so a walk that waited one mapping out before asking for the next would make a
//! deploy of this shape cost one window per mapping. `independent_resources_come_up_together.rs`
//! holds the same rule for a level of `AWS::DynamoDB::Table` resources, which is where the
//! observable and the reading of the event stream come from; this suite is the rule over the
//! level an estate that wires a consumer to its streams ends on, which that suite's templates
//! never declare.
//!
//! The rows differ along what the rule generalises over: HOW MANY mappings the level declares
//! (one, two, three), and — as the contrast that makes the assertion able to fail — the same
//! three mappings RELATED to one another, three levels of one mapping each, whose creations
//! therefore do not overlap.
//!
//! Nothing here waits a span of its own choosing and nothing asserts on elapsed time: the stack
//! is polled to a status no operation is in flight in, each owning service's read is looked at
//! again until the condition the case asserts holds, and the ordering is read off the instants
//! the stack's own event stream published.

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::dynamodb_table_resources::{describe_table, failure_reasons};
use crate::harness::{settled_stack_status, REGION};
use crate::hotswapped_function_code::lambda;
use crate::stack_event_timeline::{events_of, finished, scheduled};
use crate::stack_lifecycle::{
    acknowledging_iam, create_stack, describe_stack, output_value, router,
};

/// The logical ids the templates below declare the consumer and its role under.
const ROLE: &str = "ConsumerRole";
const FUNCTION: &str = "Consumer";

/// The attribute every table is keyed by.
const PARTITION_KEY: &str = "pk";

/// What every table's stream captures, which is the view type an estate diagnosing a consumer
/// declares because it is the only one whose records carry the item as it WAS.
const STREAM_VIEW_TYPE: &str = "NEW_AND_OLD_IMAGES";

/// Where every mapping starts reading (`EventSourcePosition`:
/// `TRIM_HORIZON`/`LATEST`/`AT_TIMESTAMP`), and the two bounded settings the declarations state
/// — both inside the closed ranges `EventSourceMappingConfiguration` publishes for them
/// (`BatchSize` 1..10000, `MaximumRetryAttempts` -1..10000).
const STARTING_POSITION: &str = "LATEST";
const BATCH_SIZE: i64 = 1;
const MAXIMUM_RETRY_ATTEMPTS: i64 = 3;

/// The state AWS Lambda reports a mapping it is polling the source in, which is what the stack
/// holds a mapping's creation open until.
const MAPPING_ENABLED: &str = "Enabled";

/// The status DynamoDB reports for a table that takes item calls ("You can perform read and
/// write operations only on an ACTIVE table" — the `CreateTable` doc).
const ACTIVE: &str = "ACTIVE";

/// AWS's own published execution-role policy for a function that reads a DynamoDB stream.
const DYNAMODB_EXECUTION_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AWSLambdaDynamoDBExecutionRole";

/// How long one invocation of the consumer is given. Well past what a run needs: what is under
/// test is the estate coming up, not how fast an interpreter gets through a handler.
const FUNCTION_TIMEOUT: u64 = 30;

/// The consumer the templates deploy. It is never invoked by this suite — the mappings it is the
/// target of are what the rows are about — so it only has to be a handler the function's runtime
/// accepts.
const COUNT_RECORDS: &str = r#"
def handler(event, context):
    return {"records": len(event.get("Records", []))}
"#;

/// How long a case goes on looking for a condition an owning service settles on its own, and how
/// often. A generous WALL-CLOCK bound rather than a count of reads: all it is for is that the
/// wait TERMINATES on a host that will never satisfy it.
const WAIT: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// One row: how many streamed tables the stack wires to its one consumer — which is how many
/// mappings it declares — and whether those mappings are declared RELATED to one another.
struct Row {
    case: &'static str,
    stack: &'static str,
    mappings: usize,
    /// `true` where mapping `k` is declared `DependsOn` mapping `k - 1`, so the mappings are
    /// that many levels of one mapping each rather than one level of several.
    chained: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "one mapping, the level of a single consumer trigger",
        stack: "mapping-level-one",
        mappings: 1,
        chained: false,
    },
    Row {
        case: "two mappings of one level, related to nothing of each other",
        stack: "mapping-level-two",
        mappings: 2,
        chained: false,
    },
    Row {
        case: "three mappings of one level, related to nothing of each other",
        stack: "mapping-level-three",
        mappings: 3,
        chained: false,
    },
    // The contrast: the same three mappings RELATED, so each one's creation opens only once the
    // one before it has finished and their windows cannot run together.
    Row {
        case: "three mappings in a chain, each behind the one before it",
        stack: "mapping-level-chain",
        mappings: 3,
        chained: true,
    },
];

/// The logical id of the `k`th table, and of the mapping that polls its stream.
fn table_id(k: usize) -> String {
    format!("SourceTable{k}")
}
fn mapping_id(k: usize) -> String {
    format!("SourceMapping{k}")
}

/// The template one row deploys: a stream-enabled table per declared mapping, the execution role
/// the stream reads are made as, the consumer, and one mapping per table — plus the outputs a
/// client reads the estate back through.
fn template(row: &Row) -> String {
    let mut resources = Map::new();
    for k in 0..row.mappings {
        resources.insert(
            table_id(k),
            json!({
                "Type": "AWS::DynamoDB::Table",
                "Properties": {
                    "BillingMode": "PAY_PER_REQUEST",
                    "KeySchema": [{"AttributeName": PARTITION_KEY, "KeyType": "HASH"}],
                    "AttributeDefinitions": [
                        {"AttributeName": PARTITION_KEY, "AttributeType": "S"},
                    ],
                    "StreamSpecification": {"StreamViewType": STREAM_VIEW_TYPE},
                },
            }),
        );
    }
    resources.insert(
        ROLE.to_string(),
        json!({
            "Type": "AWS::IAM::Role",
            "Properties": {
                "AssumeRolePolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Action": "sts:AssumeRole",
                        "Effect": "Allow",
                        "Principal": {"Service": "lambda.amazonaws.com"},
                    }],
                },
                "ManagedPolicyArns": [DYNAMODB_EXECUTION_POLICY],
            },
        }),
    );
    resources.insert(
        FUNCTION.to_string(),
        json!({
            "Type": "AWS::Lambda::Function",
            "Properties": {
                "Code": {"ZipFile": COUNT_RECORDS},
                "Handler": "index.handler",
                "Role": {"Fn::GetAtt": [ROLE, "Arn"]},
                "Runtime": "python3.12",
                "Timeout": FUNCTION_TIMEOUT,
            },
        }),
    );
    for k in 0..row.mappings {
        let mut declaration = json!({
            "Type": "AWS::Lambda::EventSourceMapping",
            "Properties": {
                "BatchSize": BATCH_SIZE,
                "MaximumRetryAttempts": MAXIMUM_RETRY_ATTEMPTS,
                "StartingPosition": STARTING_POSITION,
                "EventSourceArn": {"Fn::GetAtt": [table_id(k), "StreamArn"]},
                "FunctionName": {"Ref": FUNCTION},
            },
        });
        if row.chained {
            if let Some(earlier) = k.checked_sub(1) {
                declaration
                    .as_object_mut()
                    .expect("a declaration is an object")
                    .insert("DependsOn".to_string(), json!([mapping_id(earlier)]));
            }
        }
        resources.insert(mapping_id(k), declaration);
    }

    let mut outputs = Map::new();
    outputs.insert(
        "FunctionName".to_string(),
        json!({"Value": {"Ref": FUNCTION}}),
    );
    for k in 0..row.mappings {
        outputs.insert(
            format!("Table{k}Name"),
            json!({"Value": {"Ref": table_id(k)}}),
        );
        outputs.insert(
            format!("Table{k}StreamArn"),
            json!({"Value": {"Fn::GetAtt": [table_id(k), "StreamArn"]}}),
        );
        outputs.insert(
            format!("Mapping{k}Id"),
            json!({"Value": {"Ref": mapping_id(k)}}),
        );
    }

    json!({"Resources": Value::Object(resources), "Outputs": Value::Object(outputs)}).to_string()
}

/// One output of the settled stack, which every assertion below is computed from.
fn output(case: &str, described: &str, key: &str) -> String {
    output_value(described, key)
        .unwrap_or_else(|| panic!("case {case:?}: the stack published no {key} in {described}"))
}

/// The mapping AWS Lambda holds under `uuid` once it reports it in a state it POLLS the source
/// in, read the way a client reads one back.
///
/// The wait is on that condition: the stack holds a mapping's creation open until that service
/// reports it polling, so a read taken after `CREATE_COMPLETE` finds it — and on a host that
/// never gets there the look-again terminates instead of hanging.
async fn polling_mapping(case: &str, router: &MultiServiceRouter, uuid: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let answered = lambda(
            router,
            "GET",
            &format!(
                "https://lambda.{REGION}.amazonaws.com/2015-03-31/event-source-mappings/{uuid}"
            ),
            &[],
            &[],
        )
        .await;
        if answered.status == 200
            && answered.body.get("State").and_then(Value::as_str) == Some(MAPPING_ENABLED)
        {
            return answered.body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected AWS Lambda to report the mapping {uuid} in state \
             {MAPPING_ENABLED:?}, it never did; the last answer was {} {}",
            answered.status,
            answered.body
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The table DynamoDB holds under `name` once it reports it `ACTIVE`, with the same reading of a
/// wait as [`polling_mapping`].
async fn active_table(case: &str, router: &MultiServiceRouter, name: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let described = describe_table(router, name).await;
        if let Some(table) = described
            .as_ref()
            .filter(|table| table.get("TableStatus").and_then(Value::as_str) == Some(ACTIVE))
        {
            return table.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected DynamoDB to report the table {name:?} {ACTIVE}, it never \
             did; the last answer was {described:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The mappings of a stack that declares them unrelated are all started before any of them is
/// reported created, each is really held by AWS Lambda over the stream of the table it names
/// with the settings the declaration stated, and a chain of mappings instead comes up one after
/// another.
#[tokio::test]
async fn the_mapping_level_of_a_streamed_consumer_estate_comes_up_together() {
    for row in ROWS {
        let Row {
            case,
            stack,
            mappings,
            chained,
        } = row;
        let router = router();
        let (code, body) =
            create_stack(&router, stack, &template(row), &acknowledging_iam(&[])).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to be accepted, got {code} {body}"
        );
        let settled = settled_stack_status(case, &router, REGION, stack).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the estate to come up, got {settled:?} because {:?}",
            failure_reasons(&router, stack).await
        );

        let (code, described) = describe_stack(&router, stack).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the settled stack to be readable, got {code} {described}"
        );
        let function = output(case, &described, "FunctionName");

        // Every declared mapping is really held by AWS Lambda, polling the stream of the table
        // its declaration named, under the settings that declaration stated.
        for k in 0..*mappings {
            let table_name = output(case, &described, &format!("Table{k}Name"));
            let published_arn = output(case, &described, &format!("Table{k}StreamArn"));
            let uuid = output(case, &described, &format!("Mapping{k}Id"));

            let table = active_table(case, &router, &table_name).await;
            assert_eq!(
                table.get("StreamSpecification"),
                Some(&json!({"StreamEnabled": true, "StreamViewType": STREAM_VIEW_TYPE})),
                "case {case:?}: expected {}'s stream to capture {STREAM_VIEW_TYPE}, got {table}",
                table_id(k)
            );
            let minted_arn = table
                .get("LatestStreamArn")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                minted_arn, published_arn,
                "case {case:?}: expected the stack's Table{k}StreamArn to carry the ARN DynamoDB \
                 minted, got {published_arn:?} against {minted_arn:?}"
            );

            let mapping = polling_mapping(case, &router, &uuid).await;
            assert_eq!(
                mapping.get("EventSourceArn").and_then(Value::as_str),
                Some(published_arn.as_str()),
                "case {case:?}: expected {} to poll the stream of {}, got {mapping}",
                mapping_id(k),
                table_id(k)
            );
            assert_eq!(
                mapping.get("StartingPosition").and_then(Value::as_str),
                Some(STARTING_POSITION),
                "case {case:?}: expected {} to read from {STARTING_POSITION}, got {mapping}",
                mapping_id(k)
            );
            assert_eq!(
                mapping.get("BatchSize").and_then(Value::as_i64),
                Some(BATCH_SIZE),
                "case {case:?}: expected {} to carry the declared BatchSize, got {mapping}",
                mapping_id(k)
            );
            assert_eq!(
                mapping.get("MaximumRetryAttempts").and_then(Value::as_i64),
                Some(MAXIMUM_RETRY_ATTEMPTS),
                "case {case:?}: expected {} to carry the declared MaximumRetryAttempts, got \
                 {mapping}",
                mapping_id(k)
            );
            let function_arn = mapping
                .get("FunctionArn")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(
                function_arn.ends_with(&format!(":function:{function}")),
                "case {case:?}: expected {} to target the stack's own function {function:?}, got \
                 {function_arn:?}",
                mapping_id(k)
            );
        }

        // What the operation DID, read off the instants its own event stream published.
        let events = events_of(&router, stack).await;
        let opened: Vec<i128> = (0..*mappings)
            .map(|k| {
                scheduled(
                    case,
                    &events,
                    &mapping_id(k),
                    resource_status::CREATE_IN_PROGRESS,
                )
            })
            .collect();
        let completed: Vec<i128> = (0..*mappings)
            .map(|k| {
                finished(
                    case,
                    &events,
                    &mapping_id(k),
                    resource_status::CREATE_COMPLETE,
                )
            })
            .collect();

        // A mapping is scheduled only once everything it depends on has finished: the function it
        // targets, and the table whose stream it polls.
        let function_completed = finished(case, &events, FUNCTION, resource_status::CREATE_COMPLETE);
        for (k, opened_at) in opened.iter().enumerate() {
            let table_completed =
                finished(case, &events, &table_id(k), resource_status::CREATE_COMPLETE);
            assert!(
                *opened_at >= function_completed && *opened_at >= table_completed,
                "case {case:?}: expected {} to be scheduled only once the consumer and {} were \
                 reported created, got {opened_at} against {function_completed} and \
                 {table_completed}",
                mapping_id(k),
                table_id(k)
            );
        }

        if *chained {
            // The contrast: mapping k is declared behind mapping k-1, so its creation opens only
            // once that one is complete and the two windows cannot run together.
            for k in 1..*mappings {
                assert!(
                    opened[k] >= completed[k - 1],
                    "case {case:?}: {} is declared behind {}, so it must open only once that one \
                     is created, got {} against {}",
                    mapping_id(k),
                    mapping_id(k - 1),
                    opened[k],
                    completed[k - 1]
                );
            }
        } else {
            // Nothing relates the mappings, so the operation starts all of them before it reports
            // any of them created: it does not wait out one mapping's coming-up window before
            // asking AWS Lambda for the next.
            let first_completion = completed.iter().copied().min().unwrap_or_default();
            for (k, opened_at) in opened.iter().enumerate() {
                assert!(
                    *opened_at < first_completion,
                    "case {case:?}: expected {} to be started before any mapping of its own level \
                     was reported created (it opened at {opened_at}, the level's first completion \
                     is at {first_completion})",
                    mapping_id(k)
                );
            }
        }
    }
}
