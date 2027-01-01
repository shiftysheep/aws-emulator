// SPDX-License-Identifier: CC0-1.0

//! What the QUERY and the AGGREGATE reads answer about the resources a RUNNING
//! configuration recorder discovered in the services that own them.
//!
//! The rule pinned here: while a configuration recorder is recording, every resource of a
//! type its recording group covers that the account holds is admitted to ONE inventory of
//! configuration items, and every read Config serves over that inventory projects it rather
//! than answering an empty list. So a Config query answers a row per matched resource and
//! its aggregate functions count those same rows — `COUNT(*)` over a resource type agrees
//! with what the discovered-resource read lists for that type — and a configuration
//! aggregator whose aggregation source takes in this account and Region aggregates that
//! same inventory, so each aggregate read resolves a resource the local recorder
//! discovered: the aggregate listing lists it, the resource counts count it, an aggregate
//! query answers it as a row, and the single and batch aggregate reads report its
//! configuration item. An identifier the account recorded nothing for is the other answer a
//! client has to be able to tell apart: the batch read reports it under
//! `UnprocessedResourceIdentifiers`, and the single read is refused
//! `ResourceNotDiscoveredException`.
//!
//! No row below writes a configuration item through Config's own API: every row, count and
//! item asserted on exists because the recorder observed a resource through the API of the
//! service that owns it. Config, Amazon S3 and Amazon SQS are mounted on ONE engine, reusing
//! the harness `config_recorded_resource_compliance` builds, so a resource created in its
//! own service is there to be observed.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::config_recorded_resource_compliance::{Emulator, ACCOUNT_ID, REGION};

/// The resource type Config records an Amazon S3 general purpose bucket under, and the one
/// it records an Amazon SQS queue under — entries of
/// `com.amazonaws.configservice#ResourceType`, from
/// `smithy_query(query="shape", shape="ResourceType")`.
const BUCKET_RESOURCE_TYPE: &str = "AWS::S3::Bucket";
/// See [`BUCKET_RESOURCE_TYPE`].
const QUEUE_RESOURCE_TYPE: &str = "AWS::SQS::Queue";
/// See [`BUCKET_RESOURCE_TYPE`]: an entry the account holds no resource of, for the rows
/// that ask about a type nothing was created for.
const EC2_VOLUME_RESOURCE_TYPE: &str = "AWS::EC2::Volume";

/// The buckets every case is read over, named so their resource ids sort in the order the
/// reads report them in.
const ALPHA: &str = "inventory-alpha";
/// See [`ALPHA`].
const BETA: &str = "inventory-beta";
/// A bucket name nothing creates, for the rows that name a resource the account never held.
const ABSENT: &str = "inventory-absent";

/// The queue one case creates, which is what puts a SECOND recorded resource type in the
/// inventory the queries group over.
const QUEUE_NAME: &str = "inventory-queue";

/// The aggregator every aggregate read below is made against. Matches
/// `ConfigurationAggregatorName`'s `^[\w\-]+$` pattern.
const AGGREGATOR: &str = "this-accounts-sources";

/// The published `ResourceCountGroupKey` values, from
/// `smithy_query(query="shape", shape="ResourceCountGroupKey")`, each paired with what it
/// names the one group this store's resources fall in — so the counts are pinned on every
/// key the model publishes rather than only the one the issue cited.
const GROUP_BY_RESOURCE_TYPE: &str = "RESOURCE_TYPE";
/// See [`GROUP_BY_RESOURCE_TYPE`].
const GROUP_BY_ACCOUNT_ID: &str = "ACCOUNT_ID";
/// See [`GROUP_BY_RESOURCE_TYPE`].
const GROUP_BY_AWS_REGION: &str = "AWS_REGION";

/// The operations under test.
const SELECT: &str = "SelectResourceConfig";
/// See [`SELECT`].
const SELECT_AGGREGATE: &str = "SelectAggregateResourceConfig";
/// See [`SELECT`].
const AGGREGATE_LISTING: &str = "ListAggregateDiscoveredResources";
/// See [`SELECT`].
const AGGREGATE_COUNTS: &str = "GetAggregateDiscoveredResourceCounts";
/// See [`SELECT`].
const AGGREGATE_ITEM: &str = "GetAggregateResourceConfig";
/// See [`SELECT`].
const AGGREGATE_BATCH: &str = "BatchGetAggregateResourceConfig";

/// The error an aggregate read of ONE resource answers for an identifier the aggregator
/// holds no current configuration item for (`GetAggregateResourceConfig` models it).
const NOT_DISCOVERED: &str = "ResourceNotDiscoveredException";

/// How long a poll waits for the recording pass the clock owes. A pass falls due a fraction
/// of a second after the call that makes it due, so this is many passes' worth of slack: the
/// wait ends on the CONDITION, and the budget is only there so a wedged emulator fails
/// instead of hanging.
const CONVERGENCE_BUDGET: Duration = Duration::from_secs(120);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The resource ids `ListDiscoveredResources` reports for `resource_type`, sorted, which is
/// the inventory every read below projects.
async fn discovered_ids(emulator: &Emulator, resource_type: &str) -> Vec<String> {
    let body = emulator
        .config(
            "ListDiscoveredResources",
            &json!({ "resourceType": resource_type }),
        )
        .await;
    let mut ids: Vec<String> = body["resourceIdentifiers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|identifier| identifier["resourceId"].as_str().map(ToString::to_string))
        .collect();
    ids.sort();
    ids
}

/// Wait until the account's own discovered-resource read reports exactly `wanted` for
/// `resource_type`.
async fn await_discovered(case: &str, emulator: &Emulator, resource_type: &str, wanted: &[&str]) {
    let mut wanted: Vec<&str> = wanted.to_vec();
    wanted.sort_unstable();
    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    loop {
        let reported = discovered_ids(emulator, resource_type).await;
        if reported.iter().map(String::as_str).collect::<Vec<&str>>() == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the recorder to discover {wanted:?} of \
             {resource_type}, got {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The results of a select response, each parsed back out of the JSON document it is.
fn results(case: &str, body: &Value) -> Vec<Value> {
    body["Results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected Results, got {body}"))
        .iter()
        .map(|result| {
            let text = result
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a result is a JSON document, got {body}"));
            serde_json::from_str::<Value>(text)
                .unwrap_or_else(|_| panic!("case {case:?}: a result parses as JSON, got {text:?}"))
        })
        .collect()
}

/// The fields `QueryInfo` names as the ones the query selected.
fn select_fields(case: &str, body: &Value) -> Vec<String> {
    body["QueryInfo"]["SelectFields"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected QueryInfo.SelectFields, got {body}"))
        .iter()
        .map(|field| field["Name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Run `operation` with `request` until its results are exactly `expected`, and answer the
/// response that was.
///
/// What is waited for is the recording pass the recorder owes, never a value: the assertion
/// that fails at the deadline names the rows the query did answer.
async fn await_results(
    case: &str,
    emulator: &Emulator,
    operation: &str,
    request: &Value,
    expected: &Value,
) -> Value {
    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    loop {
        let body = emulator.config(operation, request).await;
        let answered = results(case, &body);
        if Value::Array(answered.clone()) == *expected {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {operation} must answer {expected}, got {answered:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create the queue `name` through Amazon SQS' own API and answer its url, which is the
/// resource id Config records a queue under.
async fn create_queue(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .sqs("CreateQueue", &json!({ "QueueName": name }))
        .await;
    created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue must answer a QueueUrl, got {created}"))
        .to_string()
}

/// The aggregate resource identifier naming the bucket `resource_id` of this store's source.
fn bucket_identifier(resource_id: &str) -> Value {
    json!({
        "SourceAccountId": ACCOUNT_ID,
        "SourceRegion": REGION,
        "ResourceId": resource_id,
        "ResourceType": BUCKET_RESOURCE_TYPE,
    })
}

/// Create [`AGGREGATOR`] over this account in this Region — the source the local recorder's
/// own inventory belongs to.
async fn put_local_aggregator(emulator: &Emulator) {
    emulator
        .config(
            "PutConfigurationAggregator",
            &json!({
                "ConfigurationAggregatorName": AGGREGATOR,
                "AccountAggregationSources": [{
                    "AccountIds": [ACCOUNT_ID],
                    "AwsRegions": [REGION],
                }],
            }),
        )
        .await;
}

#[tokio::test]
async fn a_config_query_answers_the_inventory_the_recorder_wrote() {
    let emulator = Emulator::new();
    emulator.recording().await;

    // Every resource below is created through the OWNING service's API. Config is told
    // nothing about any of them.
    emulator.create_bucket(ALPHA, &[]).await;
    emulator.create_bucket(BETA, &[]).await;
    let queue_url = create_queue(&emulator, QUEUE_NAME).await;

    await_discovered(
        "the account's buckets",
        &emulator,
        BUCKET_RESOURCE_TYPE,
        &[ALPHA, BETA],
    )
    .await;
    await_discovered(
        "the account's queues",
        &emulator,
        QUEUE_RESOURCE_TYPE,
        &[queue_url.as_str()],
    )
    .await;

    // The rows differ along what the rule generalises over: which property the query
    // selects, how many resource types it matches, whether it aggregates, whether it
    // groups, and whether it matches many resources, several types or none at all. Each
    // row carries the fields `QueryInfo` must name as the ones it selected.
    let cases: [(&str, String, Value, &[&str]); 6] = [
        (
            "one property of one recorded type",
            format!("SELECT resourceId WHERE resourceType = '{BUCKET_RESOURCE_TYPE}'"),
            json!([{ "resourceId": ALPHA }, { "resourceId": BETA }]),
            &["resourceId"],
        ),
        (
            "two properties over both recorded types",
            format!(
                "SELECT resourceId, resourceType WHERE resourceType IN \
                 ('{BUCKET_RESOURCE_TYPE}', '{QUEUE_RESOURCE_TYPE}')"
            ),
            json!([
                { "resourceId": ALPHA, "resourceType": BUCKET_RESOURCE_TYPE },
                { "resourceId": BETA, "resourceType": BUCKET_RESOURCE_TYPE },
                { "resourceId": queue_url, "resourceType": QUEUE_RESOURCE_TYPE },
            ]),
            &["resourceId", "resourceType"],
        ),
        (
            "the count of the resources of one type",
            format!("SELECT COUNT(*) WHERE resourceType = '{BUCKET_RESOURCE_TYPE}'"),
            json!([{ "COUNT(*)": 2 }]),
            &["COUNT(*)"],
        ),
        (
            "the count of the resources of the other type",
            format!("SELECT COUNT(*) WHERE resourceType = '{QUEUE_RESOURCE_TYPE}'"),
            json!([{ "COUNT(*)": 1 }]),
            &["COUNT(*)"],
        ),
        (
            "the count grouped by resource type",
            "SELECT resourceType, COUNT(*) GROUP BY resourceType".to_string(),
            json!([
                { "resourceType": BUCKET_RESOURCE_TYPE, "COUNT(*)": 2 },
                { "resourceType": QUEUE_RESOURCE_TYPE, "COUNT(*)": 1 },
            ]),
            &["resourceType", "COUNT(*)"],
        ),
        (
            "the count of a type the account holds nothing of",
            format!("SELECT COUNT(*) WHERE resourceType = '{EC2_VOLUME_RESOURCE_TYPE}'"),
            json!([{ "COUNT(*)": 0 }]),
            &["COUNT(*)"],
        ),
    ];

    for (case, expression, expected, selected) in cases {
        let request = json!({ "Expression": expression });
        let body = await_results(case, &emulator, SELECT, &request, &expected).await;

        // The query is a REPORT: running it again answers the same rows.
        let again = emulator.config(SELECT, &request).await;
        assert_eq!(
            results(case, &again),
            results(case, &body),
            "case {case:?}: a second run of {expression:?} must answer the same rows, \
             got {again}"
        );

        // `QueryInfo` names the fields the query selected, aggregate functions included.
        assert_eq!(
            select_fields(case, &body),
            selected,
            "case {case:?}: QueryInfo must name the fields {selected:?} the query \
             selected, got {body}"
        );
    }

    // What `COUNT(*)` counts is what the discovered-resource read lists: the aggregate and
    // the listing are two projections of ONE inventory, so a client can reconcile them.
    for resource_type in [BUCKET_RESOURCE_TYPE, QUEUE_RESOURCE_TYPE] {
        let case = format!("COUNT(*) agrees with the listing of {resource_type}");
        let listed = discovered_ids(&emulator, resource_type).await;
        let body = emulator
            .config(
                SELECT,
                &json!({
                    "Expression": format!(
                        "SELECT COUNT(*) WHERE resourceType = '{resource_type}'"
                    ),
                }),
            )
            .await;
        let counted = results(&case, &body)
            .first()
            .and_then(|row| row["COUNT(*)"].as_i64())
            .unwrap_or_else(|| panic!("case {case:?}: expected a COUNT(*) row, got {body}"));
        assert_eq!(
            usize::try_from(counted).unwrap_or_default(),
            listed.len(),
            "case {case:?}: COUNT(*) must count the resources the listing reports \
             ({listed:?}), got {counted}"
        );
    }
}

#[tokio::test]
async fn every_aggregate_read_resolves_a_resource_the_local_recorder_discovered() {
    let emulator = Emulator::new();
    emulator.recording().await;

    emulator.create_bucket(ALPHA, &[]).await;
    emulator.create_bucket(BETA, &[]).await;
    await_discovered(
        "the account's buckets",
        &emulator,
        BUCKET_RESOURCE_TYPE,
        &[ALPHA, BETA],
    )
    .await;

    put_local_aggregator(&emulator).await;

    // The aggregate LISTING projects the local inventory under the source it was recorded
    // in.
    let listed = emulator
        .config(
            AGGREGATE_LISTING,
            &json!({
                "ConfigurationAggregatorName": AGGREGATOR,
                "ResourceType": BUCKET_RESOURCE_TYPE,
            }),
        )
        .await;
    let listed_ids: Vec<&str> = listed["ResourceIdentifiers"]
        .as_array()
        .unwrap_or_else(|| panic!("expected ResourceIdentifiers, got {listed}"))
        .iter()
        .map(|identifier| identifier["ResourceId"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        listed_ids,
        vec![ALPHA, BETA],
        "the aggregator must list the buckets the local recorder discovered, got {listed}"
    );

    // The resource COUNTS count the same resources, under whichever key the request groups
    // them by: this store stands for one account in one Region, so those two keys name one
    // group each, while the resource-type key names one group per recorded type.
    let count_cases: [(&str, &str, &str, i64); 3] = [
        (
            "grouped by resource type",
            GROUP_BY_RESOURCE_TYPE,
            BUCKET_RESOURCE_TYPE,
            2,
        ),
        (
            "grouped by source account",
            GROUP_BY_ACCOUNT_ID,
            ACCOUNT_ID,
            2,
        ),
        ("grouped by source Region", GROUP_BY_AWS_REGION, REGION, 2),
    ];
    for (case, group_by_key, group_name, resource_count) in count_cases {
        let body = emulator
            .config(
                AGGREGATE_COUNTS,
                &json!({
                    "ConfigurationAggregatorName": AGGREGATOR,
                    "GroupByKey": group_by_key,
                    "Filters": { "ResourceType": BUCKET_RESOURCE_TYPE },
                }),
            )
            .await;
        assert_eq!(
            (
                body["TotalDiscoveredResources"].as_i64(),
                body["GroupByKey"].as_str(),
                body["GroupedResourceCounts"].clone(),
            ),
            (
                Some(resource_count),
                Some(group_by_key),
                json!([{ "GroupName": group_name, "ResourceCount": resource_count }]),
            ),
            "case {case:?}: the counts must count the discovered buckets, got {body}"
        );
    }

    // An aggregate QUERY answers the same resources as rows.
    await_results(
        "an aggregate query over the recorded buckets",
        &emulator,
        SELECT_AGGREGATE,
        &json!({
            "ConfigurationAggregatorName": AGGREGATOR,
            "Expression": format!(
                "SELECT resourceId WHERE resourceType = '{BUCKET_RESOURCE_TYPE}'"
            ),
        }),
        &json!([{ "resourceId": ALPHA }, { "resourceId": BETA }]),
    )
    .await;

    // The single read resolves each discovered resource to its configuration item, and the
    // batch read answers the discovered identifiers and reports the one the account
    // recorded nothing for as unprocessed.
    for resource_id in [ALPHA, BETA] {
        let body = emulator
            .config(
                AGGREGATE_ITEM,
                &json!({
                    "ConfigurationAggregatorName": AGGREGATOR,
                    "ResourceIdentifier": bucket_identifier(resource_id),
                }),
            )
            .await;
        let item = &body["ConfigurationItem"];
        assert_eq!(
            (
                item["resourceType"].as_str(),
                item["resourceId"].as_str(),
                item["resourceName"].as_str(),
                item["accountId"].as_str(),
                item["awsRegion"].as_str(),
            ),
            (
                Some(BUCKET_RESOURCE_TYPE),
                Some(resource_id),
                Some(resource_id),
                Some(ACCOUNT_ID),
                Some(REGION),
            ),
            "case {resource_id:?}: the aggregate read must report the configuration item \
             the recorder captured, got {body}"
        );
    }

    let batched = emulator
        .config(
            AGGREGATE_BATCH,
            &json!({
                "ConfigurationAggregatorName": AGGREGATOR,
                "ResourceIdentifiers": [
                    bucket_identifier(ALPHA),
                    bucket_identifier(ABSENT),
                    bucket_identifier(BETA),
                ],
            }),
        )
        .await;
    let answered: Vec<&str> = batched["BaseConfigurationItems"]
        .as_array()
        .unwrap_or_else(|| panic!("expected BaseConfigurationItems, got {batched}"))
        .iter()
        .map(|item| item["resourceId"].as_str().unwrap_or_default())
        .collect();
    let unprocessed: Vec<&str> = batched["UnprocessedResourceIdentifiers"]
        .as_array()
        .unwrap_or_else(|| panic!("expected UnprocessedResourceIdentifiers, got {batched}"))
        .iter()
        .map(|identifier| identifier["ResourceId"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        (answered, unprocessed),
        (vec![ALPHA, BETA], vec![ABSENT]),
        "the batch read must answer the discovered buckets and report the one the account \
         never held as unprocessed, got {batched}"
    );

    // The single read has no item to answer that identifier with, so it refuses rather
    // than reporting nothing.
    let (status, code) = emulator
        .refused(
            AGGREGATE_ITEM,
            &json!({
                "ConfigurationAggregatorName": AGGREGATOR,
                "ResourceIdentifier": bucket_identifier(ABSENT),
            }),
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, NOT_DISCOVERED),
        "a resource the account recorded nothing for must be refused 400 \
         {NOT_DISCOVERED}, got {status} {code}"
    );
}
