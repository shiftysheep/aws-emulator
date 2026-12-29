// SPDX-License-Identifier: CC0-1.0

//! A CloudFront distribution over a MEDIAPACKAGE V2 channel group's announced EGRESS DOMAIN,
//! fronted by a `mediapackagev2`-typed origin access control — end to end over HTTP across the
//! two services on one engine.
//!
//! RULE: a control is refused for an origin-type mismatch only where the KIND of origin the
//! `Origin$DomainName` addresses is KNOWN and differs from the one the control's
//! `OriginAccessControlOriginType` names. A channel group's `EgressDomain` is "the output domain
//! where the source stream should be sent. Integrate the egress domain with a downstream CDN
//! (such as Amazon CloudFront) or playback device", so a control of the packager's own type on an
//! origin whose domain name is that value is the documented configuration and is admitted,
//! whichever form the group announced it in — the per-group hostname under the service's own
//! regional zone, which names that service, and the bare address of this emulator a caller that
//! resolves none of AWS's hosts is announced instead, which names no service at all and so states
//! no kind. The same control on a domain whose kind IS another service's — an Amazon S3 bucket's
//! own endpoint host — stays refused with `IllegalOriginAccessConfiguration` (HTTP 400).
//!
//! Only a cross-service suite can pin this: the domain under test is the one MEDIAPACKAGE really
//! announces for a group it holds, read out of that service's own `CreateChannelGroup` answer
//! rather than written by hand, and the distribution that has to accept it is CloudFront's. The
//! cloudfront crate's own `origin_access_control_origin_at_an_emulator_address` suite asserts the
//! address half of the rule over every spelling such an address takes; this one ties it to the
//! value the packager publishes.
//!
//! The rows differ along the ADDRESSING the group was created through, which is what decides the
//! form of the domain it announces: a caller addressing MediaPackage's own regional endpoint host
//! and a caller that reached this emulator at an address of its own.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::cloudfront_apigateway_origin_edge::{
    authorization, dispatch, Answer, API_VERSION, CLOUDFRONT_HOST, REGION,
};

/// The AWS-managed cache policy `Managed-CachingOptimized`, which the distribution's default
/// cache behaviour names.
const CACHING_OPTIMIZED: &str = "658327ea-f89d-4fab-a63d-7e88639e58f6";

/// The sentence `IllegalOriginAccessConfiguration` carries for a control attached to an origin
/// of another kind — a LITERAL here, so a constant edited to some other wording fails this suite.
const ILLEGAL_PAIRING: &str = "Illegal configuration: The origin type and OAC origin type differ";

/// An Amazon S3 bucket's own REST endpoint host: the control row, whose kind is another
/// service's however the pairing reads the rest of the configuration.
const BUCKET_HOST: &str = "reports.s3.us-east-1.amazonaws.com";

/// The two services this suite exercises, mounted on one engine. Request authentication is off:
/// a call carries a credential scope — which is what names the Region and routes it — without a
/// computed signature.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudfront_cloudfront2020_05_31::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_mediapackagev2_mediapackagev2::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router
}

/// One MediaPackage v2 control-plane call, addressed to `host` — which is what decides the
/// address the group announces its data plane at.
async fn mediapackage(
    router: &MultiServiceRouter,
    case: &str,
    host: &str,
    method: &str,
    path: &str,
    body: Value,
) -> Value {
    let answered = dispatch(
        router,
        method,
        host,
        &format!("https://{host}{path}"),
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization("mediapackagev2")),
        ],
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected HTTP 200 from {method} {path}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()
}

/// One CloudFront control-plane call, over the restXml surface.
async fn cloudfront(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &str,
) -> Answer {
    dispatch(
        router,
        method,
        CLOUDFRONT_HOST,
        &format!("https://{CLOUDFRONT_HOST}{path}"),
        &[
            ("content-type", "application/xml"),
            ("authorization", &authorization("cloudfront")),
        ],
        Bytes::from(body.to_string()),
    )
    .await
}

/// A `mediapackagev2`-typed origin access control, created through CloudFront's own API;
/// answers its `Id`.
async fn packager_control(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let body = format!(
        "<OriginAccessControlConfig \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <Name>{name}</Name><Description>a packager origin access control</Description>\
         <SigningProtocol>sigv4</SigningProtocol><SigningBehavior>always</SigningBehavior>\
         <OriginAccessControlOriginType>mediapackagev2</OriginAccessControlOriginType>\
         </OriginAccessControlConfig>"
    );
    let created = cloudfront(
        router,
        "POST",
        &format!("/{API_VERSION}/origin-access-control"),
        &body,
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected HTTP 201 from CreateOriginAccessControl, got {} with {:?}",
        created.status,
        created.text()
    );
    let id = created.element("Id");
    assert!(
        !id.is_empty(),
        "case {case:?}: the created control reports no Id, got {:?}",
        created.text()
    );
    id
}

/// The `DistributionConfig` XML for one `CustomOriginConfig` origin at `domain_name`, fronted by
/// `control` — the configuration the MediaPackage-behind-CloudFront pattern submits.
fn config_xml(reference: &str, comment: &str, domain_name: &str, control: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items><Origin>\
         <Id>packager</Id><DomainName>{domain_name}</DomainName>\
         <CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
         <OriginProtocolPolicy>https-only</OriginProtocolPolicy>\
         <OriginSslProtocols><Quantity>1</Quantity><Items><SslProtocol>TLSv1.2</SslProtocol>\
         </Items></OriginSslProtocols></CustomOriginConfig>\
         <OriginAccessControlId>{control}</OriginAccessControlId>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>packager</TargetOriginId>\
         <ViewerProtocolPolicy>https-only</ViewerProtocolPolicy>\
         <CachePolicyId>{CACHING_OPTIMIZED}</CachePolicyId></DefaultCacheBehavior>\
         <Comment>{comment}</Comment>\
         <PriceClass>PriceClass_All</PriceClass>\
         <Enabled>false</Enabled></DistributionConfig>"
    )
}

/// The text of `<name>…</name>` INSIDE the configuration's origin list, or the empty string.
///
/// Read within `<Origins>` because a distribution states members of its own under the same
/// names as its origins do — a distribution's published `DomainName` precedes its
/// configuration — so the first element of a name in the whole document is not the origin's.
fn origin_member(answer: &Answer, name: &str) -> String {
    let body = answer.text();
    let origins = body
        .split_once("<Origins>")
        .and_then(|(_before, rest)| rest.split_once("</Origins>"))
        .map(|(origins, _after)| origins.to_string())
        .unwrap_or_default();
    origins
        .split_once(&format!("<{name}>"))
        .and_then(|(_before, rest)| rest.split_once(&format!("</{name}>")))
        .map_or(String::new(), |(text, _after)| text.to_string())
}

/// The HOST half of an authority a request was addressed to, which is what a domain member
/// announcing a resource's data plane carries (such a member states no port).
fn host_only(authority: &str) -> &str {
    authority.rsplit_once(':').map_or(authority, |(host, _port)| host)
}

/// One row: the addressing a channel group is created through, and the group it is created
/// under.
struct Row {
    case: &'static str,
    /// The `Host` the create is addressed to.
    host: &'static str,
    group: &'static str,
    /// Whether the domain the group announces is expected to be a host of AWS's own — the form
    /// a caller that resolves them is announced — rather than a bare address of this emulator.
    announces_an_aws_host: bool,
}

/// The two addressings a group's data plane is announced under.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a group created through MediaPackage's own regional endpoint host",
            host: "mediapackagev2.us-east-1.amazonaws.com",
            group: "cdn-aws-host-group",
            announces_an_aws_host: true,
        },
        Row {
            case: "a group created through an address this emulator is reached at",
            host: "127.0.0.1:9297",
            group: "cdn-address-group",
            announces_an_aws_host: false,
        },
    ]
}

/// RULE (the accept half): a `mediapackagev2` control on an origin whose `DomainName` is the
/// egress domain a channel group announced is admitted by `CreateDistribution` and
/// `CreateDistributionWithTags`, and the stored origin reads back with that domain and that
/// control.
#[tokio::test]
async fn a_packager_control_fronts_the_announced_egress_domain() {
    for row in rows() {
        let Row {
            case,
            host,
            group,
            announces_an_aws_host,
        } = row;
        let router = emulator();
        let created_group = mediapackage(
            &router,
            case,
            host,
            "POST",
            "/channelGroup",
            json!({ "ChannelGroupName": group }),
        )
        .await;
        let egress_domain = created_group["EgressDomain"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the group announces no EgressDomain"))
            .to_string();
        // The premise of the row: the two addressings announce the two forms of the domain, so
        // the suite really covers both — the per-group hostname under the service's own regional
        // zone, and the bare address a caller that resolves nothing else is announced.
        assert_eq!(
            egress_domain.ends_with(&format!(".mediapackagev2.{REGION}.amazonaws.com")),
            announces_an_aws_host,
            "case {case:?}: expected announces_an_aws_host={announces_an_aws_host} for the \
             announced domain, got {egress_domain:?}"
        );
        if !announces_an_aws_host {
            assert_eq!(
                egress_domain,
                host_only(host),
                "case {case:?}: expected the group to announce the host this emulator was \
                 reached at, got {egress_domain:?}"
            );
        }

        let control = packager_control(&router, case, "packager-control").await;
        let comment = format!("the configuration of {case}");
        let created = cloudfront(
            &router,
            "POST",
            &format!("/{API_VERSION}/distribution"),
            &config_xml("packager-create", &comment, &egress_domain, &control),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected HTTP 201 for a packager control on the announced egress \
             domain {egress_domain:?}, got {} with {:?}",
            created.status,
            created.text()
        );

        // The accepted pairing is STORED: the distribution reads back with that origin and that
        // control.
        let id = created.element("Id");
        let fetched = cloudfront(
            &router,
            "GET",
            &format!("/{API_VERSION}/distribution/{id}"),
            "",
        )
        .await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: expected HTTP 200 from GetDistribution, got {} with {:?}",
            fetched.status,
            fetched.text()
        );
        assert_eq!(
            origin_member(&fetched, "DomainName"),
            egress_domain,
            "case {case:?}: expected the stored origin to carry the announced domain, got {:?}",
            fetched.text()
        );
        assert_eq!(
            origin_member(&fetched, "OriginAccessControlId"),
            control,
            "case {case:?}: expected the stored origin to carry the control, got {:?}",
            fetched.text()
        );

        // The tagging create runs the same create path, so it admits the same configuration.
        let tagged = cloudfront(
            &router,
            "POST",
            &format!("/{API_VERSION}/distribution?WithTags"),
            &format!(
                "<DistributionConfigWithTags \
                 xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">{}<Tags/>\
                 </DistributionConfigWithTags>",
                config_xml("packager-create-tagged", &comment, &egress_domain, &control)
            ),
        )
        .await;
        assert_eq!(
            tagged.status, 201,
            "case {case:?}: expected HTTP 201 from CreateDistributionWithTags, got {} with {:?}",
            tagged.status,
            tagged.text()
        );

        // RULE (the refusal half): the same control on a domain whose kind is another service's
        // is refused, and nothing about this configuration is what was refused.
        let refused = cloudfront(
            &router,
            "POST",
            &format!("/{API_VERSION}/distribution"),
            &config_xml("packager-bucket", &comment, BUCKET_HOST, &control),
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 for a packager control on a bucket's own endpoint, \
             got {} with {:?}",
            refused.status,
            refused.text()
        );
        assert_eq!(
            refused.element("Code"),
            "IllegalOriginAccessConfiguration",
            "case {case:?}: expected IllegalOriginAccessConfiguration, got {:?}",
            refused.text()
        );
        assert_eq!(
            refused.element("Message"),
            ILLEGAL_PAIRING,
            "case {case:?}: expected the sentence this code is served with, got {:?}",
            refused.text()
        );
    }
}
