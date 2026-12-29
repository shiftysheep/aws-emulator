// SPDX-License-Identifier: CC0-1.0

//! The `AWS::Include` snippet a template names, read in the caller's OWN Region — whichever
//! Region that is.
//!
//! RULE: a call CloudFormation makes into another service while it processes a template is
//! addressed at, and signed for, the Region the submitting request was made in, so the Amazon S3
//! object an `AWS::Include` `Location` names is read in that Region and spliced in — Amazon S3
//! authorizes a signed read whose credential-scope Region is the Region of the endpoint it
//! reached and serves a bucket at the endpoint of the Region the bucket was created in, so a
//! read addressed at one fixed Region's endpoint while signed for the caller's would be refused
//! for its authorization header instead of answered about the object. The Region is therefore a
//! PARAMETER of the transform, never a constant: the same template is processed the same way in
//! every Region, and a `Location` whose KEY the bucket does not hold is reported as the object's
//! absence — so a client can tell "the snippet is not there" from "the read was addressed
//! wrongly", which one shared refusal for both would make indistinguishable.
//!
//! Why it matters: a template that includes a snippet is the common shape of a SAM or CDK
//! deployment (an API's OpenAPI definition body among them), and a transform that cannot read
//! its snippet fails the whole change set — so a Region-sensitive read makes every such template
//! undeployable outside one Region, and makes the absence of a key unreportable.
//!
//! The rows differ along what the rule generalises over: the REGION the whole deployment is made
//! in (the Region an unspecified bucket location means, another of the same geography, one of
//! another geography, one of another hemisphere) and the SPELLING the snippet is stored in (JSON
//! and YAML, the two spellings a template fragment is read as). Every row submits the same
//! declaration and is held to the same assertions.
//!
//! Both services are driven over their own wire through one router — the CloudFormation calls
//! over the awsQuery wire, the Amazon S3 calls as a client makes them, each addressed to the
//! Region's own endpoint and signed for it — and nothing here waits out a span: every wait is
//! for the condition the status reports.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, member, reported_failures, router, settled_stack, xml_blocks, xml_text,
    AMBIENT_ACCESS_KEY_ID,
};
use crate::s3_staged_deploy_in_the_callers_region::change_set_once_created;
use crate::stack_resource_provisioning::{s3_in, S3Answer};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_set_status, execution_status, status, CAPABILITY_AUTO_EXPAND,
};

/// The logical id of the resource whose properties the snippet contributes to.
const DECLARED: &str = "Data";

/// The tag the SNIPPET declares and no request member does: a bucket carrying it can only have
/// got it from the object CloudFormation read out of Amazon S3.
const INCLUDED_TAG_KEY: &str = "included-from";
const INCLUDED_TAG_VALUE: &str = "read-in-the-callers-own-region";

/// A key no write of this suite ever puts an object at.
const ABSENT_KEY: &str = "snippets/absent.json";

/// One row: the Region the whole deployment is made in, and the spelling its snippet is stored
/// in.
struct Row {
    case: &'static str,
    region: &'static str,
    /// The key the snippet is stored under, whose suffix says which spelling it carries.
    key: &'static str,
    /// That snippet, as the bytes a client's own `PutObject` stored.
    snippet: String,
}

/// The rows: four Regions, two snippet spellings.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a JSON snippet in the Region an unspecified bucket location means",
            region: "us-east-1",
            key: "snippets/tags.json",
            snippet: snippet_json(),
        },
        Row {
            case: "a YAML snippet in another Region of the same geography",
            region: "us-west-2",
            key: "snippets/tags.yaml",
            snippet: snippet_yaml(),
        },
        Row {
            case: "a JSON snippet in a Region of another geography",
            region: "eu-central-1",
            key: "snippets/tags.json",
            snippet: snippet_json(),
        },
        Row {
            case: "a YAML snippet in a Region of another hemisphere",
            region: "ap-southeast-2",
            key: "snippets/tags.yaml",
            snippet: snippet_yaml(),
        },
    ]
}

/// The snippet as JSON: the members it contributes to the declaration that includes it.
fn snippet_json() -> String {
    json!({"Tags": [{"Key": INCLUDED_TAG_KEY, "Value": INCLUDED_TAG_VALUE}]}).to_string()
}

/// The same members spelled as YAML, which is the other spelling a snippet may be stored in.
fn snippet_yaml() -> String {
    format!("Tags:\n  - Key: {INCLUDED_TAG_KEY}\n    Value: {INCLUDED_TAG_VALUE}\n")
}

/// The bucket a client stores its snippets in, one per Region, since a bucket name is global to
/// Amazon S3 while the bucket itself lives in one Region.
fn snippet_bucket(region: &str) -> String {
    format!("cfn-include-snippets-{region}")
}

/// The bucket the template declares, named for the Region the stack deploys it in.
fn declared_bucket(region: &str) -> String {
    format!("cfn-included-tags-{region}")
}

/// The `CreateBucketConfiguration` a create outside the default Region carries: a bucket is
/// placed in the Region its create names, and the default Region is the one named by naming none
/// ("if you don't specify a Region, the bucket is created in the US East (N. Virginia) Region",
/// `CreateBucket`).
fn placement(region: &str) -> Vec<u8> {
    match region {
        "us-east-1" => Vec::new(),
        region => format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{region}</LocationConstraint></CreateBucketConfiguration>"
        )
        .into_bytes(),
    }
}

/// One Amazon S3 call at `region`'s own endpoint, signed for that Region, as a client makes it.
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: &[u8],
) -> S3Answer {
    s3_in(router, region, AMBIENT_ACCESS_KEY_ID, method, path, body).await
}

/// The declaration every row submits: one bucket whose `Tags` come from the included snippet
/// alone, so the deployed bucket carries them only if the object was really read and spliced.
fn template(region: &str, key: &str) -> String {
    json!({
        "Resources": {
            DECLARED: {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": declared_bucket(region),
                    "Fn::Transform": {
                        "Name": "AWS::Include",
                        "Parameters": {
                            "Location": format!("s3://{}/{key}", snippet_bucket(region)),
                        },
                    },
                },
            }
        },
    })
    .to_string()
}

/// The `Capabilities` a request submitting such a template carries: "if your stack template
/// contains one or more macros […] you must acknowledge this capability. This includes the
/// AWS::Include and AWS::Serverless transforms".
fn acknowledging_the_macro() -> (String, String) {
    member("Capabilities.member.1", CAPABILITY_AUTO_EXPAND)
}

/// Store the row's snippet in a bucket of its Region, as a client's own calls put it there.
async fn seed_the_snippet(case: &str, router: &MultiServiceRouter, row: &Row) {
    let bucket = snippet_bucket(row.region);
    let created = s3(
        router,
        row.region,
        "PUT",
        &format!("/{bucket}"),
        &placement(row.region),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the snippet bucket must be created in {} first, got {} {}",
        row.region, created.status, created.body
    );
    let stored = s3(
        router,
        row.region,
        "PUT",
        &format!("/{bucket}/{}", row.key),
        row.snippet.as_bytes(),
    )
    .await;
    assert_eq!(
        stored.status, 200,
        "case {case:?}: the snippet must be stored in {} first, got {} {}",
        row.region, stored.status, stored.body
    );
}

/// Create one change set in `region` over `template` and answer it once its creation has settled,
/// as `(the change set's id, the settled DescribeChangeSet body)`.
async fn planned(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    template: &str,
) -> (String, String) {
    let (code, body) = call_in(
        router,
        region,
        "CreateChangeSet",
        &[
            member("StackName", stack),
            member("ChangeSetName", "included"),
            member("ChangeSetType", "CREATE"),
            member("TemplateBody", template),
            acknowledging_the_macro(),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateChangeSet must be answered in {region}, got {code} {body}"
    );
    let change_set = xml_text(&body, "Id").unwrap_or_default();
    let settled = change_set_once_created(case, router, region, &change_set).await;
    (change_set, settled)
}

/// The values the bucket's tag set carries under `key`, as Amazon S3 reports them at `region`'s
/// endpoint.
async fn tag_values(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    key: &str,
) -> Vec<String> {
    let bucket = declared_bucket(region);
    let tagged = s3(router, region, "GET", &format!("/{bucket}?tagging"), b"").await;
    assert_eq!(
        tagged.status, 200,
        "case {case:?}: the deployed bucket's tag set must be readable at the {region} endpoint, \
         got {} {}",
        tagged.status, tagged.body
    );
    xml_blocks(&tagged.body, "Tag")
        .iter()
        .filter(|entry| xml_text(entry, "Key").as_deref() == Some(key))
        .filter_map(|entry| xml_text(entry, "Value"))
        .collect()
}

#[tokio::test]
async fn an_included_snippet_is_read_in_the_region_the_template_was_submitted_in() {
    let router = router();
    for row in rows() {
        let case = row.case;
        seed_the_snippet(case, &router, &row).await;
        let stack = format!("include-in-{}", row.region);

        // ---- the plan is computed over the SPLICED document ----
        let (change_set, settled) = planned(
            case,
            &router,
            row.region,
            &stack,
            &template(row.region, row.key),
        )
        .await;
        assert_eq!(
            (
                xml_text(&settled, "Status").unwrap_or_default(),
                xml_text(&settled, "ExecutionStatus").unwrap_or_default(),
            ),
            (
                change_set_status::CREATE_COMPLETE.to_string(),
                execution_status::AVAILABLE.to_string(),
            ),
            "case {case:?}: expected the plan over the spliced template to be executable, got \
             {settled}"
        );

        // ---- and executing it deploys that document ----
        let (code, body) = call_in(
            &router,
            row.region,
            "ExecuteChangeSet",
            &[member("ChangeSetName", &change_set)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: ExecuteChangeSet must be answered in {}, got {code} {body}",
            row.region
        );
        let deployed = settled_stack(case, &router, row.region, &stack).await;
        assert_eq!(
            xml_text(&deployed, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the deployment to complete in {}, got {:?} because {:?} \
             with the failures {:?}",
            row.region,
            xml_text(&deployed, "StackStatus"),
            xml_text(&deployed, "StackStatusReason"),
            reported_failures(&router, row.region, &stack).await
        );

        // ---- the members the snippet carried reached the service that owns the resource ----
        let carried = tag_values(case, &router, row.region, INCLUDED_TAG_KEY).await;
        assert_eq!(
            carried,
            vec![INCLUDED_TAG_VALUE.to_string()],
            "case {case:?}: expected the deployed bucket to carry the tag the snippet declared, \
             got {carried:?}"
        );
    }
}

#[tokio::test]
async fn an_include_of_a_key_the_bucket_does_not_hold_is_reported_as_its_absence() {
    let router = router();
    for row in rows() {
        let case = row.case;
        // The bucket IS there, with a snippet of its own in it: what this row's Location names is
        // a key beside it that nothing ever stored.
        seed_the_snippet(case, &router, &row).await;
        let stack = format!("include-absent-in-{}", row.region);

        let (_, settled) = planned(
            case,
            &router,
            row.region,
            &stack,
            &template(row.region, ABSENT_KEY),
        )
        .await;
        assert_eq!(
            (
                xml_text(&settled, "Status").unwrap_or_default(),
                xml_text(&settled, "ExecutionStatus").unwrap_or_default(),
            ),
            (
                change_set_status::FAILED.to_string(),
                execution_status::UNAVAILABLE.to_string(),
            ),
            "case {case:?}: expected no plan over a document nobody spliced, got {settled}"
        );
        let reason = xml_text(&settled, "StatusReason").unwrap_or_default();
        assert!(
            reason.contains("Transform AWS::Include failed with:") && reason.contains(ABSENT_KEY),
            "case {case:?}: expected the transform's own reason, naming the object it could not \
             read, got {reason:?}"
        );
        // ...and it is the object's ABSENCE that is reported, not anything about where the read
        // was addressed: a client reading this reason can tell the two apart.
        assert!(
            reason.contains("does not exist"),
            "case {case:?}: expected the absence of the key to be what is reported, got {reason:?}"
        );
        assert!(
            !reason.contains("authorization") && !reason.contains("Authorization"),
            "case {case:?}: a read made in the caller's own Region is authorized, so no refusal \
             of its authorization header may be reported, got {reason:?}"
        );
    }
}
