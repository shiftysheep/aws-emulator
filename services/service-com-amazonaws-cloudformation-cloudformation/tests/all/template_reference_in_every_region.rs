// SPDX-License-Identifier: CC0-1.0

//! A `TemplateURL` resolved in WHATEVER Region the request is signed for — end to end over the
//! awsQuery wire, against the Amazon S3 this emulator serves.
//!
//! RULE: a `TemplateURL` says WHERE the template is, and CloudFormation reads that object
//! wherever Amazon S3 holds it — the Region the request is signed for decides which Region's
//! stacks the call is about, not whether the referenced object can be read. So the same
//! reference resolves the same way in every Region, and a key the bucket does not hold is
//! reported as the object's absence rather than as anything about where the read was addressed.
//!
//! The rows differ along what the rule generalises over: the Region the call is signed for (the
//! one an unspecified bucket location means, and two others), and whether the referenced key is
//! there at all.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_as_in, member, router_with_engine};

/// The Regions one reference is resolved in. The first is the Region an unspecified bucket
/// location means, where a bucket carries no `CreateBucketConfiguration$LocationConstraint` at
/// all; the others are Regions a create has to state, and so the ones where the object's own
/// location is not the object store's default.
const REGIONS: [&str; 3] = ["us-east-1", "us-west-2", "eu-central-1"];

/// The key the staged template is written to.
const TEMPLATE_KEY: &str = "templates/good.json";

/// A key no write of this suite ever puts an object at.
const ABSENT_KEY: &str = "templates/absent.json";

/// The `Description` the staged template carries and no request member does: an answer
/// reporting it can only have come from the object that was read.
const STAGED_DESCRIPTION: &str = "staged in Amazon S3, read back in its own Region";

/// One Amazon S3 request, signed for `region` and addressed to that Region's own endpoint, the
/// way a client's SDK addresses it.
async fn s3_in(
    router: &MultiServiceRouter,
    access_key_id: &str,
    region: &str,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, String) {
    let host = format!("s3.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={access_key_id}/20260101/{region}/s3/aws4_request, \
                 SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("a well-formed S3 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// The create-bucket document a create states its location with, for every Region but the one
/// an unspecified location means.
fn location_document(region: &str) -> Vec<u8> {
    if region == REGIONS[0] {
        return Vec::new();
    }
    format!(
        "<CreateBucketConfiguration><LocationConstraint>{region}</LocationConstraint>\
         </CreateBucketConfiguration>"
    )
    .into_bytes()
}

/// The access key id the emulator publishes to an in-process caller.
fn published_access_key_id(router: &MultiServiceRouter) -> String {
    match router
        .vended_credentials()
        .into_iter()
        .next()
        .expect("the emulator publishes a credential")
    {
        emulator_server::VendedCredentials::AwsAccessKey { access_key_id, .. } => access_key_id,
        other => panic!("expected an access key pair, got {other:?}"),
    }
}

/// One template declaring a single topic, with the staged `Description`.
fn staged_template() -> String {
    json!({
        "Description": STAGED_DESCRIPTION,
        "Resources": {"Topic": {"Type": "AWS::SNS::Topic", "Properties": {}}}
    })
    .to_string()
}

/// RULE: the object a `TemplateURL` addresses is read in whatever Region the call is signed
/// for, and a key the bucket does not hold is reported as the object's absence.
#[tokio::test]
async fn a_template_reference_resolves_in_whatever_region_the_call_is_signed_for() {
    for region in REGIONS {
        let case = region;
        let (mut router, _engine) = router_with_engine();
        // The credential the emulator publishes: the Region seam Amazon S3 holds a request's
        // credential scope to judges only a scope it can resolve a secret for, so a suite about
        // that seam signs with the published pair rather than with an ambient key id. The
        // signature itself is not what these rows are about, so verification is turned off again
        // once the pair has been published.
        router.set_request_authentication(true);
        let key_id = published_access_key_id(&router);
        router.set_request_authentication(false);
        let bucket = format!("cfn-staging-{region}");

        let (created, body) = s3_in(
            &router,
            &key_id,
            region,
            "PUT",
            &format!("/{bucket}"),
            &location_document(region),
        )
        .await;
        assert_eq!(
            created, 200,
            "case {case:?}: expected the staging bucket to be created, got {created} {body}"
        );
        let (staged, body) = s3_in(
            &router,
            &key_id,
            region,
            "PUT",
            &format!("/{bucket}/{TEMPLATE_KEY}"),
            staged_template().as_bytes(),
        )
        .await;
        assert_eq!(
            staged, 200,
            "case {case:?}: expected the template to be staged, got {staged} {body}"
        );

        let url = format!("https://s3.{region}.amazonaws.com/{bucket}/{TEMPLATE_KEY}");
        let (status, body) = call_as_in(
            &router,
            region,
            &key_id,
            "ValidateTemplate",
            &[member("TemplateURL", &url)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the reference to resolve, got {status} {body}"
        );
        assert!(
            body.contains(STAGED_DESCRIPTION),
            "case {case:?}: expected the staged template's description, got {body}"
        );

        let absent = format!("https://s3.{region}.amazonaws.com/{bucket}/{ABSENT_KEY}");
        let (status, body) = call_as_in(
            &router,
            region,
            &key_id,
            "ValidateTemplate",
            &[member("TemplateURL", &absent)],
        )
        .await;
        let expected = format!(
            "S3 object does not exist. Bucket: {bucket}, Key: {ABSENT_KEY}. Error: NoSuchKey"
        );
        assert_eq!(
            status, 400,
            "case {case:?}: expected the absent key refused, got {status} {body}"
        );
        assert!(
            body.contains(&expected),
            "case {case:?}: expected {expected:?}, got {body}"
        );
    }
}
