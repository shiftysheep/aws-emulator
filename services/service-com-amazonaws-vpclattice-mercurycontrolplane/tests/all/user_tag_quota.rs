// SPDX-License-Identifier: CC0-1.0

//! The USER-TAG QUOTA: how many tags of its own a caller may leave on one resource of this
//! service.
//!
//! RULE: a write that would leave a resource carrying more user tags than one resource may
//! carry is refused with HTTP 400 and the service's own sentence for the quota, and nothing is
//! stored — whichever write it is, and before anything else the request asks for is resolved.
//! The tags AWS applies itself, under the reserved `aws:` prefix, are not the caller's and do
//! not count against it; the tag set a resource is left with is what the quota is read over,
//! so replacing a held key adds nothing to it.
//!
//! The rows differ along what the rule generalises over: WHICH write applies the tags (four
//! creates and the tag call), how many tags it carries (the quota itself, one past it, well
//! past it), and whether the set mixes the caller's own keys with the reserved ones.
//!
//! The quota is tighter than the modelled `TagMap` ceiling
//! (`smithy_query(query="shape",shape="TagMap")`: `len ..200`), which the request boundary
//! refuses a larger map with its own clause for — `validation_exception_body.rs` pins that
//! refusal, and this suite pins the one the handlers apply underneath it.

use serde_json::{json, Value};

use crate::resource_policy::{list_tags, listed_tags, tag_resource};
use crate::target_groups::A_VPC;
use crate::vpclattice_service_slice::{message_of, Answer, Lattice};

/// How many of the caller's OWN tags one resource may be left carrying.
const USER_TAG_MAX: usize = 50;

/// The service's sentence for a write past the quota: fixed text over the quota itself,
/// naming neither the resource nor how many tags were submitted.
const RESULTANT_TAG_SET_MESSAGE: &str =
    "The resultant tag set must not have more than 50 user tags.";

/// The prefix AWS reserves for the tags IT applies, which are not the caller's own. A
/// deployment that provisions a resource of this service writes its own records under it, so
/// such a key reaches this service's creates.
const RESERVED_PREFIX: &str = "aws:cloudformation:";

/// A tag map holding `user` keys of the caller's own and `reserved` keys under the prefix AWS
/// applies its records with.
fn tags(user: usize, reserved: usize) -> Value {
    let mut map = serde_json::Map::new();
    for index in 0..user {
        map.insert(format!("key-{index:03}"), json!("v"));
    }
    for index in 0..reserved {
        map.insert(format!("{RESERVED_PREFIX}record-{index}"), json!("v"));
    }
    Value::Object(map)
}

/// One write that applies tags, named as the operation it is, with the request it sends for a
/// given tag map.
struct Applying {
    case: &'static str,
    /// The request this write sends, with `tags` already inside it.
    request: fn(Value) -> (&'static str, &'static str, Value),
}

/// `CreateServiceNetwork`.
fn create_service_network(tags: Value) -> (&'static str, &'static str, Value) {
    (
        "POST",
        "/servicenetworks",
        json!({ "name": "tag-quota-net", "tags": tags }),
    )
}

/// `CreateService`.
fn create_service(tags: Value) -> (&'static str, &'static str, Value) {
    (
        "POST",
        "/services",
        json!({ "name": "tag-quota-svc", "tags": tags }),
    )
}

/// `CreateTargetGroup`.
fn create_target_group(tags: Value) -> (&'static str, &'static str, Value) {
    (
        "POST",
        "/targetgroups",
        json!({
            "name": "tag-quota-tg",
            "type": "IP",
            "config": { "protocol": "HTTP", "vpcIdentifier": A_VPC },
            "tags": tags,
        }),
    )
}

/// `CreateAccessLogSubscription`, naming a destination NOTHING holds: the tag set is settled
/// before the destination is resolved, so the quota is what the request is refused over rather
/// than the missing destination.
fn create_access_log_subscription(tags: Value) -> (&'static str, &'static str, Value) {
    (
        "POST",
        "/accesslogsubscriptions",
        json!({
            "resourceIdentifier": "sn-00000000000000000",
            "destinationArn": "arn:aws:s3:::sim2real-tag-quota-absent",
            "tags": tags,
        }),
    )
}

fn applying_writes() -> Vec<Applying> {
    vec![
        Applying {
            case: "CreateServiceNetwork",
            request: create_service_network,
        },
        Applying {
            case: "CreateService",
            request: create_service,
        },
        Applying {
            case: "CreateTargetGroup",
            request: create_target_group,
        },
        Applying {
            case: "CreateAccessLogSubscription, whose destination nothing holds",
            request: create_access_log_subscription,
        },
    ]
}

/// The quota, one past it and well past it.
const REFUSED_COUNTS: [usize; 2] = [USER_TAG_MAX + 1, USER_TAG_MAX + 11];

#[tokio::test]
async fn a_create_past_the_user_tag_quota_is_refused_and_stores_nothing() {
    for write in applying_writes() {
        for count in REFUSED_COUNTS {
            let lattice = Lattice::new();
            let case = format!("{} with {count} tags", write.case);
            let (method, path, body) = (write.request)(tags(count, 0));
            let answer: Answer = lattice.call(method, path, Some(body)).await;
            assert_eq!(
                (answer.status, answer.error_code.as_deref()),
                (400, Some("ValidationException")),
                "case {case:?}: expected the 400 the quota is refused with, got {} / {}",
                answer.status,
                answer.body
            );
            assert_eq!(
                message_of(&case, &answer),
                RESULTANT_TAG_SET_MESSAGE,
                "case {case:?}: expected the quota's own sentence, got {}",
                answer.body
            );
        }
    }
}

#[tokio::test]
async fn a_create_at_the_user_tag_quota_is_accepted_and_the_reserved_keys_do_not_count() {
    // (case, how many of the caller's own tags, how many reserved ones beside them)
    for (case, user, reserved) in [
        ("one tag", 1, 0),
        ("the whole quota", USER_TAG_MAX, 0),
        ("the whole quota beside the reserved records", USER_TAG_MAX, 3),
        ("reserved records alone", 0, 3),
    ] {
        for write in applying_writes() {
            let lattice = Lattice::new();
            let case = format!("{}, {case}", write.case);
            let submitted = tags(user, reserved);
            let expected = submitted.as_object().map(serde_json::Map::len);
            let (method, path, body) = (write.request)(submitted.clone());
            let answer = lattice.call(method, path, Some(body)).await;
            // The access-log create is the one row whose OTHER half cannot resolve: its
            // destination is held by nothing, which is the modelled 404 and not this rule.
            if answer.status == 404 {
                assert_eq!(
                    answer.error_code.as_deref(),
                    Some("ResourceNotFoundException"),
                    "case {case:?}: a create whose tags are accepted may only fail over what it \
                     names, got {}",
                    answer.body
                );
                continue;
            }
            assert_eq!(
                answer.status, 201,
                "case {case:?}: expected the create to be accepted, got {} / {}",
                answer.status, answer.body
            );
            // Every tag the create carried is on the resource, reserved keys included.
            let listed = listed_tags(&case, &list_tags(&lattice, &answer.str_field("arn")).await);
            assert_eq!(
                Some(listed.len()),
                expected,
                "case {case:?}: expected every submitted tag on the resource, got {listed:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_tag_call_is_held_to_the_quota_over_the_set_it_would_leave() {
    let lattice = Lattice::new();
    let created = lattice
        .create_service_network(json!({
            "name": "tag-quota-accumulated",
            "tags": tags(USER_TAG_MAX - 1, 0),
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "the fixture service network must be created, got {} / {}",
        created.status, created.body
    );
    let arn = created.str_field("arn");

    // One more key reaches the quota exactly, so it is written.
    let accepted = tag_resource(
        &lattice,
        &arn,
        &[("key-last".to_string(), "v".to_string())],
    )
    .await;
    assert_eq!(
        accepted.status, 204,
        "case the key that reaches the quota: expected 204, got {} / {}",
        accepted.status, accepted.body
    );

    // The next NEW key would leave the resource past it, and is refused with nothing written.
    let refused = tag_resource(
        &lattice,
        &arn,
        &[("key-over".to_string(), "v".to_string())],
    )
    .await;
    assert_eq!(
        (refused.status, refused.error_code.as_deref()),
        (400, Some("ValidationException")),
        "case one key past the quota: expected the 400, got {} / {}",
        refused.status,
        refused.body
    );
    assert_eq!(
        message_of("one key past the quota", &refused),
        RESULTANT_TAG_SET_MESSAGE,
        "case one key past the quota: expected the quota's own sentence, got {}",
        refused.body
    );

    // Replacing a HELD key leaves the same set, so it is accepted at the quota; a reserved
    // record is not the caller's own tag and is accepted beside them.
    for (case, key) in [
        ("replacing a held key", "key-000".to_string()),
        (
            "a reserved record beside the quota",
            format!("{RESERVED_PREFIX}stack-name"),
        ),
    ] {
        let answer = tag_resource(&lattice, &arn, &[(key.clone(), "w".to_string())]).await;
        assert_eq!(
            answer.status, 204,
            "case {case:?}: expected 204, got {} / {}",
            answer.status, answer.body
        );
    }
    let held = listed_tags("the resource at the quota", &list_tags(&lattice, &arn).await);
    assert_eq!(
        held.len(),
        USER_TAG_MAX + 1,
        "case the resource at the quota: expected the quota's worth of the caller's own tags \
         and the one reserved record, got {held:?}"
    );
}
