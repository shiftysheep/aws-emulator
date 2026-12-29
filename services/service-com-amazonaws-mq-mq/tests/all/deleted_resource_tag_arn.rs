// SPDX-License-Identifier: CC0-1.0

//! The tagging surface's answer for the ARN of a resource this service DELETED, driven
//! over the wire.
//!
//! RULE: a tag operation's `ResourceArn` that names a taggable resource this service
//! minted and has since deleted is answered on the ARN itself — `CreateTags` and
//! `DeleteTags` are refused with the modelled `BadRequestException` (HTTP 400,
//! `errorAttribute` naming the ARN member, the sentence naming the value the request
//! sent) and `ListTags` reports the empty tag set the deletion left at the modelled 200 —
//! while the resource's OWN read still answers the per-resource `NotFoundException`
//! (HTTP 404) with that resource's own sentence. So the ARN-shaped surface reports a
//! dangling ARN as a bad request and the id-shaped one as a missing resource.
//!
//! The table spans what the rule generalises over: both kinds of resource this service
//! holds a tag set for, the tag sets the resource carried when it was deleted (none, one,
//! several), the ARN sent verbatim and percent-encoded the way an AWS SDK sends a path
//! label, and the refusal repeated so it is shown to be the ARN's state rather than a
//! one-shot answer. The contrast rows — an ARN of the same kinds this service never held,
//! and a live resource — come from [`crate::resource_tags`], which crosses every class
//! with every tag operation.

use serde_json::Value;
use std::collections::BTreeMap;

use service_com_amazonaws_mq_mq::state::resource_arn_does_not_exist_message;

use crate::broker_lifecycle::{string_at, Mq};
use crate::configuration_not_found_wording::expected_message;
use crate::resource_tags::{create_taggable, expected_tags, tag_object, tags_of, Taggable};

/// One row: a resource of this kind, created carrying `created_with` and tagged with
/// `added` before it is deleted.
struct Row {
    name: &'static str,
    kind: Taggable,
    created_with: &'static [(&'static str, &'static str)],
    added: &'static [(&'static str, &'static str)],
}

/// Rows differing along the kind of resource and the tag set the deletion took with it.
const ROWS: &[Row] = &[
    Row {
        name: "deleted-untagged-c",
        kind: Taggable::Configuration,
        created_with: &[],
        added: &[],
    },
    Row {
        name: "deleted-one-tag-c",
        kind: Taggable::Configuration,
        created_with: &[("stage", "review")],
        added: &[("tier", "live")],
    },
    Row {
        name: "deleted-several-tags-c",
        kind: Taggable::Configuration,
        created_with: &[("stage", "review"), ("owner", "ops")],
        added: &[("tier", "live"), ("team", "payments")],
    },
    Row {
        name: "deleted-untagged-b",
        kind: Taggable::Broker,
        created_with: &[],
        added: &[],
    },
    Row {
        name: "deleted-several-tags-b",
        kind: Taggable::Broker,
        created_with: &[("stage", "review")],
        added: &[("tier", "live"), ("team", "payments")],
    },
];

/// The ARN percent-encoded the way an AWS SDK sends a path label, so the same value
/// reaches the handler through both spellings of the one request.
fn percent_encoded(resource_arn: &str) -> String {
    resource_arn.replace(':', "%3A").replace('/', "%2F")
}

/// RULE: once the resource behind an ARN this service minted is deleted, both tag
/// mutations are refused as the bad ARN they now name, and the tag read reports the empty
/// set the deletion left.
#[tokio::test]
async fn a_deleted_resources_arn_is_a_bad_request_to_a_tag_mutation() {
    let mq = Mq::new("eu-west-2");

    for row in ROWS {
        let (arn, describe_path) =
            create_taggable(&mq, row.kind, row.name, row.created_with).await;
        if !row.added.is_empty() {
            let (status, code, answer) = mq.create_tags(&arn, tag_object(row.added)).await;
            assert_eq!(
                status, 204,
                "setup {:?}: tagging the live resource must answer 204, got {status} {code:?} \
                 {answer:?}",
                row.name
            );
        }
        // The live resource reports what the writes left, so the rows below are about the
        // deletion rather than about a resource that never carried a tag.
        let mut held = expected_tags(row.created_with);
        held.extend(expected_tags(row.added));
        let (status, code, listed) = mq.list_tags(&arn).await;
        assert_eq!(
            (status, tags_of(&listed)),
            (200, held),
            "setup {:?}: the live resource must report its tags, got {status} {code:?} \
             {listed:?}",
            row.name
        );

        let (status, deleted) = mq.call("DELETE", &describe_path, None).await;
        assert_eq!(
            status, 200,
            "setup {:?}: the resource must be deleted, got {status} {deleted:?}",
            row.name
        );

        // Both mutations, over both spellings of the one ARN, twice: the refusal is the
        // ARN's state, so a retry is answered identically and stores nothing.
        let sentence = resource_arn_does_not_exist_message(&arn);
        for attempt in ["the first attempt", "the retry"] {
            for sent_as in [arn.clone(), percent_encoded(&arn)] {
                let refusals: Vec<(&str, (u16, String, Value))> = vec![
                    (
                        "CreateTags",
                        mq.create_tags(&sent_as, tag_object(&[("late", "added")]))
                            .await,
                    ),
                    ("DeleteTags", mq.delete_tags(&sent_as, &["stage"]).await),
                ];
                for (operation, (status, code, answer)) in refusals {
                    let case = format!("{:?} {attempt}: {operation} on {sent_as:?}", row.name);
                    assert_eq!(
                        (status, code.as_str(), string_at(&answer, "/message")),
                        (400, "BadRequestException", sentence.clone()),
                        "case {case:?}: expected 400 BadRequestException {sentence:?}, got \
                         {status} {code:?} {answer:?}"
                    );
                    assert_eq!(
                        answer.pointer("/errorAttribute").and_then(Value::as_str),
                        Some("resource-arn"),
                        "case {case:?}: the refusal must name the member at fault, got {answer:?}"
                    );
                }

                // The read answers the ARN with the empty tag set the deletion left, and
                // the refused mutations above added nothing to it.
                let case = format!("{:?} {attempt}: ListTags on {sent_as:?}", row.name);
                let (status, code, answer) = mq.list_tags(&sent_as).await;
                assert_eq!(
                    (status, tags_of(&answer)),
                    (200, BTreeMap::new()),
                    "case {case:?}: expected 200 with an empty tag map, got {status} {code:?} \
                     {answer:?}"
                );
            }
        }
    }
}

/// RULE, the contrast: the resource's OWN read of the same deleted resource stays the
/// per-resource missing-resource refusal — HTTP 404, `NotFoundException` and that
/// resource's own sentence — so the two surfaces answer one deletion differently.
#[tokio::test]
async fn the_deleted_resources_own_read_stays_a_missing_resource() {
    let mq = Mq::new("eu-west-2");

    for row in ROWS {
        let name = format!("own-read-{}", row.name);
        let (arn, describe_path) = create_taggable(&mq, row.kind, &name, row.created_with).await;
        let (status, deleted) = mq.call("DELETE", &describe_path, None).await;
        assert_eq!(
            status, 200,
            "setup {name:?}: the resource must be deleted, got {status} {deleted:?}"
        );

        let (status, code, answer) = mq
            .call_with_code("GET", &describe_path, None)
            .await;
        assert_eq!(
            (status, code.as_str()),
            (404, "NotFoundException"),
            "case {name:?}: the resource's own read must stay a missing resource, got \
             {status} {code:?} {answer:?}"
        );
        if row.kind == Taggable::Configuration {
            // The id-shaped surface words it for the identifier the request carried.
            let id = describe_path.rsplit('/').next().unwrap_or_default();
            let wording = expected_message("DescribeConfiguration", id);
            assert_eq!(
                string_at(&answer, "/message"),
                wording,
                "case {name:?}: expected the sentence {wording:?}, got {answer:?}"
            );
        }

        // And the tag surface answers the very same deletion on the ARN.
        let (status, code, refused) = mq
            .create_tags(&arn, tag_object(&[("late", "added")]))
            .await;
        assert_eq!(
            (status, code.as_str(), string_at(&refused, "/message")),
            (
                400,
                "BadRequestException",
                resource_arn_does_not_exist_message(&arn)
            ),
            "case {name:?}: the tag surface must answer the ARN, got {status} {code:?} \
             {refused:?}"
        );
    }
}
