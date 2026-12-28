// SPDX-License-Identifier: CC0-1.0

//! A `TemplateURL` addressing ONE VERSION of an object in a VERSIONED bucket, and what the
//! change set that cannot read it is refused with — end to end over the awsQuery wire.
//!
//! RULE: an object Amazon S3 will not hand over is the `ValidationError` CloudFormation answers
//! for the request's own reference, and WHICH refusal it is decides how that is worded. Only a
//! refusal that establishes the object is ABSENT is reported as its absence, naming the bucket
//! and key the URL addressed and the code Amazon S3 gave. A read that addressed ONE VERSION
//! establishes nothing about that version: telling a caller which versions a bucket holds is a
//! different permission from reading an object, so such a read is answered by that permission
//! rather than by the version, and CloudFormation reports it as the refusal of the read —
//! `S3 error: Access Denied` followed by the line Amazon S3's error codes are documented on —
//! whichever condition Amazon S3 named for the version it would not resolve. A version the
//! bucket does not hold and a token that is no version id of the bucket at all are therefore
//! refused alike, because a caller that may not read versions cannot be told them apart.
//!
//! The rows differ along what the rule generalises over: whether the reference pins a version
//! at all, WHICH token it pins (one of the mint's own alphabet that no write produced, one
//! built by reversing a live version id, the version id of the key's own delete marker) and
//! whether the version it pins is a LIVE one — the last being the control, which is served and
//! deploys the body that version holds.
//!
//! Nothing here waits out a span: the stack is polled to its terminal status.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{
    create_change_set, describe_change_set, execute_change_set, settle_the_store,
};
use crate::harness::{
    call, member, refusal, router_with_engine, settled_stack_status, xml_text, xml_texts, REGION,
};
use crate::stack_resource_provisioning::s3;
use service_com_amazonaws_cloudformation_cloudformation::state::{change_set_status, status};

/// The versioned bucket a client stages its templates in, and the key it stages them under.
const VERSIONED_BUCKET: &str = "cfn-versioned-templates";
const TEMPLATE_KEY: &str = "templates/stack.json";

/// The logical id the staged template declares its one resource under.
const TOPIC: &str = "Topic";

/// The `ValidationError` message CloudFormation answers for a read Amazon S3 refused without
/// establishing that the object is absent: what Amazon S3 answered, under the prefix
/// CloudFormation reports another service's refusal under, and then the line that error is
/// documented on. Written out from the rule; nothing of the request is in it.
fn s3_error(message: &str) -> String {
    format!(
        "S3 error: {message}\nFor more information check \
         http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html"
    )
}

/// What Amazon S3 answers a caller that may read an object but not its VERSIONS, which is what
/// CloudFormation reports for a version it could not read.
const ACCESS_DENIED: &str = "Access Denied";

/// The refusal for an object Amazon S3 SAID IS NOT THERE: the bucket and key the request's own
/// URL addressed, and the code Amazon S3 named for a key it does not hold.
fn object_does_not_exist() -> String {
    format!(
        "S3 object does not exist. Bucket: {VERSIONED_BUCKET}, Key: {TEMPLATE_KEY}. Error: \
         NoSuchKey"
    )
}

/// The template staged in the bucket: one Amazon SNS topic, which the control row really
/// deploys from the version it pins.
fn staged_template() -> String {
    json!({
        "Resources": {TOPIC: {"Type": "AWS::SNS::Topic", "Properties": {}}},
    })
    .to_string()
}

/// The `https` URL addressing the staged object, with the `versionId` a row pins.
fn staged_url(version: Option<&str>) -> String {
    let mut url = format!("https://{VERSIONED_BUCKET}.s3.{REGION}.amazonaws.com/{TEMPLATE_KEY}");
    if let Some(version) = version {
        url.push_str(&format!("?versionId={version}"));
    }
    url
}

/// Create the versioned bucket and turn versioning on, so an object staged in it carries a
/// version id of its own and a delete leaves a delete marker over it.
async fn create_versioned_bucket(router: &MultiServiceRouter) {
    let created = s3(router, "PUT", &format!("/{VERSIONED_BUCKET}"), b"").await;
    assert_eq!(
        created.status, 200,
        "the staging bucket must be created first, got {} {}",
        created.status, created.body
    );
    let body = b"<VersioningConfiguration><Status>Enabled</Status></VersioningConfiguration>";
    let enabled = s3(router, "PUT", &format!("/{VERSIONED_BUCKET}?versioning"), body).await;
    assert!(
        (200..300).contains(&enabled.status),
        "versioning must be on before the template is staged, got {} {}",
        enabled.status,
        enabled.body
    );
}

/// Stage the template and answer the version id Amazon S3 minted for the write.
async fn stage(router: &MultiServiceRouter, body: &str) -> String {
    let stored = s3(
        router,
        "PUT",
        &format!("/{VERSIONED_BUCKET}/{TEMPLATE_KEY}"),
        body.as_bytes(),
    )
    .await;
    assert_eq!(
        stored.status, 200,
        "the template must be staged first, got {} {}",
        stored.status, stored.body
    );
    stored
        .header("x-amz-version-id")
        .expect("a versioned bucket mints a version id for every write")
}

/// Delete the key, leaving a DELETE MARKER as its current version, and answer that marker's own
/// version id.
async fn delete_the_key(router: &MultiServiceRouter) -> String {
    let deleted = s3(
        router,
        "DELETE",
        &format!("/{VERSIONED_BUCKET}/{TEMPLATE_KEY}"),
        b"",
    )
    .await;
    assert_eq!(
        deleted.status, 204,
        "the delete must be accepted, got {} {}",
        deleted.status, deleted.body
    );
    deleted
        .header("x-amz-version-id")
        .expect("a delete in a versioned bucket mints the delete marker's version id")
}

/// Whether this service reports a stack under `name` at all.
async fn stack_exists(router: &MultiServiceRouter, case: &str, name: &str) -> bool {
    let (code, body) = call(router, "DescribeStacks", &[member("StackName", name)]).await;
    match code {
        200 => true,
        400 => false,
        other => panic!("case {case:?}: DescribeStacks({name}) answered {other} {body}"),
    }
}

/// One row: the `versionId` the reference pins, and the `ValidationError` message the refusal
/// must carry — `None` for the control, which is served.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The version the reference pins, resolved from what the staging produced.
    version: Option<String>,
    refused_with: Option<String>,
}

/// Every row: a reference whose read Amazon S3 refuses is answered as the refusal
/// CloudFormation can state about the object, and no stack is created for it — while the
/// reference pinning a LIVE version is served and deploys what that version holds.
#[tokio::test]
async fn a_template_url_pinning_a_version_is_refused_as_that_read_was() {
    let (router, engine) = router_with_engine();
    create_versioned_bucket(&router).await;
    let body = staged_template();
    let live = stage(&router, &body).await;
    let marker = delete_the_key(&router).await;

    // A token of the same alphabet and length as a live version id, built by reversing one, so
    // it is well formed and names no version of the bucket.
    let reversed: String = live.chars().rev().collect();
    assert_ne!(
        reversed, live,
        "the reversed token must differ from the live version id, got {reversed:?}"
    );

    let rows = vec![
        Row {
            case: "no version pinned, over a key whose current version is a delete marker",
            stack: "pinned-version-current",
            version: None,
            refused_with: Some(object_does_not_exist()),
        },
        Row {
            case: "a version id of the mint's own form that no write produced",
            stack: "pinned-version-unminted",
            version: Some("Gq4ZkKLm7nPqRsTuVwXyZ0123456789a".to_string()),
            refused_with: Some(s3_error(ACCESS_DENIED)),
        },
        Row {
            case: "a well-formed token built by reversing the live version id",
            stack: "pinned-version-reversed",
            version: Some(reversed),
            refused_with: Some(s3_error(ACCESS_DENIED)),
        },
        Row {
            case: "the version id of the key's own delete marker",
            stack: "pinned-version-marker",
            version: Some(marker),
            refused_with: Some(s3_error(ACCESS_DENIED)),
        },
        Row {
            case: "the live version the delete marker is over",
            stack: "pinned-version-live",
            version: Some(live),
            refused_with: None,
        },
    ];

    for row in rows {
        let case = row.case;
        let url = staged_url(row.version.as_deref());
        let change_set = format!("{}-set", row.stack);
        let (code, answered) = create_change_set(
            &router,
            row.stack,
            &change_set,
            &[
                member("ChangeSetType", "CREATE"),
                member("TemplateURL", &url),
            ],
        )
        .await;

        let Some(expected) = row.refused_with else {
            assert_eq!(
                code, 200,
                "case {case:?}: the reference must be served, got {code} {answered}"
            );
            // The plan is over the template that version holds, and executing it deploys it.
            settle_the_store(&router, &engine).await;
            let (code, described) =
                describe_change_set(&router, &change_set, Some(row.stack)).await;
            assert_eq!(
                code, 200,
                "case {case:?}: the change set must be describable, got {code} {described}"
            );
            assert_eq!(
                xml_text(&described, "Status").as_deref(),
                Some(change_set_status::CREATE_COMPLETE),
                "case {case:?}: expected the change set to complete, got {described}"
            );
            assert_eq!(
                xml_texts(&described, "LogicalResourceId"),
                vec![TOPIC.to_string()],
                "case {case:?}: expected the plan over the pinned version's one resource, got \
                 {described}"
            );
            let (code, executed) = execute_change_set(&router, &change_set, Some(row.stack)).await;
            assert_eq!(
                code, 200,
                "case {case:?}: ExecuteChangeSet must succeed, got {code} {executed}"
            );
            settle_the_store(&router, &engine).await;
            let settled = settled_stack_status(case, &router, REGION, row.stack).await;
            assert_eq!(
                settled,
                status::CREATE_COMPLETE,
                "case {case:?}: expected the pinned version to deploy, got {settled:?}"
            );
            continue;
        };

        assert_eq!(
            code, 400,
            "case {case:?}: the reference must be refused, got {code} {answered}"
        );
        let (reported_code, reported_message) = refusal(&answered);
        assert_eq!(
            reported_code, "ValidationError",
            "case {case:?}: expected a ValidationError, got {answered}"
        );
        assert_eq!(
            reported_message, expected,
            "case {case:?}: expected {expected:?}, got {reported_message:?}"
        );
        assert!(
            !stack_exists(&router, case, row.stack).await,
            "case {case:?}: a refused reference must create no stack, yet {:?} is there",
            row.stack
        );
    }
}
