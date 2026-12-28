// SPDX-License-Identifier: CC0-1.0

//! The tags an Amazon S3 Control resource a CloudFormation stack created carries, read back
//! through S3 Control's own tag read.
//!
//! The rule under test: **a resource CloudFormation provisions carries, in the service that owns
//! it, the stack-level `Tags` the stack operation supplied PLUS the three tags CloudFormation
//! records itself — `aws:cloudformation:stack-name`, `aws:cloudformation:stack-id` and
//! `aws:cloudformation:logical-id` — and a key the resource's own `Tags` property states keeps
//! the value that property gives it.** Two crates have to agree for that to hold
//! (CloudFormation stamps the tags onto the create it makes, S3 Control stores them and reports
//! them through `ListTagsForResource`), so the suite lives here rather than in either crate.
//!
//! The row is a Storage Lens group, which is the taggable type of that family a stack can
//! create on its own: the Access Grants location and grant are taggable too, but each needs the
//! account's instance beside it, and what the rule generalises over — that the set the owning
//! service reports is the declared set plus the propagated one — is the same for all of them.
//!
//! Every expected value is computed here from what the template declares plus the stack id
//! `DescribeStacks` reports, never read back out of the tag answer being checked. The resource
//! the tag read addresses is the ARN the STACK published for it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{authorization, opt_element, outputs_of, query, tag_set_of};

/// How long one poll waits before the next, and how many are made: the stack's own status
/// transitions are due on its clock, so the suite waits for the CONDITION rather than a span.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// See [`POLL_INTERVAL`].
const POLLS: usize = 1_200;

/// The signing name Amazon S3 Control shares with Amazon S3, and the account every call here is
/// made under.
const S3_SIGNING_NAME: &str = "s3";
const ACCOUNT: &str = "000000000000";

/// The tag keys CloudFormation records on every resource it provisions.
///
/// Source: the `aws:cloudformation:*` keys CloudFormation's own documentation names for a
/// stack's resources, which this emulator's CloudFormation crate carries as
/// `state::provisioning::{STACK_NAME_TAG, STACK_ID_TAG, LOGICAL_ID_TAG}`.
const STACK_NAME_TAG: &str = "aws:cloudformation:stack-name";
const STACK_ID_TAG: &str = "aws:cloudformation:stack-id";
const LOGICAL_ID_TAG: &str = "aws:cloudformation:logical-id";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_s3control_awss3controlservicev20180820::EmulatedService::new(engine),
    );
    router
}

/// The stack-level tags the deployment supplies, propagated to every resource it creates.
const STACK_TAGS: &[(&str, &str)] = &[("Owner", "platform"), ("Tier", "prod")];

/// The tags the group's own declaration states — one of which collides with a stack tag, which
/// the declaration's own value keeps.
const DECLARED_TAGS: &[(&str, &str)] = &[("Tier", "dev"), ("Service", "storage-insights")];

/// A stack-provisioned Storage Lens group carries the stack's tags, its own declared tags and
/// the three tags CloudFormation records — as S3 Control's own tag read reports them.
#[tokio::test]
async fn a_stack_stamps_its_provenance_onto_the_storage_lens_group_it_creates() {
    let region = "us-east-1";
    let router = build_router();
    let stack = "cfn-storage-lens-group-provenance";
    let group = "cfn-provenance-group";
    let template = json!({
        "Resources": {
            "Group": {
                "Type": "AWS::S3::StorageLensGroup",
                "Properties": {
                    "Name": group,
                    "Filter": { "MatchAnyPrefix": ["insights/"] },
                    "Tags": DECLARED_TAGS
                        .iter()
                        .map(|(key, value)| json!({ "Key": key, "Value": value }))
                        .collect::<Vec<_>>()
                }
            }
        },
        "Outputs": {
            "GroupArn": { "Value": { "Fn::GetAtt": ["Group", "StorageLensGroupArn"] } }
        }
    })
    .to_string();

    let mut members: Vec<(String, String)> = vec![
        ("StackName".to_string(), stack.to_string()),
        ("TemplateBody".to_string(), template),
    ];
    for (index, (key, value)) in STACK_TAGS.iter().enumerate() {
        let position = index + 1;
        members.push((format!("Tags.member.{position}.Key"), (*key).to_string()));
        members.push((format!("Tags.member.{position}.Value"), (*value).to_string()));
    }
    let borrowed: Vec<(&str, &str)> = members
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let (status, body) = query(
        &router,
        "cloudformation",
        region,
        "2010-05-15",
        "CreateStack",
        &borrowed,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {body}"
    );

    let mut described = String::new();
    for _ in 0..POLLS {
        let (status, reported) = query(
            &router,
            "cloudformation",
            region,
            "2010-05-15",
            "DescribeStacks",
            &[("StackName", stack)],
        )
        .await;
        assert_eq!(
            status, 200,
            "DescribeStacks {stack:?}: expected HTTP 200, got {status} with body {reported}"
        );
        described = reported;
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reached.ends_with("_IN_PROGRESS") && !reached.is_empty() {
            assert_eq!(
                reached, "CREATE_COMPLETE",
                "expected the stack to reach CREATE_COMPLETE, got {reached:?} with answer \
                 {described}"
            );
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    let stack_id = opt_element(&described, "StackId").unwrap_or_default();
    let arn = outputs_of(&described)
        .get("GroupArn")
        .cloned()
        .unwrap_or_else(|| panic!("expected the stack to publish the group's ARN, got {described}"));

    // The tag read is made on the handle the STACK published, as a client holding only that
    // output would make it.
    let host = format!("{S3_SIGNING_NAME}.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("https://{host}/v20180820/tags/{arn}"))
        .header("host", host)
        .header("authorization", authorization(S3_SIGNING_NAME, region))
        .header("x-amz-account-id", ACCOUNT)
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let reported = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListTagsForResource({arn}), got {status} with body {reported}"
    );

    let mut expected: BTreeMap<String, String> = BTreeMap::new();
    for (key, value) in DECLARED_TAGS {
        expected.insert((*key).to_string(), (*value).to_string());
    }
    // A stack tag whose key the declaration already states does not displace it.
    for (key, value) in STACK_TAGS {
        expected
            .entry((*key).to_string())
            .or_insert_with(|| (*value).to_string());
    }
    // The three CloudFormation records itself, which nothing displaces.
    expected.insert(STACK_NAME_TAG.to_string(), stack.to_string());
    expected.insert(STACK_ID_TAG.to_string(), stack_id);
    expected.insert(LOGICAL_ID_TAG.to_string(), "Group".to_string());
    assert_eq!(
        tag_set_of(&reported),
        expected,
        "expected the group to carry {expected:?}, got body {reported}"
    );
}
