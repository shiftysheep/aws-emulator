// SPDX-License-Identifier: CC0-1.0

//! What a tag write touches in the STORE, and what it leaves alone.
//!
//! RULE: a tag write edits the tag list of the one record its `resourceArn` addresses —
//! the same record every other read of that resource reports from — and nothing else the
//! store holds.
//!
//! This suite seeds the store DIRECTLY and compares it before and after, which is what a
//! test inside the crate can do and a test over the wire cannot: the same rule as seen by
//! a client is `tests/all/dataset_group_lifecycle/tag_writes.rs`.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ops::types::Tag;
use crate::state::{service_state, DatasetGroupRecord};

/// The region the request's SigV4 credential scope names.
const REGION: &str = "us-east-1";

/// A dataset group record the store holds, carrying `tags`.
fn seeded_group(arn: &str, tags: Vec<Tag>) -> DatasetGroupRecord {
    let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    DatasetGroupRecord {
        name: "seeded-group".to_string(),
        dataset_group_arn: arn.to_string(),
        region: REGION.to_string(),
        role_arn: None,
        kms_key_arn: None,
        domain: None,
        creation_date_time: created_at,
        last_updated_date_time: created_at,
        active_at: created_at,
        tags,
    }
}

/// A tag, as the record holds it.
fn tag(key: &str, value: &str) -> Tag {
    Tag {
        tag_key: key.to_string(),
        tag_value: value.to_string(),
    }
}

/// Call `operation` with `body` through the production router.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
                 /personalize/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A tag write edits the tag list of the record it addresses and leaves every other record
/// exactly as it found it — including a record whose ARN the written one is a prefix of.
#[tokio::test]
async fn a_tag_write_touches_only_the_record_its_arn_addresses() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite drives unsigned requests, so signature verification is off; the
    // `Authorization` header is still what routes the request and names the region.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));

    let written = format!("arn:aws:personalize:{REGION}:000000000000:dataset-group/seeded");
    // A second record whose ARN the first one is a PREFIX of, so a write addressed to one
    // cannot be seen to land on the other.
    let untouched = format!("{written}-two");
    {
        let state = service_state(&*engine).expect("the shared engine holds this state");
        let mut state = state.lock();
        state.dataset_groups.insert(
            written.clone(),
            seeded_group(&written, vec![tag("env", "seeded"), tag("team", "recs")]),
        );
        state.dataset_groups.insert(
            untouched.clone(),
            seeded_group(&untouched, vec![tag("env", "seeded")]),
        );
    }

    /// What the store holds for `arn`, as the record itself records it.
    fn snapshot(engine: &engine::InMemoryEngine, arn: &str) -> String {
        let state = service_state(engine).expect("the shared engine holds this state");
        let state = state.lock();
        format!("{:?}", state.dataset_groups.get(arn))
    }

    let before = snapshot(&engine, &untouched);

    // The rows are a sequence: each write is applied to the state the one before it left.
    let rows: Vec<(&str, &str, Value, Vec<Tag>)> = vec![
        (
            "an upsert that re-values a held key and adds one",
            "TagResource",
            json!({
                "resourceArn": &written,
                "tags": [
                    { "tagKey": "env", "tagValue": "written" },
                    { "tagKey": "cost-center", "tagValue": "4100" },
                ],
            }),
            vec![
                tag("env", "written"),
                tag("team", "recs"),
                tag("cost-center", "4100"),
            ],
        ),
        (
            "a removal of the key the upsert re-valued",
            "UntagResource",
            json!({ "resourceArn": &written, "tagKeys": ["env"] }),
            vec![tag("team", "recs"), tag("cost-center", "4100")],
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, answered) = call(&router, operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200, got {status} {answered:?}"
        );

        // The write landed on the RECORD, so the store itself carries it.
        let held = {
            let state = service_state(&*engine).expect("the shared engine holds this state");
            let state = state.lock();
            state
                .dataset_groups
                .get(&written)
                .expect("the seeded group is still held")
                .tags
                .clone()
        };
        let held_pairs: Vec<(&str, &str)> = held
            .iter()
            .map(|tag| (tag.tag_key.as_str(), tag.tag_value.as_str()))
            .collect();
        let expected_pairs: Vec<(&str, &str)> = expected
            .iter()
            .map(|tag| (tag.tag_key.as_str(), tag.tag_value.as_str()))
            .collect();
        assert_eq!(
            held_pairs, expected_pairs,
            "case {case:?}: expected the record to hold the written set, got {held_pairs:?}"
        );

        // And the listing reports exactly what the record holds.
        let (status, listed) = call(
            &router,
            "ListTagsForResource",
            json!({ "resourceArn": &written }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListTagsForResource to answer 200, got {status} \
             {listed:?}"
        );
        let reported = Value::Array(
            held.iter()
                .map(|tag| json!({ "tagKey": tag.tag_key, "tagValue": tag.tag_value }))
                .collect(),
        );
        assert_eq!(
            listed["tags"], reported,
            "case {case:?}: expected the listing to report the record's own tags, got \
             {listed:?}"
        );

        assert_eq!(
            snapshot(&engine, &untouched),
            before,
            "case {case:?}: a write addressed to one record must leave every other one as \
             it found it"
        );
    }
}
