// SPDX-License-Identifier: CC0-1.0

//! The ceiling on the USER-tag set a request leaves on a resource, over the wire.
//!
//! The rule under test: a request whose resultant user-tag set — the tags a resource
//! already carries merged with the ones the request submits, counted as a SET — would hold
//! more than 50 user tags is refused HTTP 400 `ValidationException` with the tagging front
//! end's fixed sentence, and leaves the resource, and the store, exactly as they were.
//! Every operation that can GROW a resource's tag set is held to it: the submission that
//! mints a resource with creation tags, and the edit that adds tags to one.
//!
//! That ceiling is independent of the modelled `TagList` bound (`@length(min: 0, max: 200)`,
//! `smithy_query` shape `TagList`), which bounds the LIST one request carries and is
//! enforced by the framework's boundary walk: a list past 200 is refused on the collection
//! member, a resultant set past 50 on the ceiling, and a list of 200 elements naming only
//! 50 distinct keys is past neither.
//!
//! The rows span what the rule generalises over: how many tags the request carries, how
//! many DISTINCT keys those are, how many the resource already carries, whether a
//! submitted key adds a tag or overwrites one, and which operation carries them — with the
//! ceiling itself read from both sides and one past it, and the modelled list bound read
//! beside it.

use serde_json::{json, Value};

use crate::support::{call, tag_key_router, tag_keys, PROFILE_ARN, PROJECT_ARN};

/// The most user tags a resource's resultant tag set may hold.
///
/// SOURCE: the AWS tagging front end's ceiling, which this service's model does not state
/// (the modelled `TagList` bound is [`MODELLED_LIST_MAX`]). Spelled out here rather than
/// read from the crate, so a wrong constant in the implementation cannot make this pass.
const MAX_USER_TAGS: usize = 50;

/// The modelled `TagList` bound (`smithy_query` shape `TagList`, `@length(min: 0, max:
/// 200)`): the most ELEMENTS one request's list may hold.
const MODELLED_LIST_MAX: usize = 200;

/// The sentence a request past [`MAX_USER_TAGS`] is refused with: entirely fixed text,
/// carrying nothing from the request or from state.
const CEILING_MESSAGE: &str =
    "Error processing tags: The resultant tag set must not have more than 50 user tags.";

/// The refusal a list longer than [`MODELLED_LIST_MAX`] earns from the boundary walk,
/// which names the COLLECTION member rather than the ceiling.
fn list_bound_message() -> String {
    format!(
        "1 validation error detected: Value at 'tags' failed to satisfy constraint: \
         Member must have length less than or equal to {MODELLED_LIST_MAX}"
    )
}

/// `count` tags whose keys are all distinct.
fn distinct_tags(count: usize) -> Vec<Value> {
    (0..count)
        .map(|i| json!({"key": format!("key{i:03}"), "value": format!("value{i:03}")}))
        .collect()
}

/// A list of `count` elements naming only `distinct` different keys, so the resultant SET
/// is the smaller number however long the list is.
fn repeating_tags(count: usize, distinct: usize) -> Vec<Value> {
    (0..count)
        .map(|i| json!({"key": format!("key{:03}", i % distinct), "value": format!("v{i:03}")}))
        .collect()
}

/// A submission naming the arranged project, writing below `output`, carrying `tags`.
fn submission(output: &str, tags: &[Value]) -> Value {
    json!({
        "inputConfiguration": {"s3Uri": "s3://in-bucket/assets/receipt.pdf"},
        "outputConfiguration": {"s3Uri": output},
        "dataAutomationProfileArn": PROFILE_ARN,
        "dataAutomationConfiguration": {"dataAutomationProjectArn": PROJECT_ARN},
        "tags": tags,
    })
}

/// What a row expects the request to answer.
#[derive(Debug, Clone, Copy)]
enum Expectation {
    /// HTTP 200, and the resource then carries this many distinct tags.
    Accepted(usize),
    /// HTTP 400 `ValidationException` carrying this message, with nothing stored.
    Refused(&'static str),
}

#[tokio::test]
async fn a_submission_is_held_to_the_user_tag_ceiling_on_the_set_it_would_create() {
    let router = tag_key_router("ceiling-receipts");

    // Rows differ along the length of the submitted list, how many DISTINCT keys it names
    // and therefore how large the set it would create is — which is what the rule
    // generalises over. The ceiling is read from both sides (at it, one past it) and the
    // modelled list bound is read beside it, so the two limits are pinned as independent.
    let rows: Vec<(&str, Vec<Value>, Expectation)> = vec![
        ("no tags at all", Vec::new(), Expectation::Accepted(0)),
        ("one tag", distinct_tags(1), Expectation::Accepted(1)),
        (
            "one short of the ceiling",
            distinct_tags(MAX_USER_TAGS - 1),
            Expectation::Accepted(MAX_USER_TAGS - 1),
        ),
        (
            "exactly at the ceiling",
            distinct_tags(MAX_USER_TAGS),
            Expectation::Accepted(MAX_USER_TAGS),
        ),
        (
            "one past the ceiling",
            distinct_tags(MAX_USER_TAGS + 1),
            Expectation::Refused(CEILING_MESSAGE),
        ),
        (
            "ten past the ceiling",
            distinct_tags(MAX_USER_TAGS + 10),
            Expectation::Refused(CEILING_MESSAGE),
        ),
        (
            "a list at the modelled maximum, every key distinct",
            distinct_tags(MODELLED_LIST_MAX),
            Expectation::Refused(CEILING_MESSAGE),
        ),
        (
            "a long list naming only one key",
            repeating_tags(MODELLED_LIST_MAX, 1),
            Expectation::Accepted(1),
        ),
        (
            "a list at the modelled maximum naming exactly the ceiling in keys",
            repeating_tags(MODELLED_LIST_MAX, MAX_USER_TAGS),
            Expectation::Accepted(MAX_USER_TAGS),
        ),
        (
            "a list at the modelled maximum naming one key more than the ceiling",
            repeating_tags(MODELLED_LIST_MAX, MAX_USER_TAGS + 1),
            Expectation::Refused(CEILING_MESSAGE),
        ),
    ];

    for (case, tags, expected) in &rows {
        let answer = call(
            &router,
            "InvokeDataAutomationAsync",
            submission(&format!("s3://out-bucket/ceiling/{case}/"), tags),
        )
        .await;
        match expected {
            Expectation::Accepted(stored) => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected 200, got {} / {}",
                    answer.status, answer.body
                );
                let arn = answer.body["invocationArn"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: no invocationArn in {}", answer.body))
                    .to_string();
                // ROUND TRIP: the set the submission created is the set the reader reports.
                assert_eq!(
                    tag_keys(&router, &arn).await.len(),
                    *stored,
                    "case {case:?}: the resource must carry exactly {stored} distinct tags, \
                     got {:?}",
                    tag_keys(&router, &arn).await
                );
            }
            Expectation::Refused(message) => {
                assert_eq!(
                    (answer.status, answer.error_code(), answer.message()),
                    (400, "ValidationException", *message),
                    "case {case:?}: expected {:?}, got {} / {}",
                    (400, "ValidationException", message),
                    answer.status,
                    answer.body
                );
                assert!(
                    answer.body.get("invocationArn").is_none(),
                    "case {case:?}: a refused submission must mint nothing, got {}",
                    answer.body
                );
            }
        }
    }
}

#[tokio::test]
async fn a_submitted_list_past_the_modelled_bound_is_refused_on_the_list_not_the_ceiling() {
    let router = tag_key_router("ceiling-list-bound");

    // The two limits are independent and each states its own refusal: a list one element
    // past the modelled maximum is refused by the boundary walk on the COLLECTION member,
    // whatever its resultant set would have been — both a list of distinct keys (past the
    // ceiling too) and one naming a single key (well within it).
    for (case, tags) in [
        (
            "one past the modelled maximum, every key distinct",
            distinct_tags(MODELLED_LIST_MAX + 1),
        ),
        (
            "one past the modelled maximum, naming one key",
            repeating_tags(MODELLED_LIST_MAX + 1, 1),
        ),
    ] {
        let answer = call(
            &router,
            "InvokeDataAutomationAsync",
            submission(&format!("s3://out-bucket/list-bound/{case}/"), &tags),
        )
        .await;
        let expected = list_bound_message();
        assert_eq!(
            (answer.status, answer.error_code(), answer.message()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected {:?}, got {} / {}",
            (400, "ValidationException", &expected),
            answer.status,
            answer.body
        );
    }
}

#[tokio::test]
async fn a_tag_edit_is_held_to_the_ceiling_on_the_set_it_would_result_in() {
    let router = tag_key_router("ceiling-edits");

    // One resource, minted two short of the ceiling, then edited row by row: each row is
    // applied to the map the rows before it left, so the rows span adding room, filling
    // the last slots, overwriting a stored key, asking for one slot too many, asking for
    // several too many, and freeing a slot and using it again.
    let answer = call(
        &router,
        "InvokeDataAutomationAsync",
        submission("s3://out-bucket/ceiling-edits/", &distinct_tags(MAX_USER_TAGS - 2)),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "the resource must be minted, got {} / {}",
        answer.status, answer.body
    );
    let arn = answer.body["invocationArn"]
        .as_str()
        .expect("the submission must answer with an ARN")
        .to_string();

    // (case, the tags the edit submits, what it must answer and how many tags the
    // resource then carries).
    let edits: Vec<(&str, Value, Expectation)> = vec![
        (
            "one new key, with two slots free",
            json!([{"key": "added-a", "value": "v"}]),
            Expectation::Accepted(MAX_USER_TAGS - 1),
        ),
        (
            "overwriting a stored key grows the set by nothing",
            json!([{"key": "key000", "value": "rewritten"}]),
            Expectation::Accepted(MAX_USER_TAGS - 1),
        ),
        (
            "the last free slot",
            json!([{"key": "added-b", "value": "v"}]),
            Expectation::Accepted(MAX_USER_TAGS),
        ),
        (
            "an overwrite at the ceiling",
            json!([{"key": "added-a", "value": "again"}]),
            Expectation::Accepted(MAX_USER_TAGS),
        ),
        (
            "one new key past the ceiling",
            json!([{"key": "one-too-many", "value": "v"}]),
            Expectation::Refused(CEILING_MESSAGE),
        ),
        (
            "several new keys past the ceiling",
            json!([
                {"key": "far-too-many-1", "value": "v"},
                {"key": "far-too-many-2", "value": "v"},
                {"key": "far-too-many-3", "value": "v"},
            ]),
            Expectation::Refused(CEILING_MESSAGE),
        ),
        (
            "a mixed edit whose new keys would not fit",
            json!([
                {"key": "key000", "value": "mixed"},
                {"key": "still-too-many", "value": "v"},
            ]),
            Expectation::Refused(CEILING_MESSAGE),
        ),
        (
            "an empty edit at the ceiling",
            json!([]),
            Expectation::Accepted(MAX_USER_TAGS),
        ),
    ];

    for (case, tags, expected) in &edits {
        let before = tag_keys(&router, &arn).await;
        let answer = call(
            &router,
            "TagResource",
            json!({"resourceARN": arn, "tags": tags}),
        )
        .await;
        match expected {
            Expectation::Accepted(stored) => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected 200, got {} / {}",
                    answer.status, answer.body
                );
                assert_eq!(
                    tag_keys(&router, &arn).await.len(),
                    *stored,
                    "case {case:?}: the resource must carry {stored} distinct tags"
                );
            }
            Expectation::Refused(message) => {
                assert_eq!(
                    (answer.status, answer.error_code(), answer.message()),
                    (400, "ValidationException", *message),
                    "case {case:?}: expected {:?}, got {} / {}",
                    (400, "ValidationException", message),
                    answer.status,
                    answer.body
                );
                assert_eq!(
                    tag_keys(&router, &arn).await,
                    before,
                    "case {case:?}: a refused edit must leave the stored tags untouched"
                );
            }
        }
    }

    // Freeing a slot makes room again: the very key the ceiling refused is accepted once
    // another is removed, so the refusal is about the resultant set and not about the key.
    let untag = call(
        &router,
        "UntagResource",
        json!({"resourceARN": arn, "tagKeys": ["added-b"]}),
    )
    .await;
    assert_eq!(
        untag.status, 200,
        "case {:?}: expected 200, got {} / {}",
        "freeing one slot", untag.status, untag.body
    );
    let refill = call(
        &router,
        "TagResource",
        json!({"resourceARN": arn, "tags": [{"key": "one-too-many", "value": "v"}]}),
    )
    .await;
    assert_eq!(
        refill.status, 200,
        "case {:?}: the freed slot must be usable, got {} / {}",
        "refilling the freed slot", refill.status, refill.body
    );
    let keys = tag_keys(&router, &arn).await;
    assert_eq!(
        keys.len(),
        MAX_USER_TAGS,
        "case {:?}: the resource must be back at the ceiling, got {keys:?}",
        "refilling the freed slot"
    );
    assert!(
        keys.contains(&"one-too-many".to_string()),
        "case {:?}: the once-refused key must now be stored, got {keys:?}",
        "refilling the freed slot"
    );
}
