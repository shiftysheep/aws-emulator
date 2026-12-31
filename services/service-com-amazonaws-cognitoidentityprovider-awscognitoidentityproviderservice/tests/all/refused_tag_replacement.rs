// SPDX-License-Identifier: CC0-1.0

//! What a REFUSED `UpdateUserPool` leaves of a pool's tags, over the wire
//! (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE: `UserPoolTags` on an update REPLACES the pool's tag set as a whole, and
//! the replacement happens before the keys the new set carries are judged: every
//! entry the pool holds that the new set does not assign the same value to is
//! removed first. So a request then refused for carrying a key in the namespace
//! Amazon Web Services keeps for its own tags ([`SYSTEM_TAG_MESSAGE`], 400
//! `InvalidParameterException`) leaves the pool holding exactly the entries BOTH
//! sets share: no value the refused set carried is assigned.
//!
//! The rows span what the rule generalises over, so no row is the rule: how many
//! entries the two sets share (both of them, one, none), whether a shared KEY
//! carries a different VALUE in the new set, how many keys the new set omits,
//! whether it carries a reserved key at all, and the READER the remaining set is
//! read back through (`ListTagsForResource` and `DescribeUserPool`).

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeMap;

use crate::error_wire::{call, error_code, ok, router, REFUSED};

/// The sentence a write carrying a key in the reserved namespace is refused with.
const SYSTEM_TAG_MESSAGE: &str = "Caller is an end user and not allowed to mutate system tags";

/// The prefix of the namespace Amazon Web Services keeps for its own tags.
const RESERVED_KEY: &str = "aws:owner";

/// A tag set as this suite compares them.
type TagSet = BTreeMap<String, String>;

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A tag set from its entries.
fn tags(entries: &[(&str, &str)]) -> TagSet {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// `set` as a request member.
fn body_of(set: &TagSet) -> Value {
    let mut body = Map::new();
    for (key, value) in set {
        body.insert(key.clone(), json!(value));
    }
    Value::Object(body)
}

/// A pool holding `set`, answering `(UserPoolId, Arn)`.
async fn pool_holding(router: &MultiServiceRouter, name: &str, set: &TagSet) -> (String, String) {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({ "PoolName": name, "UserPoolTags": body_of(set) }),
    )
    .await;
    let pool = &created["UserPool"];
    (
        pool["Id"].as_str().expect("a minted pool id").to_string(),
        pool["Arn"].as_str().expect("a pool ARN").to_string(),
    )
}

/// The tag set `ListTagsForResource` reports for `arn`.
async fn listed_tags(router: &MultiServiceRouter, arn: &str) -> TagSet {
    let listed = ok(router, "ListTagsForResource", &json!({ "ResourceArn": arn })).await;
    listed["Tags"]
        .as_object()
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tag set `DescribeUserPool` reports for `user_pool_id`.
async fn described_tags(router: &MultiServiceRouter, user_pool_id: &str) -> TagSet {
    let described = ok(
        router,
        "DescribeUserPool",
        &json!({ "UserPoolId": user_pool_id }),
    )
    .await;
    described["UserPool"]["UserPoolTags"]
        .as_object()
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_refused_tag_replacement_leaves_the_keys_both_sets_share() {
    let router = router();

    // (case, the set the pool holds, the set the update carries, whether that set
    // carries a reserved key)
    let rows: Vec<(&str, TagSet, TagSet, bool)> = vec![
        (
            "a reserved key beside one of the two keys the pool holds",
            tags(&[("sim2real", "checked"), ("stage", "first")]),
            tags(&[("sim2real", "checked"), (RESERVED_KEY, "forged")]),
            true,
        ),
        (
            "a reserved key beside both keys the pool holds",
            tags(&[("sim2real", "checked"), ("stage", "first")]),
            tags(&[
                ("sim2real", "checked"),
                ("stage", "first"),
                (RESERVED_KEY, "forged"),
            ]),
            true,
        ),
        (
            "a reserved key beside a shared key whose value it changes",
            tags(&[("sim2real", "checked"), ("stage", "first")]),
            tags(&[
                ("sim2real", "checked"),
                ("stage", "second"),
                (RESERVED_KEY, "forged"),
            ]),
            true,
        ),
        (
            "a reserved key and no key the pool holds",
            tags(&[("sim2real", "checked"), ("stage", "first")]),
            tags(&[("owner", "team"), (RESERVED_KEY, "forged")]),
            true,
        ),
        (
            "a reserved key alone",
            tags(&[("sim2real", "checked")]),
            tags(&[(RESERVED_KEY, "forged")]),
            true,
        ),
        (
            // The control: a set with no reserved key replaces the pool's own
            // whole, which is the same replacement the rows above are refused
            // half-way through.
            "no reserved key at all",
            tags(&[("sim2real", "checked"), ("stage", "first")]),
            tags(&[("sim2real", "rechecked"), ("owner", "team")]),
            false,
        ),
    ];

    for (index, (case, held, carried, reserved)) in rows.into_iter().enumerate() {
        let (user_pool_id, arn) =
            pool_holding(&router, &format!("tag-replacement-{index}"), &held).await;
        assert_eq!(
            listed_tags(&router, &arn).await,
            held,
            "case {case:?}: the pool must start from the set its create assigned"
        );

        let answered = call(
            &router,
            "UpdateUserPool",
            &json!({ "UserPoolId": &user_pool_id, "UserPoolTags": body_of(&carried) }),
        )
        .await;
        let expected: TagSet = if reserved {
            assert_eq!(
                (
                    answered.status,
                    error_code(&answered.payload),
                    error_message(&answered.payload)
                ),
                (REFUSED, "InvalidParameterException", SYSTEM_TAG_MESSAGE),
                "case {case:?}: expected the reserved-namespace refusal, got {} with {}",
                answered.status,
                answered.payload
            );
            // The entries both sets share, which are the ones the pool holds
            // under the same value the new set assigns: the refused set assigned
            // none of its own.
            held.iter()
                .filter(|(key, value)| carried.get(*key) == Some(*value))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        } else {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: a set with no reserved key must be served, got {} with {}",
                answered.status, answered.payload
            );
            carried.clone()
        };

        assert_eq!(
            listed_tags(&router, &arn).await,
            expected,
            "case {case:?}: ListTagsForResource must report {expected:?}"
        );
        assert_eq!(
            described_tags(&router, &user_pool_id).await,
            expected,
            "case {case:?}: DescribeUserPool must report {expected:?}"
        );
    }
}
