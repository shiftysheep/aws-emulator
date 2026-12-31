// SPDX-License-Identifier: CC0-1.0

//! The tagging operations of a user pool over the wire — `TagResource`,
//! `UntagResource` and `ListTagsForResource` — driven through the router exactly as
//! an SDK drives them (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: a user pool holds ONE tag set, a map of keys to values, and
//! the resource a tagging call addresses is the pool its `ResourceArn` names — the
//! `UserPoolId` inside it, in the Region it names, so a secondary replica carries
//! its own set. `TagResource` MERGES the keys it carries into that set (the call's
//! value wins for a key already there, every other key is left as it was),
//! `UntagResource` removes exactly the keys it names, and every reader renders the
//! STORED set, empty for a pool nothing has tagged. A key inside the namespace Amazon
//! Web Services keeps for its own tags is neither written nor removed by a caller
//! (HTTP 400 `InvalidParameterException`). An ARN that is not a user-pool
//! ARN of this service names no resource (HTTP 400 `InvalidParameterException`, stating
//! the ARN the request submitted), and
//! one naming a pool this service does not hold in that Region names a missing
//! resource (HTTP 400 `ResourceNotFoundException`); neither writes anything.
//!
//! Each table row names the case it asserts and every assertion reports the actual
//! value.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use cognito_idp::state::MAX_TAGS_PER_USER_POOL;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes it to this service, and its
/// Region is the one a created pool is PRIMARY in. The signature is never checked
/// here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The three operations that address a user pool by its ARN alone.
const TAGGING_OPERATIONS: [&str; 3] = ["TagResource", "UntagResource", "ListTagsForResource"];

/// One pool's tag set, ordered by key so two reads compare regardless of the order
/// the protocol served them in.
type TagSet = BTreeMap<String, String>;

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Call `operation` with `body` and return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "cognito-idp.us-east-1.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// The `message` member of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// Create a pool named `name` and return its minted `UserPoolId` and ARN.
///
/// The pool is encrypted under a customer-managed key, which is what a pool has
/// to hold to be replicated at all: "you must use a multi-region key to enable
/// multi-region replication for a user pool"
/// (`smithy_query(query="doc",shape="KeyConfigurationType",member="KeyType")`).
async fn pool(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": name,
            "KeyConfiguration": {
                "KeyType": "CUSTOMER_MANAGED_KEY",
                "KmsKeyArn": "arn:aws:kms:us-east-1:123456789012:key/multi-region-example",
            },
        }),
    )
    .await;
    let id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id, got {created}"))
        .to_string();
    let arn = created["UserPool"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool ARN, got {created}"))
        .to_string();
    (id, arn)
}

/// `pool_arn` with its Region field replaced by `region`: the ARN a replica of that
/// pool carries, since a replicated pool keeps ONE id across the Regions it is
/// replicated to.
fn arn_in_region(pool_arn: &str, region: &str) -> String {
    let mut fields: Vec<&str> = pool_arn.split(':').collect();
    assert!(
        fields.len() > 3,
        "a pool ARN has a Region field, got {pool_arn:?}"
    );
    fields[3] = region;
    fields.join(":")
}

/// `pool_arn` with the pool it names replaced by `user_pool_id`, so a case can name
/// a pool that was never created in the ARN form a real one carries.
fn arn_of_pool_id(pool_arn: &str, user_pool_id: &str) -> String {
    let (prefix, _) = pool_arn
        .rsplit_once('/')
        .unwrap_or_else(|| panic!("a pool ARN names its pool after a slash, got {pool_arn:?}"));
    format!("{prefix}/{user_pool_id}")
}

/// The tag set `ListTagsForResource` reports for `resource_arn`, as a map ordered by
/// key so two reads compare regardless of the order the protocol served them in.
async fn listed_tags(router: &MultiServiceRouter, case: &str, resource_arn: &str) -> TagSet {
    let payload = ok(
        router,
        "ListTagsForResource",
        &json!({ "ResourceArn": resource_arn }),
    )
    .await;
    let tags = payload
        .get("Tags")
        .unwrap_or_else(|| panic!("case {case:?}: the read must carry Tags, got {payload}"));
    as_tag_map(case, tags)
}

/// The `UserPoolTags` `DescribeUserPool` reports for `user_pool_id`: the SAME stored
/// set, read back through the pool's own describe.
async fn described_tags(router: &MultiServiceRouter, case: &str, user_pool_id: &str) -> TagSet {
    let payload = ok(
        router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    let tags = payload["UserPool"].get("UserPoolTags").unwrap_or_else(|| {
        panic!("case {case:?}: the describe must carry UserPoolTags, got {payload}")
    });
    as_tag_map(case, tags)
}

/// A JSON tag map as an ordered Rust map.
fn as_tag_map(case: &str, tags: &Value) -> TagSet {
    tags.as_object()
        .unwrap_or_else(|| panic!("case {case:?}: a tag set is a map, got {tags}"))
        .iter()
        .map(|(key, value)| {
            let value = value
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a tag value is a string, got {value}"));
            (key.clone(), value.to_string())
        })
        .collect()
}

/// The same tag map as a request body member.
fn tags_body(tags: &TagSet) -> Value {
    let mut body = Map::new();
    for (key, value) in tags {
        body.insert(key.clone(), json!(value));
    }
    Value::Object(body)
}

/// A tag map from its entries.
fn tag_map(entries: &[(&str, &str)]) -> TagSet {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

#[tokio::test]
async fn an_assigned_tag_set_is_what_every_reader_renders() {
    let router = router();

    // The rows differ along what the rule generalises over: how many entries the
    // set carries, and the length and characters of each key and value. The bounds
    // are the modelled ones — `TagKeysType` is 1..128 and `TagValueType` 0..256
    // (`smithy_query(query="shape",shape="UserPoolTagsType")`) — so a row sits at
    // each published bound.
    let rows: Vec<(&str, TagSet)> = vec![
        ("one tag", tag_map(&[("Environment", "Test")])),
        (
            "several tags at once",
            tag_map(&[
                ("Environment", "Production"),
                ("Owner", "platform"),
                ("cost-center", "4815"),
            ]),
        ),
        ("an empty value", tag_map(&[("Unset", "")])),
        (
            "a key and a value at their longest",
            BTreeMap::from([("k".repeat(128), "v".repeat(256))]),
        ),
        ("a key and a value of one character", tag_map(&[("k", "v")])),
        (
            "keys and values carrying the punctuation a tag admits",
            tag_map(&[("team:owner", "a.b-c_d/e+f=g@h"), ("spaced key", "two words")]),
        ),
    ];

    for (case, tags) in rows {
        // A pool per row, so each row's set is the only thing the pool holds.
        let (user_pool_id, pool_arn) = pool(&router, "tagged-pool").await;

        ok(
            &router,
            "TagResource",
            &json!({ "ResourceArn": pool_arn, "Tags": tags_body(&tags) }),
        )
        .await;

        let listed = listed_tags(&router, case, &pool_arn).await;
        assert_eq!(
            listed, tags,
            "case {case:?}: the listing must render the stored set, got {listed:?}"
        );

        // The same stored set, read back through the pool's own describe: one tag
        // set per pool, not one per reader.
        let described = described_tags(&router, case, &user_pool_id).await;
        assert_eq!(
            described, tags,
            "case {case:?}: DescribeUserPool must report the stored set, got {described:?}"
        );

        // Listing is a read: a second one answers the same set.
        let again = listed_tags(&router, case, &pool_arn).await;
        assert_eq!(
            again, listed,
            "case {case:?}: reading twice must answer the same set, got {again:?}"
        );
    }
}

#[tokio::test]
async fn a_pool_nothing_has_tagged_reports_an_empty_set() {
    let router = router();
    let case = "a freshly created pool";
    let (user_pool_id, pool_arn) = pool(&router, "untagged-pool").await;

    let listed = listed_tags(&router, case, &pool_arn).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: a pool nothing has tagged is assigned no tags, got {listed:?}"
    );
    let described = described_tags(&router, case, &user_pool_id).await;
    assert!(
        described.is_empty(),
        "case {case:?}: the describe must agree it holds none, got {described:?}"
    );
}

#[tokio::test]
async fn tagging_merges_into_the_set_the_pool_already_holds() {
    let router = router();
    let (user_pool_id, pool_arn) = pool(&router, "merging-pool").await;

    // Each row is one `TagResource` call against the SAME pool, with the set the
    // pool must hold afterwards. The rows differ along what a call does to the
    // stored set: add a key, add several, re-assign a key that is already there,
    // and carry no key at all.
    let rows: Vec<(&str, TagSet, TagSet)> = vec![
        (
            "the first assignment",
            tag_map(&[("Environment", "Test")]),
            tag_map(&[("Environment", "Test")]),
        ),
        (
            "two more keys beside it",
            tag_map(&[("Owner", "platform"), ("cost-center", "4815")]),
            tag_map(&[
                ("Environment", "Test"),
                ("Owner", "platform"),
                ("cost-center", "4815"),
            ]),
        ),
        (
            "a new value for a key already there",
            tag_map(&[("Environment", "Production")]),
            tag_map(&[
                ("Environment", "Production"),
                ("Owner", "platform"),
                ("cost-center", "4815"),
            ]),
        ),
        (
            "a value emptied in place",
            tag_map(&[("Owner", "")]),
            tag_map(&[
                ("Environment", "Production"),
                ("Owner", ""),
                ("cost-center", "4815"),
            ]),
        ),
        (
            "an assignment carrying no key",
            BTreeMap::new(),
            tag_map(&[
                ("Environment", "Production"),
                ("Owner", ""),
                ("cost-center", "4815"),
            ]),
        ),
    ];

    for (case, assigned, expected) in rows {
        ok(
            &router,
            "TagResource",
            &json!({ "ResourceArn": pool_arn, "Tags": tags_body(&assigned) }),
        )
        .await;

        let listed = listed_tags(&router, case, &pool_arn).await;
        assert_eq!(
            listed, expected,
            "case {case:?}: the assignment must merge into the stored set, got {listed:?}"
        );
        let described = described_tags(&router, case, &user_pool_id).await;
        assert_eq!(
            described, expected,
            "case {case:?}: the describe must report the merged set, got {described:?}"
        );
    }
}

#[tokio::test]
async fn untagging_removes_exactly_the_keys_it_names() {
    let router = router();

    // The set every row starts from.
    let stored = tag_map(&[
        ("Environment", "Production"),
        ("Owner", "platform"),
        ("cost-center", "4815"),
        ("Unset", ""),
    ]);

    // The rows differ along which keys a removal names: one, several, a key the
    // pool does not hold, a repeat of a removal already made, one whose value is
    // empty, and every key at once.
    let rows: Vec<(&str, Vec<&str>, TagSet)> = vec![
        (
            "one key",
            vec!["Owner"],
            tag_map(&[
                ("Environment", "Production"),
                ("cost-center", "4815"),
                ("Unset", ""),
            ]),
        ),
        (
            "two keys at once",
            vec!["Environment", "cost-center"],
            tag_map(&[("Owner", "platform"), ("Unset", "")]),
        ),
        (
            "a key the pool does not hold",
            vec!["never-assigned"],
            stored.clone(),
        ),
        (
            "a key the pool holds beside one it does not",
            vec!["Owner", "never-assigned"],
            tag_map(&[
                ("Environment", "Production"),
                ("cost-center", "4815"),
                ("Unset", ""),
            ]),
        ),
        (
            "a key whose value is empty",
            vec!["Unset"],
            tag_map(&[
                ("Environment", "Production"),
                ("Owner", "platform"),
                ("cost-center", "4815"),
            ]),
        ),
        (
            "every key at once",
            vec!["Environment", "Owner", "cost-center", "Unset"],
            BTreeMap::new(),
        ),
        ("no key at all", Vec::new(), stored.clone()),
    ];

    for (case, tag_keys, expected) in rows {
        // A pool per row, carrying the same starting set.
        let (user_pool_id, pool_arn) = pool(&router, "untagged-keys-pool").await;
        ok(
            &router,
            "TagResource",
            &json!({ "ResourceArn": pool_arn, "Tags": tags_body(&stored) }),
        )
        .await;

        ok(
            &router,
            "UntagResource",
            &json!({ "ResourceArn": pool_arn, "TagKeys": tag_keys }),
        )
        .await;

        let listed = listed_tags(&router, case, &pool_arn).await;
        assert_eq!(
            listed, expected,
            "case {case:?}: the removal must leave every other key as it was, got {listed:?}"
        );
        let described = described_tags(&router, case, &user_pool_id).await;
        assert_eq!(
            described, expected,
            "case {case:?}: the describe must report what is left, got {described:?}"
        );

        // Removing the same keys again removes nothing more: a key that is gone is
        // nothing to remove.
        ok(
            &router,
            "UntagResource",
            &json!({ "ResourceArn": pool_arn, "TagKeys": tag_keys }),
        )
        .await;
        let repeated = listed_tags(&router, case, &pool_arn).await;
        assert_eq!(
            repeated, expected,
            "case {case:?}: a repeated removal must change nothing, got {repeated:?}"
        );
    }
}

#[tokio::test]
async fn each_pool_and_each_replica_holds_its_own_tag_set() {
    let router = router();

    // Two pools, so a call against one is not a call against the other.
    let (_, first_arn) = pool(&router, "first-tagged-pool").await;
    let (second_id, second_arn) = pool(&router, "second-tagged-pool").await;

    // A secondary replica of the second pool, created with its own tags: "You can
    // maintain tags independently on replica user pools"
    // (`CreateUserPoolReplica.UserPoolTags`).
    let replica_region = "us-west-2";
    let replica_tags = tag_map(&[("Environment", "Replica"), ("Owner", "replication")]);
    ok(
        &router,
        "CreateUserPoolReplica",
        &json!({
            "UserPoolId": second_id,
            "RegionName": replica_region,
            "UserPoolTags": tags_body(&replica_tags),
        }),
    )
    .await;
    let replica_arn = arn_in_region(&second_arn, replica_region);

    // The tags the create submitted are the replica's own, read back through the
    // ARN that names it.
    let case = "the replica the create tagged";
    let listed = listed_tags(&router, case, &replica_arn).await;
    assert_eq!(
        listed, replica_tags,
        "case {case:?}: the replica must report the set its create stored, got {listed:?}"
    );

    // Tagging the PRIMARY replica of the second pool leaves the secondary's set and
    // the other pool's alone.
    let primary_tags = tag_map(&[("Environment", "Primary")]);
    ok(
        &router,
        "TagResource",
        &json!({ "ResourceArn": second_arn, "Tags": tags_body(&primary_tags) }),
    )
    .await;

    let case = "the secondary replica after the primary is tagged";
    let listed = listed_tags(&router, case, &replica_arn).await;
    assert_eq!(
        listed, replica_tags,
        "case {case:?}: a replica keeps its own set, got {listed:?}"
    );
    let case = "the other pool after the second is tagged";
    let listed = listed_tags(&router, case, &first_arn).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: tagging one pool must not tag another, got {listed:?}"
    );

    // And a removal on the secondary replica leaves the primary's set alone.
    ok(
        &router,
        "UntagResource",
        &json!({ "ResourceArn": replica_arn, "TagKeys": ["Owner"] }),
    )
    .await;
    let case = "the secondary replica after its own removal";
    let listed = listed_tags(&router, case, &replica_arn).await;
    assert_eq!(
        listed,
        tag_map(&[("Environment", "Replica")]),
        "case {case:?}: the removal must apply to the replica it names, got {listed:?}"
    );
    let case = "the primary replica after the secondary's removal";
    let listed = listed_tags(&router, case, &second_arn).await;
    assert_eq!(
        listed, primary_tags,
        "case {case:?}: the primary keeps its own set, got {listed:?}"
    );
}

#[tokio::test]
async fn an_arn_that_names_no_user_pool_of_this_service_is_refused() {
    let router = router();
    let (_, pool_arn) = pool(&router, "untouched-pool").await;
    let stored = tag_map(&[("Environment", "Production")]);
    ok(
        &router,
        "TagResource",
        &json!({ "ResourceArn": pool_arn, "Tags": tags_body(&stored) }),
    )
    .await;

    // Each row is an ARN that names no user pool of this service: another
    // service's namespace, another resource type of this one, no resource id,
    // fields no ARN of a user pool carries, and — since this service reads the
    // value as a user-pool ARN rather than holding it to the form `ArnType`
    // declares — values of no ARN shape at all.
    let rows: Vec<(&str, String)> = vec![
        (
            "another AWS service's namespace",
            "arn:aws:s3:us-east-1:123456789012:bucket/user-pool-logs".to_string(),
        ),
        (
            "the sibling Amazon Cognito service",
            "arn:aws:cognito-identity:us-east-1:123456789012:identitypool/us-east-1:a-b-c"
                .to_string(),
        ),
        (
            "another resource type of this service",
            "arn:aws:cognito-idp:us-east-1:123456789012:group/engineering".to_string(),
        ),
        (
            "the resource type with no pool id after it",
            "arn:aws:cognito-idp:us-east-1:123456789012:userpool".to_string(),
        ),
        (
            "an account id that is not twelve digits",
            "arn:aws:cognito-idp:us-east-1:1234:userpool/us-east-1_abcdefghi".to_string(),
        ),
        (
            "a resource id no UserPoolId could be",
            "arn:aws:cognito-idp:us-east-1:123456789012:userpool/notapoolid".to_string(),
        ),
        (
            "a value of no ARN shape at all, which the member's declared pattern refuses",
            "this-is-not-an-arn-at-all".to_string(),
        ),
        (
            "a value shorter than the member's declared minimum length",
            "nope".to_string(),
        ),
    ];

    for (case, resource_arn) in rows {
        for operation in TAGGING_OPERATIONS {
            let case = format!("{operation} against {case}");
            let request = request_for(operation, &resource_arn);
            let (status, payload) = call(&router, operation, &request).await;
            assert_eq!(
                (status, error_code(&payload)),
                (400, "InvalidParameterException"),
                "case {case:?}: expected a 400 InvalidParameterException, got {status} \
                 with {payload}"
            );
            let message = error_message(&payload);
            let expected = format!("Invalid user pool ARN: {resource_arn}");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // A value past the LENGTH an ARN may have is read as an ARN too, and reported as the
    // user-pool ARN it is not — the same sentence every other unreadable value earns, quoting
    // the value under the ceiling this service holds one clause to, so a refusal of this
    // service never quotes back more than that.
    let past_the_maximum = "a".repeat(2049);
    for operation in TAGGING_OPERATIONS {
        let case = format!("{operation} against a value past the declared length maximum");
        let request = request_for(operation, &past_the_maximum);
        let (status, payload) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, "InvalidParameterException"),
            "case {case:?}: expected a 400 InvalidParameterException, got {status} with the \
             body's {} characters",
            payload.to_string().len()
        );
        let message = error_message(&payload);
        let expected = format!("Invalid user pool ARN: {past_the_maximum}");
        assert_eq!(
            message, expected,
            "case {case:?}: expected the invalid-ARN sentence, got {} characters of message",
            message.len()
        );
    }

    // Every refusal above wrote nothing: the pool still holds the set it held.
    let case = "the pool every refused call named nothing of";
    let listed = listed_tags(&router, case, &pool_arn).await;
    assert_eq!(
        listed, stored,
        "case {case:?}: a refused call must leave the stored set unchanged, got {listed:?}"
    );
}

#[tokio::test]
async fn an_arn_naming_a_pool_this_service_does_not_hold_is_a_400() {
    let router = router();
    let (_, pool_arn) = pool(&router, "present-pool").await;

    // Each row is a well-formed user-pool ARN of this service naming a pool it does
    // not hold THERE: ids no create ever minted, and the ARN of a pool that exists
    // in a Region it has no replica in.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a pool id no create minted",
            arn_of_pool_id(&pool_arn, "us-east-1_absentpool"),
            "us-east-1_absentpool".to_string(),
        ),
        (
            "a pool id of another Region",
            arn_of_pool_id(&pool_arn, "eu-west-2_0000000000"),
            "eu-west-2_0000000000".to_string(),
        ),
        (
            "a stored pool in a Region it holds no replica in",
            arn_in_region(&pool_arn, "ap-south-1"),
            pool_arn
                .rsplit_once('/')
                .map(|(_, id)| id.to_string())
                .expect("a pool ARN names its pool after a slash"),
        ),
    ];

    for (case, resource_arn, user_pool_id) in rows {
        for operation in TAGGING_OPERATIONS {
            let case = format!("{operation} against {case}");
            let request = request_for(operation, &resource_arn);
            let (status, payload) = call(&router, operation, &request).await;
            assert_eq!(
                (status, error_code(&payload)),
                (400, "ResourceNotFoundException"),
                "case {case:?}: expected a 400 ResourceNotFoundException, got {status} \
                 with {payload}"
            );
            let message = error_message(&payload);
            let expected = format!("User pool {user_pool_id} does not exist.");
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // The pool that does exist is untouched by every call above.
    let case = "the stored pool none of those calls addressed";
    let listed = listed_tags(&router, case, &pool_arn).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: a refused call must write nothing, got {listed:?}"
    );
}

#[tokio::test]
async fn a_pool_holds_no_more_tags_than_the_documented_limit() {
    let router = router();
    let (_, pool_arn) = pool(&router, "capped-pool").await;

    // Exactly the limit is accepted: "A user pool can have as many as 50 tags"
    // (`TagResource` in this service's model).
    let at_the_limit: TagSet = (0..MAX_TAGS_PER_USER_POOL)
        .map(|index| (format!("key-{index}"), format!("value-{index}")))
        .collect();
    ok(
        &router,
        "TagResource",
        &json!({ "ResourceArn": pool_arn, "Tags": tags_body(&at_the_limit) }),
    )
    .await;
    let case = "a pool tagged up to the limit";
    let listed = listed_tags(&router, case, &pool_arn).await;
    assert_eq!(
        listed, at_the_limit,
        "case {case:?}: the limit itself is accepted, got {} entries",
        listed.len()
    );

    // Re-assigning keys the pool already holds never takes it past the limit,
    // however many the call carries: the ceiling is on the RESULT.
    let case = "re-assigning every key the pool holds";
    let reassigned: TagSet = at_the_limit
        .keys()
        .map(|key| (key.clone(), "reassigned".to_string()))
        .collect();
    ok(
        &router,
        "TagResource",
        &json!({ "ResourceArn": pool_arn, "Tags": tags_body(&reassigned) }),
    )
    .await;
    let listed = listed_tags(&router, case, &pool_arn).await;
    assert_eq!(
        listed, reassigned,
        "case {case:?}: every value must be the one just assigned, got {listed:?}"
    );

    // One key past the limit is refused, and the refusal writes nothing.
    let case = "one key past the limit";
    let (status, payload) = call(
        &router,
        "TagResource",
        &json!({
            "ResourceArn": pool_arn,
            "Tags": tags_body(&tag_map(&[("one-too-many", "value")])),
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload)),
        (400, "InvalidParameterException"),
        "case {case:?}: expected a 400 InvalidParameterException, got {status} with {payload}"
    );
    let message = error_message(&payload);
    let expected = format!("A user pool can have as many as {MAX_TAGS_PER_USER_POOL} tags.");
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    let listed = listed_tags(&router, case, &pool_arn).await;
    assert_eq!(
        listed, reassigned,
        "case {case:?}: a refused assignment must leave the stored set unchanged, got {listed:?}"
    );
}

/// RULE: a user pool holds at most Amazon Cognito's per-pool tag quota — "a user
/// pool can have as many as 50 tags" (`TagResource` in this service's model) —
/// and the bound holds over the set a request would leave the resource with, on
/// every surface that ASSIGNS a whole set: the pool's create, the pool's update
/// and a replica's create each take a set up to the quota and refuse one past it
/// 400 `InvalidParameterException`, storing nothing.
///
/// The rows differ along where the count sits relative to the quota — one below
/// it, exactly on it, and one past it — and run over each of those three
/// surfaces.
#[tokio::test]
async fn a_pool_write_assigns_no_more_tags_than_the_documented_limit() {
    /// The Region a replica row creates its secondary replica in.
    const REPLICA_REGION: &str = "us-west-2";

    // A tag set of `count` keys, each a key and a value of the published
    // character set.
    fn tags_of(count: usize) -> TagSet {
        (0..count)
            .map(|index| (format!("key-{index}"), format!("value-{index}")))
            .collect()
    }

    let refusal = format!(
        "The resultant tag set must not have more than {MAX_TAGS_PER_USER_POOL} user tags."
    );

    for (position, count, admitted) in [
        ("one tag below the quota", MAX_TAGS_PER_USER_POOL - 1, true),
        ("exactly the quota", MAX_TAGS_PER_USER_POOL, true),
        ("one tag past the quota", MAX_TAGS_PER_USER_POOL + 1, false),
    ] {
        let router = router();
        let assigned = tags_of(count);

        // The pool's CREATE.
        let case = format!("CreateUserPool with {position}");
        let (status, payload) = call(
            &router,
            "CreateUserPool",
            &json!({
                "PoolName": format!("tag-count-{count}"),
                "UserPoolTags": tags_body(&assigned),
            }),
        )
        .await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: a set up to the quota is assigned, got {status} with {payload}"
            );
            let created = payload["UserPool"]["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {payload}"));
            let described = described_tags(&router, &case, created).await;
            assert_eq!(
                described, assigned,
                "case {case:?}: the pool must hold the whole set, got {} entries",
                described.len()
            );
        } else {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "InvalidParameterException", refusal.as_str()),
                "case {case:?}: a set past the quota must be refused, got {status} with {payload}"
            );
        }

        // The pool's UPDATE, which replaces the set the pool holds.
        let case = format!("UpdateUserPool with {position}");
        let (user_pool_id, pool_arn) = pool(&router, &format!("tag-count-update-{count}")).await;
        let stored = tag_map(&[("Environment", "Production")]);
        ok(
            &router,
            "TagResource",
            &json!({ "ResourceArn": &pool_arn, "Tags": tags_body(&stored) }),
        )
        .await;
        let (status, payload) = call(
            &router,
            "UpdateUserPool",
            &json!({ "UserPoolId": &user_pool_id, "UserPoolTags": tags_body(&assigned) }),
        )
        .await;
        let expected = if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: a set up to the quota is assigned, got {status} with {payload}"
            );
            assigned.clone()
        } else {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "InvalidParameterException", refusal.as_str()),
                "case {case:?}: a set past the quota must be refused, got {status} with {payload}"
            );
            stored.clone()
        };
        let described = described_tags(&router, &case, &user_pool_id).await;
        assert_eq!(
            described, expected,
            "case {case:?}: the pool must hold {} entries, got {}",
            expected.len(),
            described.len()
        );

        // The REPLICA's create, which assigns the replica's own set.
        let case = format!("CreateUserPoolReplica with {position}");
        let (replica_pool, replica_pool_arn) =
            pool(&router, &format!("tag-count-replica-{count}")).await;
        let (status, payload) = call(
            &router,
            "CreateUserPoolReplica",
            &json!({
                "UserPoolId": &replica_pool,
                "RegionName": REPLICA_REGION,
                "UserPoolTags": tags_body(&assigned),
            }),
        )
        .await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: a set up to the quota is assigned, got {status} with {payload}"
            );
            let listed = listed_tags(
                &router,
                &case,
                &arn_in_region(&replica_pool_arn, REPLICA_REGION),
            )
            .await;
            assert_eq!(
                listed, assigned,
                "case {case:?}: the replica must hold the whole set, got {} entries",
                listed.len()
            );
        } else {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "InvalidParameterException", refusal.as_str()),
                "case {case:?}: a set past the quota must be refused, got {status} with {payload}"
            );
            let listed = ok(
                &router,
                "ListUserPoolReplicas",
                &json!({ "UserPoolId": &replica_pool }),
            )
            .await;
            assert_eq!(
                listed["UserPoolReplicas"].as_array().map(Vec::len),
                Some(1),
                "case {case:?}: a refused create must store no replica, got {listed}"
            );
        }
    }
}

/// The request `operation` takes against `resource_arn`: each of the three carries
/// the ARN, and the two that write carry the keys they write.
fn request_for(operation: &str, resource_arn: &str) -> Value {
    let mut request = Map::new();
    request.insert("ResourceArn".to_string(), json!(resource_arn));
    match operation {
        "TagResource" => {
            request.insert("Tags".to_string(), json!({ "Environment": "Test" }));
        }
        "UntagResource" => {
            request.insert("TagKeys".to_string(), json!(["Environment"]));
        }
        _ => {}
    }
    Value::Object(request)
}

/// The sentence a caller's attempt to write or remove a tag key in the namespace
/// Amazon Web Services keeps for its own tags is refused with: fixed text naming
/// neither the key nor the resource.
const SYSTEM_TAG_MESSAGE: &str = "Caller is an end user and not allowed to mutate system tags";

/// The tag KEYS the reserved-namespace rows are driven over: the prefix Amazon
/// Web Services keeps for its own tags however it is written and whatever
/// follows it, beside keys that merely CARRY those letters elsewhere in the
/// name, which are outside the namespace and are keys like any other. Each row
/// is `(the case, the key, whether it is reserved)`.
///
/// Shared by every surface that WRITES a tag set, so one table decides what the
/// namespace is for all of them.
fn reserved_key_rows() -> Vec<(&'static str, String, bool)> {
    vec![
        (
            "the reserved prefix with a name after it",
            "aws:cloudformation:stack-name".to_string(),
            true,
        ),
        ("the reserved prefix alone", "aws:".to_string(), true),
        (
            "the reserved prefix in another case",
            "AWS:billing".to_string(),
            true,
        ),
        (
            "the reserved prefix mixed-cased",
            "Aws:CostCenter".to_string(),
            true,
        ),
        (
            "a key carrying the prefix somewhere other than the start",
            "team-aws:owner".to_string(),
            false,
        ),
        (
            "a key that only starts with the prefix's letters",
            "awsome".to_string(),
            false,
        ),
    ]
}

#[tokio::test]
async fn a_key_in_the_reserved_namespace_is_neither_written_nor_removed() {
    let router = router();
    let (user_pool_id, pool_arn) = pool(&router, "reserved-namespace-pool").await;
    // The set the pool holds before any refused call, so every assertion below
    // compares against stored state rather than against nothing.
    let stored = tag_map(&[("Environment", "Production")]);
    ok(
        &router,
        "TagResource",
        &json!({ "ResourceArn": pool_arn, "Tags": tags_body(&stored) }),
    )
    .await;

    // The rows span the reserved prefix however it is written and whatever
    // follows it, beside a key that merely CARRIES it elsewhere in the name,
    // which is outside the namespace and is a key like any other.
    let rows = reserved_key_rows();

    for (case, key, reserved) in rows {
        for operation in ["TagResource", "UntagResource"] {
            let case = format!("{operation} against {case}");
            let body = match operation {
                "TagResource" => json!({
                    "ResourceArn": pool_arn,
                    "Tags": tags_body(&tag_map(&[(key.as_str(), "forged")])),
                }),
                _ => json!({ "ResourceArn": pool_arn, "TagKeys": [key.clone()] }),
            };
            let (status, payload) = call(&router, operation, &body).await;
            if reserved {
                assert_eq!(
                    (status, error_code(&payload), error_message(&payload)),
                    (400, "InvalidParameterException", SYSTEM_TAG_MESSAGE),
                    "case {case:?}: the reserved namespace must be refused, got {status} with \
                     {payload}"
                );
            } else {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a key outside the namespace is a key like any other, got \
                     {status} with {payload}"
                );
            }
        }
        // What the pool holds afterwards: nothing of the reserved namespace was
        // written, and the key outside it round-trips through the write and the
        // removal, leaving the stored set as it was.
        let listed = listed_tags(&router, case, &pool_arn).await;
        assert_eq!(
            listed, stored,
            "case {case:?}: the stored set must be unchanged, got {listed:?}"
        );
        let described = described_tags(&router, case, &user_pool_id).await;
        assert_eq!(
            described, stored,
            "case {case:?}: the pool's own describe reports the same set, got {described:?}"
        );
    }
}

/// RULE: Amazon Web Services keeps one character set for the tags of every
/// resource — letters, numbers, spaces and the special characters
/// `_ . : / = + - @` — and it holds over the whole PAIR: a request that would
/// assign a tag whose key OR whose value carries a character outside it is
/// refused 400 `InvalidParameterException` with the sentence that states the set,
/// on every surface that assigns tags, and stores nothing.
///
/// The rows here are representative of each side of the set, placed once in the
/// KEY and once in the VALUE and driven over the wire through the tagging
/// operation and the pool's own create; the whole set, character by character,
/// is the table in `state::user_pool`'s own tests, which judges the same reading
/// these surfaces apply.
#[tokio::test]
async fn a_tag_carrying_a_character_outside_the_published_set_is_refused() {
    /// The sentence a value outside the set is refused with: the set itself,
    /// which is what the refusal states.
    const CHARACTERS_MESSAGE: &str = "Tags can only contain letters, numbers, spaces, and the \
                                      following special characters: _ . : / = + - @";

    // `(the case, the text to place in a tag, whether a tag may carry it)`.
    let texts: Vec<(&str, String, bool)> = vec![
        (
            "every special character of the set at once",
            "cost_.:/=+-@centre 9".to_string(),
            true,
        ),
        (
            "letters outside the ASCII range",
            "Kostenstelle-fünf".to_string(),
            true,
        ),
        ("the number sign", "cost#centre".to_string(), false),
        ("a currency symbol", "cost€centre".to_string(), false),
    ];

    for (index, (case, text, admitted)) in texts.into_iter().enumerate() {
        // Both halves of a tag are held to the set, so each row is placed once
        // in the key and once in the value.
        for (half, tags) in [
            (
                "the key",
                tag_map(&[(text.as_str(), "a value of the published set")]),
            ),
            ("the value", tag_map(&[("CostCentre", text.as_str())])),
        ] {
            // One emulator per cell, so what a refused create stored is read off
            // a store this cell alone wrote to.
            let router = router();

            // The tagging operation, against a pool holding no tags yet.
            let case_tagging = format!("TagResource with {case} in {half}");
            let (user_pool_id, pool_arn) =
                pool(&router, &format!("tag-characters-{index}")).await;
            let (status, payload) = call(
                &router,
                "TagResource",
                &json!({ "ResourceArn": &pool_arn, "Tags": tags_body(&tags) }),
            )
            .await;
            let expected = if admitted {
                assert_eq!(
                    status, 200,
                    "case {case_tagging:?}: a tag of the published set is assigned, got {status} \
                     with {payload}"
                );
                tags.clone()
            } else {
                assert_eq!(
                    (status, error_code(&payload), error_message(&payload)),
                    (400, "InvalidParameterException", CHARACTERS_MESSAGE),
                    "case {case_tagging:?}: a character outside the published set must be \
                     refused, got {status} with {payload}"
                );
                TagSet::new()
            };
            let listed = listed_tags(&router, &case_tagging, &pool_arn).await;
            assert_eq!(
                listed, expected,
                "case {case_tagging:?}: the pool must hold {expected:?}, got {listed:?}"
            );
            let described = described_tags(&router, &case_tagging, &user_pool_id).await;
            assert_eq!(
                described, expected,
                "case {case_tagging:?}: the pool's own describe reports the same set, got \
                 {described:?}"
            );

            // The pool's own create, which assigns the set the pool starts with.
            let case_create = format!("CreateUserPool with {case} in {half}");
            let (status, payload) = call(
                &router,
                "CreateUserPool",
                &json!({
                    "PoolName": format!("tag-characters-create-{index}"),
                    "UserPoolTags": tags_body(&tags),
                }),
            )
            .await;
            if admitted {
                assert_eq!(
                    status, 200,
                    "case {case_create:?}: a tag of the published set is assigned, got {status} \
                     with {payload}"
                );
                let created = payload["UserPool"]["Id"].as_str().unwrap_or_else(|| {
                    panic!("case {case_create:?}: a minted pool id, got {payload}")
                });
                let described = described_tags(&router, &case_create, created).await;
                assert_eq!(
                    described, tags,
                    "case {case_create:?}: the pool must hold the set its create assigned, got \
                     {described:?}"
                );
            } else {
                assert_eq!(
                    (status, error_code(&payload), error_message(&payload)),
                    (400, "InvalidParameterException", CHARACTERS_MESSAGE),
                    "case {case_create:?}: a character outside the published set must be \
                     refused, got {status} with {payload}"
                );
            }
        }
    }
}

/// RULE: a tag key inside the namespace Amazon Web Services keeps for its own
/// tags is not a caller's to assign on ANY surface that writes a tag set, not
/// only the tagging operation: the write of a pool that carries one is refused
/// 400 `InvalidParameterException` with the one sentence that names neither the
/// key nor the resource, and it stores nothing at all — no pool, no tag set and
/// no replica. A key outside that namespace is a key like any other on the same
/// surfaces.
///
/// The rows are the key forms of [`reserved_key_rows`], each driven through
/// every surface that writes a tag set with a pool: the pool's create, the
/// pool's update, and a replica's create — the surfaces beside the tagging
/// operation, which
/// `a_key_in_the_reserved_namespace_is_neither_written_nor_removed` covers.
#[tokio::test]
async fn a_pool_write_cannot_assign_a_key_in_the_reserved_namespace() {
    /// The Region the replica rows create a secondary replica in.
    const REPLICA_REGION: &str = "us-west-2";

    for (index, (case, key, reserved)) in reserved_key_rows().into_iter().enumerate() {
        // One emulator per row, so what a refused create stored is read off a
        // store this row alone wrote to.
        let router = router();
        let carried = tag_map(&[(key.as_str(), "forged")]);

        // The pool's CREATE, which assigns the set the pool starts with.
        let case_create = format!("CreateUserPool carrying {case}");
        let (status, payload) = call(
            &router,
            "CreateUserPool",
            &json!({
                "PoolName": format!("reserved-create-{index}"),
                "UserPoolTags": tags_body(&carried),
            }),
        )
        .await;
        if reserved {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "InvalidParameterException", SYSTEM_TAG_MESSAGE),
                "case {case_create:?}: the reserved namespace must be refused, got {status} \
                 with {payload}"
            );
            // And the refused create built no pool at all.
            let listed = ok(&router, "ListUserPools", &json!({ "MaxResults": 60 })).await;
            assert_eq!(
                listed["UserPools"].as_array().map(Vec::len),
                Some(0),
                "case {case_create:?}: a refused create must store no pool, got {listed}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case_create:?}: a key outside the namespace is a key like any other, got \
                 {status} with {payload}"
            );
            let created = payload["UserPool"]["Id"].as_str().unwrap_or_else(|| {
                panic!("case {case_create:?}: a minted pool id, got {payload}")
            });
            let described = described_tags(&router, &case_create, created).await;
            assert_eq!(
                described, carried,
                "case {case_create:?}: the pool must hold the set its create assigned, got \
                 {described:?}"
            );
        }

        // The pool's UPDATE, on a pool that already holds a set of its own.
        let case_update = format!("UpdateUserPool carrying {case}");
        let (user_pool_id, pool_arn) = pool(&router, &format!("reserved-update-{index}")).await;
        let stored = tag_map(&[("Environment", "Production")]);
        ok(
            &router,
            "TagResource",
            &json!({ "ResourceArn": pool_arn, "Tags": tags_body(&stored) }),
        )
        .await;
        let (status, payload) = call(
            &router,
            "UpdateUserPool",
            &json!({ "UserPoolId": &user_pool_id, "UserPoolTags": tags_body(&carried) }),
        )
        .await;
        let expected = if reserved {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "InvalidParameterException", SYSTEM_TAG_MESSAGE),
                "case {case_update:?}: the reserved namespace must be refused, got {status} \
                 with {payload}"
            );
            // The entries both sets share, which are the ones the pool holds
            // under the same value the new set assigns.
            stored
                .iter()
                .filter(|(key, value)| carried.get(*key) == Some(*value))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        } else {
            assert_eq!(
                status, 200,
                "case {case_update:?}: a key outside the namespace is a key like any other, got \
                 {status} with {payload}"
            );
            carried.clone()
        };
        let described = described_tags(&router, &case_update, &user_pool_id).await;
        assert_eq!(
            described, expected,
            "case {case_update:?}: the pool must hold {expected:?}, got {described:?}"
        );

        // The REPLICA's create, which assigns the set the replica keeps
        // independently of the pool's own.
        let case_replica = format!("CreateUserPoolReplica carrying {case}");
        let (replica_pool, replica_pool_arn) =
            pool(&router, &format!("reserved-replica-{index}")).await;
        let (status, payload) = call(
            &router,
            "CreateUserPoolReplica",
            &json!({
                "UserPoolId": &replica_pool,
                "RegionName": REPLICA_REGION,
                "UserPoolTags": tags_body(&carried),
            }),
        )
        .await;
        let replica_arn = arn_in_region(&replica_pool_arn, REPLICA_REGION);
        if reserved {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "InvalidParameterException", SYSTEM_TAG_MESSAGE),
                "case {case_replica:?}: the reserved namespace must be refused, got {status} \
                 with {payload}"
            );
            // And the refused create stored no replica: the pool lists its
            // primary alone.
            let listed = ok(
                &router,
                "ListUserPoolReplicas",
                &json!({ "UserPoolId": &replica_pool }),
            )
            .await;
            assert_eq!(
                listed["UserPoolReplicas"].as_array().map(Vec::len),
                Some(1),
                "case {case_replica:?}: a refused create must store no replica, got {listed}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case_replica:?}: a key outside the namespace is a key like any other, got \
                 {status} with {payload}"
            );
            let listed = listed_tags(&router, &case_replica, &replica_arn).await;
            assert_eq!(
                listed, carried,
                "case {case_replica:?}: the replica must hold the set its create assigned, got \
                 {listed:?}"
            );
        }
    }
}
