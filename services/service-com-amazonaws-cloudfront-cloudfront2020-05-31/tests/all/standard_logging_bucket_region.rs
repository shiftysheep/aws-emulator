// SPDX-License-Identifier: CC0-1.0

//! STANDARD LOGGING to a log bucket that does not live where its address points — on an
//! emulator that VERIFIES request signatures, which is how it serves traffic.
//!
//! The rule under test: the bucket a `LoggingConfig$Bucket` names is the bucket of that NAME,
//! which is global to Amazon S3, so what the object store answers about THAT bucket decides the
//! configuration however the address was written and wherever the bucket lives. A
//! configuration enabling standard logging into a bucket whose ACLs are disabled is refused
//! (`InvalidArgument`, HTTP 400, naming the value the request specified) and one accepted
//! against a bucket whose ACLs are enabled leaves the log-delivery account holding
//! `FULL_CONTROL` on it — for a bucket in another Region exactly as for one in the Region the
//! address names.
//!
//! What this suite adds beside [`crate::standard_logging_bucket`], whose buckets all live in
//! the Region its own client addresses, is the axis that suite cannot see. Amazon S3 serves a
//! bucket at the endpoint of the Region it LIVES in: a request whose SigV4 credential scope
//! names another Region is refused for its authorization header rather than answered about the
//! bucket — and S3 holds a request to that only when the key it was signed with is one this
//! process publishes, which is the key its own in-process calls carry once request
//! authentication is on. So on a verifying emulator a read addressed by the Region an address
//! happened to state establishes nothing about the bucket, and both halves of standard logging
//! — the refusal and the grant — silently do not happen. Every call below therefore carries the
//! signature that emulator's own key pair produces, and every bucket lives OUTSIDE the Region
//! its address states.
//!
//! The rows differ along what the rule generalises over: whether the bucket's ACLs are enabled,
//! and which Region the address states (none, the bucket's own, and another Region's).
//!
//! [`crate::standard_logging_bucket`] owns the harness — CloudFront and the object store over
//! one engine, the bucket creates and the ACL reads — so this suite stands up no second
//! emulator.

use std::time::SystemTime;

use aws_credential_types::Credentials;
use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
use aws_sigv4::sign::v4::SigningParams;
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{answered, Answer, API_VERSION, HOST};
use crate::standard_logging_bucket::{acl_access_not_enabled, Emulator, Ownership, OTHER_REGION};

/// The Region every call below is signed for. CloudFront is a global service, and this is the
/// Region its credential scope names.
const SIGNING_REGION: &str = "us-east-1";

/// One row: a log bucket living in [`OTHER_REGION`], the Object Ownership setting it carries,
/// and the Region its address states.
struct Row {
    case: &'static str,
    bucket: &'static str,
    ownership: Ownership,
    /// The Region the address written into `LoggingConfig$Bucket` states, or `None` for the
    /// region-less global host form, which states none.
    host_region: Option<&'static str>,
}

impl Row {
    /// The value this row writes into `LoggingConfig$Bucket` — the bucket's endpoint host,
    /// which is what that member carries ("for example,
    /// `amzn-s3-demo-bucket.s3.amazonaws.com`").
    fn logging_host(&self) -> String {
        match self.host_region {
            Some(region) => format!("{}.s3.{region}.amazonaws.com", self.bucket),
            None => format!("{}.s3.amazonaws.com", self.bucket),
        }
    }

    /// Whether this row's bucket can carry the log-delivery grant at all, which is what
    /// decides refusal from acceptance.
    fn carries_no_grant(&self) -> bool {
        self.ownership == Ownership::BucketOwnerEnforced
    }
}

/// The rows. Every bucket lives in [`OTHER_REGION`]; the Region the address states is the
/// column that varies beside the Object Ownership setting.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "ACLs disabled, addressed by the region-less global host",
            bucket: "cf-region-enforced-global",
            ownership: Ownership::BucketOwnerEnforced,
            host_region: None,
        },
        Row {
            case: "ACLs disabled, addressed by the Region the bucket lives in",
            bucket: "cf-region-enforced-own",
            ownership: Ownership::BucketOwnerEnforced,
            host_region: Some(OTHER_REGION),
        },
        Row {
            case: "ACLs disabled, addressed by a Region the bucket does not live in",
            bucket: "cf-region-enforced-other",
            ownership: Ownership::BucketOwnerEnforced,
            host_region: Some("eu-west-1"),
        },
        Row {
            case: "ACLs enabled, addressed by the region-less global host",
            bucket: "cf-region-preferred-global",
            ownership: Ownership::BucketOwnerPreferred,
            host_region: None,
        },
        Row {
            case: "ACLs enabled, addressed by a Region the bucket does not live in",
            bucket: "cf-region-preferred-other",
            ownership: Ownership::BucketOwnerPreferred,
            host_region: Some("eu-west-1"),
        },
    ]
}

/// A `DistributionConfigWithTags` document enabling standard logging into `host`, carrying one
/// origin, one default cache behaviour and one tag.
fn config_with_tags(reference: &str, host: &str) -> String {
    format!(
        "<DistributionConfigWithTags \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <DistributionConfig><CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items><Origin><Id>primary</Id>\
         <DomainName>origin.example.com</DomainName>\
         <CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
         <OriginProtocolPolicy>https-only</OriginProtocolPolicy></CustomOriginConfig>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <ForwardedValues><QueryString>false</QueryString>\
         <Cookies><Forward>none</Forward></Cookies></ForwardedValues>\
         <MinTTL>0</MinTTL></DefaultCacheBehavior>\
         <Comment>standard logging across Regions</Comment>\
         <Logging><Enabled>true</Enabled><IncludeCookies>false</IncludeCookies>\
         <Bucket>{host}</Bucket><Prefix>edge-logs/</Prefix></Logging>\
         <PriceClass>PriceClass_All</PriceClass><Enabled>false</Enabled>\
         </DistributionConfig>\
         <Tags><Items><Tag><Key>suite</Key><Value>standard-logging-region</Value></Tag>\
         </Items></Tags></DistributionConfigWithTags>"
    )
}

/// `CreateDistributionWithTags` with `document`, SIGNED with the key pair `key` names, as a
/// client of a verifying emulator sends it.
async fn create_with_tags(
    router: &MultiServiceRouter,
    key: &(String, String),
    document: &str,
) -> Answer {
    let uri = format!("https://{HOST}/{API_VERSION}/distribution?WithTags");
    let request = ::http::Request::builder()
        .method("POST")
        .uri(&uri)
        .header("host", HOST)
        .header("content-type", "application/xml")
        .body(document.as_bytes().to_vec())
        .expect("a well-formed request");
    let signed = signed_request(request, key);
    let (parts, payload) = signed.into_parts();
    let response = router
        .dispatch(::http::Request::from_parts(
            parts,
            ::bytes::Bytes::from(payload),
        ))
        .await;
    answered(response)
}

/// `request` with the `Authorization` header an SDK client's signer writes, derived under
/// `key` for CloudFront in [`SIGNING_REGION`].
///
/// `pub(crate)` so every suite that sends a call to a VERIFYING emulator signs it the one way
/// ([`crate::edge_standard_logging_wherever_the_log_bucket_lives`] drives the same emulator).
pub(crate) fn signed_request(
    mut request: ::http::Request<Vec<u8>>,
    key: &(String, String),
) -> ::http::Request<Vec<u8>> {
    let (key_id, secret) = key;
    let identity = Credentials::new(key_id, secret, None, None, "standard-logging-region").into();
    let params = SigningParams::builder()
        .identity(&identity)
        .region(SIGNING_REGION)
        .name("cloudfront")
        .time(SystemTime::now())
        .settings(SigningSettings::default())
        .build()
        .expect("the signing parameters are complete")
        .into();
    let (method, uri) = (request.method().to_string(), request.uri().to_string());
    let headers: Vec<(String, String)> = request
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().expect("a text header").to_string(),
            )
        })
        .collect();
    let signable = SignableRequest::new(
        &method,
        &uri,
        headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
        SignableBody::Bytes(request.body()),
    )
    .expect("the request is signable");
    let (instructions, _) = sign(signable, &params)
        .expect("the request signs")
        .into_parts();
    instructions.apply_to_request_http1x(&mut request);
    request
}

/// RULE: the log bucket is judged by what the object store answered ABOUT THAT BUCKET, so a
/// bucket living outside the Region its address states is refused when its ACLs are disabled
/// and granted to when they are enabled, exactly as one living inside it — on the verifying
/// emulator, where a read addressed to the wrong Region's endpoint is refused for its
/// authorization header rather than answered.
#[tokio::test]
async fn a_log_bucket_is_judged_wherever_it_lives() {
    let emulator = Emulator::verifying();
    let key = emulator
        .vended_key_pair()
        .expect("a verifying emulator vends the key pair its clients sign with");

    for row in rows() {
        let case = row.case;
        emulator
            .bucket_in(row.bucket, row.ownership, Some(OTHER_REGION))
            .await;
        let before = emulator.acl_grants_in(row.bucket, OTHER_REGION).await;
        let named = row.logging_host();

        let answered = create_with_tags(
            &emulator.router,
            &key,
            &config_with_tags(&format!("logging-region-{}", row.bucket), &named),
        )
        .await;

        if row.carries_no_grant() {
            assert_eq!(
                answered.status, 400,
                "case {case:?}: expected the create naming {named:?} to be refused 400, got {} \
                 and {}",
                answered.status, answered.raw
            );
            assert_eq!(
                answered.error_code(),
                "InvalidArgument",
                "case {case:?}: expected InvalidArgument, got {:?} in {}",
                answered.error_code(),
                answered.raw
            );
            let message = answered.root().find_text("Message").unwrap_or_default();
            assert_eq!(
                message,
                acl_access_not_enabled(&named),
                "case {case:?}: expected the refusal to name the value specified, got {message:?}"
            );
            assert!(
                answered.root().find_text("Id").is_none(),
                "case {case:?}: expected no distribution to be reported, got {}",
                answered.raw
            );
            let after = emulator.acl_grants_in(row.bucket, OTHER_REGION).await;
            assert_eq!(
                after, before,
                "case {case:?}: expected a refused create to leave the ACL alone, got {after:?}"
            );
            continue;
        }

        assert_eq!(
            answered.status, 201,
            "case {case:?}: expected the create naming {named:?} to be accepted 201, got {} and \
             {}",
            answered.status, answered.raw
        );
        let granted = emulator
            .log_delivery_grants_in(row.bucket, OTHER_REGION)
            .await;
        assert_eq!(
            granted, 1,
            "case {case:?}: expected the log-delivery account to hold FULL_CONTROL once on {}, \
             got {granted} in {:?}",
            row.bucket,
            emulator.acl_grants_in(row.bucket, OTHER_REGION).await
        );
        let after = emulator.acl_grants_in(row.bucket, OTHER_REGION).await;
        for grant in &before {
            assert!(
                after.contains(grant),
                "case {case:?}: expected the grant {grant:?} to be kept, got {after:?}"
            );
        }
    }
}
