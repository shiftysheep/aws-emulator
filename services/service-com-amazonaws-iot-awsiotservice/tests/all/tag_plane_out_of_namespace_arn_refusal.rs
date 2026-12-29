// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of how the TAG plane refuses a `resourceArn` it can read NO
//! resource of this service's namespace out of — another vendor's ARN, or an ARN of this
//! namespace carrying no resource identifier.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK
//! client would see: the status, the `x-amzn-errortype` header it resolves the error shape
//! from, and the `message` it surfaces.
//!
//! The rule under test: `TagResource`, `UntagResource` and `ListTagsForResource` address
//! their resource by `resourceArn` alone, and a value that addresses no resource of THIS
//! service's ARN namespace is refused on the input — the modelled `InvalidRequestException`
//! (HTTP 400, `smithy_query(query="operation",operation="TagResource")`) with the sentence
//! AWS states for that class, `Invalid arn in request`, which is ENTIRELY FIXED TEXT: it
//! quotes neither the offending value, nor the member it arrived at, nor anything of this
//! account's state. The refusal is about the ARN as a whole, so it is the same sentence
//! whichever vendor's resource the value names, and the three operations state it alike.
//!
//! The table spans what the rule generalises over rather than one recorded ARN: several
//! other AWS namespaces (including one whose vendor merely begins with this service's), both
//! resource-field spellings AWS writes (`<type>:<id>` and `<type>/<id>`), a partition other
//! than `aws`, an ARN with no account segment at all, and ARNs of this own namespace a
//! resource identifier cannot be read out of — crossed with all three operations of the
//! plane. The sibling suite `tests/all/tag_plane_resource_type_refusal.rs` covers the OTHER
//! refusal class, an ARN of this namespace whose resource TYPE carries no tag set, which
//! names that type instead; it also owns the wire harness both suites read the plane over.

use crate::tag_plane_resource_type_refusal::{iot_arn, Emulator, Reply, ACCOUNT_ID, REGION};

/// The sentence AWS refuses a `resourceArn` addressing no IoT resource with, recorded
/// against the real service: the whole message, with no part of the request in it.
const INVALID_ARN_MESSAGE: &str = "Invalid arn in request";

/// `InvalidRequestException` as the plane's refusal has to classify such a value: a request
/// to be FIXED, and not a resource reported missing.
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The ARNs the tag plane can read no resource of this namespace out of.
///
/// The rows differ along what the rule generalises over — the vendor, the partition, the
/// resource-field separator, whether an account segment is written at all, and, for this own
/// namespace, whether an identifier follows the resource type — because none of that changes
/// the answer: the value addresses nothing this plane tags.
fn unreadable_resource_arns() -> Vec<(&'static str, String)> {
    vec![
        (
            "a Greengrass deployment, whose resource field is colon-separated",
            format!("arn:aws:greengrass:{REGION}:{ACCOUNT_ID}:deployments:c0ffee-7"),
        ),
        (
            "a Greengrass group, named with a slash-separated resource field",
            format!("arn:aws:greengrass:{REGION}:{ACCOUNT_ID}:/greengrass/groups/g-1"),
        ),
        (
            "a Lambda function in this account",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT_ID}:function:tag-plane-callback"),
        ),
        (
            "an IoT Wireless device, whose vendor merely begins with this service's",
            format!("arn:aws:iotwireless:{REGION}:{ACCOUNT_ID}:WirelessDevice/wd-1"),
        ),
        (
            "an IAM role, a region-less resource of this account",
            format!("arn:aws:iam::{ACCOUNT_ID}:role/iot-service-role"),
        ),
        (
            "an S3 bucket, written with no account segment at all",
            "arn:aws:s3:::tag-plane-bucket".to_string(),
        ),
        (
            "a Greengrass deployment in another partition",
            format!("arn:aws-cn:greengrass:cn-north-1:{ACCOUNT_ID}:deployments:c0ffee-8"),
        ),
        (
            "an ARN of this namespace whose resource field carries no identifier",
            iot_arn("thinggroup"),
        ),
        (
            "an ARN of this namespace whose identifier is empty",
            iot_arn("thinggroup/"),
        ),
        (
            "a package version ARN naming no version",
            iot_arn("package/firmware/version/"),
        ),
    ]
}

/// Assert that `reply` is the refusal such a value draws, and that the sentence carries no
/// part of the request: the text is fixed, so a client matching it matches for every input.
fn assert_unreadable_arn_refusal(case: &str, operation: &str, resource_arn: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 400,
        "case {case} / {operation}: expected HTTP 400, got {reply:?}"
    );
    assert_eq!(
        reply.error_code.as_deref(),
        Some(INVALID_REQUEST),
        "case {case} / {operation}: expected {INVALID_REQUEST}, got {reply:?}"
    );
    let message = reply.message();
    assert_eq!(
        message, INVALID_ARN_MESSAGE,
        "case {case} / {operation}: expected {INVALID_ARN_MESSAGE:?}, got {message:?}"
    );
    for echoed in [resource_arn, ACCOUNT_ID, "resourceArn"] {
        assert!(
            !message.contains(echoed),
            "case {case} / {operation}: the message must not quote {echoed:?}, got {message:?}"
        );
    }
}

/// All three operations of the plane refuse an ARN addressing no resource of this service's
/// namespace with AWS's fixed sentence, whichever namespace the value names.
#[tokio::test]
async fn the_tag_plane_refuses_an_arn_of_no_iot_resource_with_the_fixed_sentence() {
    let emulator = Emulator::new();

    for (case, resource_arn) in unreadable_resource_arns() {
        let replies = [
            (
                "ListTagsForResource",
                emulator.list_tags(&resource_arn).await,
            ),
            (
                "TagResource",
                emulator.tag(&resource_arn, "owner", "team-red").await,
            ),
            (
                "UntagResource",
                emulator.untag(&resource_arn, "owner").await,
            ),
        ];
        for (operation, reply) in replies {
            assert_unreadable_arn_refusal(case, operation, &resource_arn, &reply);
        }
    }
}

/// The refusals above write nothing: a resource of this namespace the plane DOES tag carries
/// exactly the tags it did, and the same writes against ITS ARN are accepted — so the refusal
/// is about the value the request named and not about the plane.
#[tokio::test]
async fn an_arn_of_no_iot_resource_leaves_a_taggable_resources_tags_untouched() {
    let emulator = Emulator::new();

    let created = emulator
        .call(
            "POST",
            "/thing-groups/namespace-refusal-group",
            Some(&serde_json::json!({ "tags": [{ "Key": "stage", "Value": "test" }] })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateThingGroup must answer 200, got {created:?}"
    );
    let group_arn = created
        .body
        .get("thingGroupArn")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("no thingGroupArn in {created:?}"))
        .to_string();
    let created_tags = vec![("stage".to_string(), "test".to_string())];

    for (case, resource_arn) in unreadable_resource_arns() {
        let tagged = emulator.tag(&resource_arn, "owner", "team-red").await;
        assert_unreadable_arn_refusal(case, "TagResource", &resource_arn, &tagged);
        let untagged = emulator.untag(&resource_arn, "stage").await;
        assert_unreadable_arn_refusal(case, "UntagResource", &resource_arn, &untagged);

        let read = emulator.list_tags(&group_arn).await;
        assert_eq!(
            (read.status, read.tags()),
            (200, created_tags.clone()),
            "case {case}: the refused writes must leave the thing group's tags untouched, \
             got {read:?}"
        );
    }

    // The very writes the rows above refused are accepted against an ARN of this namespace,
    // and read back through `ListTagsForResource`.
    let tagged = emulator.tag(&group_arn, "owner", "team-red").await;
    assert_eq!(
        tagged.status, 200,
        "the thing group's own ARN: TagResource must answer 200, got {tagged:?}"
    );
    let read = emulator.list_tags(&group_arn).await;
    assert_eq!(
        read.tags(),
        vec![
            ("owner".to_string(), "team-red".to_string()),
            ("stage".to_string(), "test".to_string()),
        ],
        "the thing group's own ARN: expected the written tag beside the created one, \
         got {read:?}"
    );
    let untagged = emulator.untag(&group_arn, "owner").await;
    assert_eq!(
        untagged.status, 200,
        "the thing group's own ARN: UntagResource must answer 200, got {untagged:?}"
    );
    let read = emulator.list_tags(&group_arn).await;
    assert_eq!(
        read.tags(),
        created_tags,
        "the thing group's own ARN: expected the created tags after the untag, got {read:?}"
    );
}
