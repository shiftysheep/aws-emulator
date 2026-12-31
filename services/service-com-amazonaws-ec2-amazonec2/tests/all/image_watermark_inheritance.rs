// SPDX-License-Identifier: CC0-1.0

//! The watermarks a DERIVATIVE image inherits, end to end over the wire the service speaks
//! (`ec2Query`, through the crate's shared [`super::ec2_query`] harness).
//!
//! The rule under test: "WATERMARKS ARE INHERITED BY DERIVATIVE IMAGES CREATED WITH
//! `CopyImage`" (`AttachImageWatermark`), and every member of an inherited watermark names the
//! AMI the watermark was ORIGINALLY attached to — "the ID of the AMI to which the watermark was
//! originally attached" (`ImageWatermark$SourceImageId`), its Region and its creation time — so
//! the copy carries the source's rows UNCHANGED and is selected by the same
//! `image-watermark.watermark-key` filter the source is. The copy's list is its OWN: "removing
//! a watermark from an image does not affect derivative images that already carry the
//! watermark" (`DetachImageWatermark`), so a detach from the source leaves the copy carrying
//! it, and an image derived from a source carrying none inherits none.
//!
//! The rows span what the rule generalises over — the watermark NAME, across the character set
//! the member publishes ("alphanumeric characters, parentheses, square brackets, spaces,
//! periods, slashes, dashes, single quotes, at-signs, or underscores") and both ends of its
//! length — and the number of watermarks a source carries, so no row is the specification.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec};

use super::ec2_query::{element, elements, filters, indexed, unescaped};
use super::wire::{child_text, document};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// Watermark names spanning the published character set and both ends of the modelled
/// `@length` (3..128): the shortest name the rule admits, one carrying every punctuation the
/// sentence lists, and the longest one.
fn watermark_names() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest name the rule admits", "ok1".to_string()),
        (
            "a name carrying every punctuation the rule lists",
            "(origin) [prod] a.b/c-d'e@f_g".to_string(),
        ),
        ("the longest name the rule admits", "w".repeat(128)),
    ]
}

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `action` call that must be served, answering its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = super::ec2_query::call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status} with body {body}"
    );
    body
}

/// One private AMI of the calling account, named `name`, as a register would store it.
fn seed(engine: &engine::InMemoryEngine, name: &str) -> String {
    engine.state::<Ec2State>().lock().insert_image(ImageSpec {
        name: name.to_string(),
        region: Some(REGION.to_string()),
        ..ImageSpec::default()
    })
}

/// The watermarks `DescribeImages` reports for `image_id`, as `(key, source image id, source
/// Region)` rows in the order they are reported.
async fn watermarks_of(
    router: &MultiServiceRouter,
    case: &str,
    image_id: &str,
) -> Vec<(String, String, String)> {
    let body = ok(
        router,
        case,
        "DescribeImages",
        &indexed("ImageId", &[image_id]),
    )
    .await;
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
        .filter(|node| child_text(*node, "watermarkKey").is_some())
        .map(|node| {
            (
                unescaped(&child_text(node, "watermarkKey").unwrap_or_default()),
                child_text(node, "sourceImageId").unwrap_or_default(),
                child_text(node, "sourceImageRegion").unwrap_or_default(),
            )
        })
        .collect()
}

/// Copy `source` under `name` and answer the copy's id.
async fn copy_of(router: &MultiServiceRouter, case: &str, source: &str, name: &str) -> String {
    let body = ok(
        router,
        case,
        "CopyImage",
        &[
            p("SourceImageId", source),
            p("SourceRegion", REGION),
            p("Name", name),
        ],
    )
    .await;
    element(&body, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: the copy must mint an AMI: {body}"))
}

/// RULE: a copy carries the source's watermarks unchanged, keeps them when the source detaches
/// them, and is found by the watermark-key filter.
#[tokio::test]
async fn a_copy_inherits_the_sources_watermarks_and_outlives_their_detach() {
    for (case, name) in watermark_names() {
        let (router, engine) = super::ec2_query::emulator();
        let source = seed(&engine, "watermarked-source");

        let attached = ok(
            &router,
            case,
            "AttachImageWatermark",
            &[p("ImageId", &source), p("WatermarkName", &name)],
        )
        .await;
        let key = element(&attached, "watermarkKey")
            .map(|key| unescaped(&key))
            .unwrap_or_else(|| panic!("case {case:?}: the attach must answer a key: {attached}"));
        assert!(
            key.ends_with(&format!(":{name}")),
            "case {case:?}: the key is accountId:watermarkName, got {key:?}"
        );

        let on_source = watermarks_of(&router, case, &source).await;
        let copy = copy_of(&router, case, &source, "copy-of-the-watermarked-source").await;
        let on_copy = watermarks_of(&router, case, &copy).await;
        assert_eq!(
            on_copy, on_source,
            "case {case:?}: the copy must carry the source's watermarks unchanged, naming the \
             AMI they were originally attached to"
        );
        assert_eq!(
            on_copy
                .iter()
                .map(|(key, _, _)| key.clone())
                .collect::<Vec<String>>(),
            vec![key.clone()],
            "case {case:?}: the copy carries exactly the source's key"
        );

        // "Removing a watermark from an image does not affect derivative images that already
        // carry the watermark": the copy's list is its own.
        let detached = ok(
            &router,
            case,
            "DetachImageWatermark",
            &[p("ImageId", &source), p("WatermarkKey", &key)],
        )
        .await;
        assert_eq!(
            element(&detached, "return").as_deref(),
            Some("true"),
            "case {case:?}: the detach must report that it removed one: {detached}"
        );
        assert!(
            watermarks_of(&router, case, &source).await.is_empty(),
            "case {case:?}: the source must carry none after the detach"
        );
        let after = watermarks_of(&router, case, &copy).await;
        assert_eq!(
            after
                .iter()
                .map(|(key, _, _)| key.clone())
                .collect::<Vec<String>>(),
            vec![key.clone()],
            "case {case:?}: the copy must still carry the inherited key, got {after:?}"
        );

        // And the key filter follows the copy: the source no longer carries the key, so the
        // filter reports the copy alone.
        let selected = ok(
            &router,
            case,
            "DescribeImages",
            &filters(&[("image-watermark.watermark-key", &[key.as_str()])]),
        )
        .await;
        assert_eq!(
            elements(&selected, "imageId"),
            vec![copy.clone()],
            "case {case:?}: the watermark-key filter must report the copy alone, got {selected}"
        );
    }
}

/// RULE: every watermark a source carries is inherited, and a source carrying none passes none
/// on.
#[tokio::test]
async fn a_copy_inherits_every_watermark_the_source_carries_and_none_it_does_not() {
    let (router, engine) = super::ec2_query::emulator();
    let case = "a source carrying three watermarks";
    let source = seed(&engine, "many-watermarks-source");
    for (_, name) in watermark_names() {
        ok(
            &router,
            case,
            "AttachImageWatermark",
            &[p("ImageId", &source), p("WatermarkName", &name)],
        )
        .await;
    }
    let on_source = watermarks_of(&router, case, &source).await;
    assert_eq!(
        on_source.len(),
        watermark_names().len(),
        "case {case:?}: each attach adds a row, got {on_source:?}"
    );
    let copy = copy_of(&router, case, &source, "copy-of-many-watermarks").await;
    assert_eq!(
        watermarks_of(&router, case, &copy).await,
        on_source,
        "case {case:?}: the copy must carry every one of them, unchanged"
    );

    let case = "a source carrying none";
    let bare = seed(&engine, "bare-source");
    let copy = copy_of(&router, case, &bare, "copy-of-the-bare-source").await;
    assert!(
        watermarks_of(&router, case, &copy).await.is_empty(),
        "case {case:?}: nothing is inherited from a source that carries none"
    );
}
