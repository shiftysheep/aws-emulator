// SPDX-License-Identifier: CC0-1.0

//! The origin-access-control PAIRING over an origin addressed at an ADDRESS OF THIS EMULATOR,
//! end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! RULE: a control is refused for an origin-type mismatch only where the KIND of origin the
//! `Origin$DomainName` addresses is KNOWN and differs from the one the control's
//! `OriginAccessControlOriginType` names. A bare address of this emulator — a `host[:port]`
//! with nothing beneath it, on the interface this process is served on — names no service: it
//! is the address a service with no hostname of AWS's own to announce publishes a resource's
//! own data plane at, so resources of EVERY service of this emulator answer there and nobody
//! can read a service off it. Such an origin therefore states no kind, and a control of ANY
//! type is admitted on it and stored. The pairing keeps refusing the addresses whose kind IS
//! known: a host under a service's own endpoint zone, and the path-style address this emulator
//! publishes an Amazon S3 bucket at — as does a hostname that names no service and no address
//! of this process, which is a third party's origin that no origin type's service answers for.
//!
//! Why this is the form that matters: `CreateChannelGroup`'s `EgressDomain` is "the output
//! domain where the source stream should be sent. Integrate the egress domain with a downstream
//! CDN (such as Amazon CloudFront)", and what this emulator announces there — like every other
//! member announcing a resource's own data plane to a client that resolves none of AWS's hosts —
//! is the host half of the address the caller reached this emulator at. So the documented way to
//! put CloudFront in front of such an origin, a control of that service's type on an origin whose
//! domain name is that announced value, has to be admitted. `super::mediapackagev2_egress_domain_origin`
//! in the router's own suites asserts it over the value MediaPackage v2 really announces.
//!
//! The rows differ along what the rule generalises over: the spellings a bare address of this
//! emulator takes (a loopback address with a port and the port-less host form a domain member
//! carries, the loopback NAME, a bracketed IPv6 literal, and the host an emulator served on no
//! port at all reports for itself), crossed with every `OriginAccessControlOriginType` the model
//! admits, and the call that submits the configuration (`CreateDistribution`,
//! `CreateDistributionWithTags`, `UpdateDistribution`).
//!
//! The harness (the router and the request helpers) is the distribution and origin access
//! control suites', reused rather than copied.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::ops::types::ORIGIN_ACCESS_CONTROL_ORIGIN_TYPES_VALUES;
use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::ILLEGAL_ORIGIN_ACCESS_CONTROL_ORIGIN_TYPE_MESSAGE;

use crate::distribution_lifecycle::{
    call, create_distribution, emulator, get_distribution, list_distributions, update_distribution,
    Answer, API_VERSION,
};
use crate::origin_access_control_lifecycle::create_control;

/// The AWS-managed cache policy `Managed-CachingOptimized`, which the default cache behaviour
/// of every configuration below names.
const CACHING_OPTIMIZED: &str = "658327ea-f89d-4fab-a63d-7e88639e58f6";

/// The `OriginAccessControlOriginType` whose origin is an Amazon S3 bucket, which is the one
/// type whose origin is specified with `S3OriginConfig` rather than `CustomOriginConfig`.
const S3: &str = "s3";

/// Every BARE address of this emulator the rule is asserted over: the spellings a client on
/// this machine reaches this process at, as a member announcing a resource's data plane carries
/// them — the port-less host form a domain member carries (`EgressDomain` names no port), the
/// authority forms a URL carries, and the host an emulator served on no port at all reports for
/// itself (`smithy_server_runtime::UNSERVED_URL_BASE`'s authority).
const EMULATOR_ADDRESSES: [(&str, &str); 5] = [
    (
        "the loopback address with no port, the form a domain member carries",
        "127.0.0.1",
    ),
    ("a loopback address with a port", "127.0.0.1:9297"),
    ("the loopback name with a port", "localhost:9297"),
    ("a bracketed IPv6 literal with a port", "[::1]:8443"),
    ("the host of an emulator served on no port", "emulator.invalid"),
];

/// One origin access control of `origin_type`, created through the API; answers its `Id`.
async fn control(router: &MultiServiceRouter, case: &str, name: &str, origin_type: &str) -> String {
    let body = format!(
        "<OriginAccessControlConfig \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <Name>{name}</Name><Description>the emulator-addressed origin suite</Description>\
         <SigningProtocol>sigv4</SigningProtocol><SigningBehavior>always</SigningBehavior>\
         <OriginAccessControlOriginType>{origin_type}</OriginAccessControlOriginType>\
         </OriginAccessControlConfig>"
    );
    let created = create_control(router, &body).await;
    assert_eq!(
        created.status, 201,
        "case {case}: expected HTTP 201 from CreateOriginAccessControl, got {} with {}",
        created.status, created.raw
    );
    created
        .root()
        .find_text("Id")
        .unwrap_or_else(|| panic!("case {case}: the created control reports no Id"))
        .to_string()
}

/// The `DistributionConfig` XML for one origin at `domain_name`, specified with the member the
/// model names its kind by (`S3OriginConfig` for the `s3` type's bucket, `CustomOriginConfig`
/// for every other) and naming `control`.
fn config_xml(
    reference: &str,
    comment: &str,
    domain_name: &str,
    origin_type: &str,
    control: &str,
) -> String {
    let specified = if origin_type == S3 {
        // The form the model documents for a bucket reached through an origin access control:
        // "specify an empty OriginAccessIdentity element".
        "<S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig>"
    } else {
        "<CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
         <OriginProtocolPolicy>https-only</OriginProtocolPolicy></CustomOriginConfig>"
    };
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items><Origin>\
         <Id>primary</Id><DomainName>{domain_name}</DomainName>{specified}\
         <OriginAccessControlId>{control}</OriginAccessControlId>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>https-only</ViewerProtocolPolicy>\
         <CachePolicyId>{CACHING_OPTIMIZED}</CachePolicyId></DefaultCacheBehavior>\
         <Comment>{comment}</Comment>\
         <PriceClass>PriceClass_All</PriceClass>\
         <Enabled>false</Enabled></DistributionConfig>"
    )
}

/// `POST /2020-05-31/distribution?WithTags`, whose payload wraps a `DistributionConfig` in a
/// `DistributionConfigWithTags`.
async fn create_distribution_with_tags(router: &MultiServiceRouter, config: &str) -> Answer {
    let body = format!(
        "<DistributionConfigWithTags \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">{config}<Tags/>\
         </DistributionConfigWithTags>"
    );
    call(
        router,
        "POST",
        &format!("/{API_VERSION}/distribution?WithTags"),
        Some(&body),
        None,
    )
    .await
}

/// The `DomainName` and the `OriginAccessControlId` the stored configuration reports for its
/// one origin.
fn stored_origin(answer: &Answer, case: &str) -> (String, String) {
    let items = answer
        .root()
        .at("DistributionConfig/Origins/Items")
        .unwrap_or_else(|| panic!("case {case}: no origin list in {}", answer.raw));
    let origins = items.children_named("Origin");
    let origin = origins
        .first()
        .unwrap_or_else(|| panic!("case {case}: no origin in {}", answer.raw));
    (
        origin.text_at("DomainName").unwrap_or_default().to_string(),
        origin
            .text_at("OriginAccessControlId")
            .unwrap_or_default()
            .to_string(),
    )
}

/// Assert `answer` is the refusal the rule states for a pairing whose origin kind IS known and
/// differs: HTTP 400, `IllegalOriginAccessConfiguration` and the sentence this code is served
/// with.
fn assert_refused(answer: &Answer, case: &str, operation: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case} ({operation}): expected HTTP 400 for a control fronting an origin of \
         another kind, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "IllegalOriginAccessConfiguration",
        "case {case} ({operation}): expected IllegalOriginAccessConfiguration, got {:?} with {}",
        answer.error_code(),
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, ILLEGAL_ORIGIN_ACCESS_CONTROL_ORIGIN_TYPE_MESSAGE,
        "case {case} ({operation}): expected the sentence this code is served with, got \
         {message:?}"
    );
}

/// RULE: an origin at a bare address of this emulator states no kind, so a control of ANY
/// origin type is admitted on it by both creates and stored as submitted.
#[tokio::test]
async fn a_create_admits_a_control_of_any_type_on_an_origin_at_an_address_of_this_emulator() {
    for (address_case, domain_name) in EMULATOR_ADDRESSES {
        for origin_type in ORIGIN_ACCESS_CONTROL_ORIGIN_TYPES_VALUES {
            let case = format!("a {origin_type} control on {address_case}");
            let router = emulator();
            let control_id = control(&router, &case, "address-control", origin_type).await;
            let reference = format!("address-{origin_type}-{domain_name}");
            let comment = format!("the configuration of {case}");
            let config = config_xml(
                &reference,
                &comment,
                domain_name,
                origin_type,
                &control_id,
            );

            let created = create_distribution(&router, &config).await;
            assert_eq!(
                created.status, 201,
                "case {case}: expected HTTP 201 for a control on an origin whose kind is not \
                 stated, got {} with {}",
                created.status, created.raw
            );
            // The accepted pairing is STORED: the distribution reads back with that control on
            // that origin, at that address.
            let id = created.root().text_at("Id").unwrap_or_default().to_string();
            let fetched = get_distribution(&router, &id).await;
            assert_eq!(
                stored_origin(&fetched, &case),
                (domain_name.to_string(), control_id.clone()),
                "case {case}: expected the stored origin to carry the address and the control, \
                 got {}",
                fetched.raw
            );

            // The tagging create runs the same create path, so it admits the same pairing.
            let tagged = create_distribution_with_tags(
                &router,
                &config_xml(
                    &format!("{reference}-tagged"),
                    &comment,
                    domain_name,
                    origin_type,
                    &control_id,
                ),
            )
            .await;
            assert_eq!(
                tagged.status, 201,
                "case {case}: expected HTTP 201 from CreateDistributionWithTags, got {} with {}",
                tagged.status, tagged.raw
            );
        }
    }
}

/// One address whose kind IS known, and so still refuses a control of another type.
struct KnownKind {
    case: &'static str,
    domain_name: &'static str,
    /// The origin type whose service answers there, for the row where one does.
    fronted_by: Option<&'static str>,
}

/// The addresses whose kind the pairing still reads, beside the bare addresses above: a host
/// under a service's own endpoint zone, the path-style address this emulator publishes an
/// Amazon S3 bucket at (an address with a bucket BENEATH it, which is no bare address), and a
/// hostname that names no service and no address of this process at all.
const KNOWN_KINDS: [KnownKind; 3] = [
    KnownKind {
        case: "an Amazon S3 bucket at its own REST endpoint",
        domain_name: "reports.s3.us-east-1.amazonaws.com",
        fronted_by: Some(S3),
    },
    KnownKind {
        case: "an Amazon S3 bucket at the path-style address this emulator publishes",
        domain_name: "127.0.0.1:9297/reports",
        fronted_by: Some(S3),
    },
    KnownKind {
        case: "a customer domain that is nobody's service endpoint",
        domain_name: "content.example.com",
        fronted_by: None,
    },
];

/// RULE: the bare-address reading widens nothing else — an origin whose kind the address DOES
/// state still refuses a control of another type, with nothing stored, and still admits the
/// control of the type whose service answers there.
#[tokio::test]
async fn an_address_that_states_its_kind_still_decides_the_pairing() {
    for known in KNOWN_KINDS {
        let KnownKind {
            case,
            domain_name,
            fronted_by,
        } = known;
        // A control of a type this origin is NOT: the first type the catalog lists that no
        // service of this address answers for.
        let other_type = ORIGIN_ACCESS_CONTROL_ORIGIN_TYPES_VALUES
            .iter()
            .find(|origin_type| Some(**origin_type) != fronted_by)
            .expect("the catalog lists more than one origin type");
        let case = format!("a {other_type} control on {case}");
        let router = emulator();
        let control_id = control(&router, &case, "known-kind-control", other_type).await;
        let reference = format!("known-{other_type}-{domain_name}");
        let comment = format!("the configuration of {case}");
        let config = config_xml(&reference, &comment, domain_name, other_type, &control_id);

        assert_refused(
            &create_distribution(&router, &config).await,
            &case,
            "CreateDistribution",
        );
        assert_refused(
            &create_distribution_with_tags(&router, &config).await,
            &case,
            "CreateDistributionWithTags",
        );
        let listed = list_distributions(&router, "").await;
        assert_eq!(
            listed.root().text_at("Quantity"),
            Some("0"),
            "case {case}: expected the refusals to create nothing, got {}",
            listed.raw
        );

        // The control of the type whose service DOES answer there is still admitted, so what
        // was refused is the pairing and nothing else about the configuration.
        let Some(fronted_by) = fronted_by else {
            continue;
        };
        let matched = control(&router, &case, "known-kind-matched", fronted_by).await;
        let paired = create_distribution(
            &router,
            &config_xml(
                &format!("{reference}-paired"),
                &comment,
                domain_name,
                fronted_by,
                &matched,
            ),
        )
        .await;
        assert_eq!(
            paired.status, 201,
            "case {case}: expected the control of this address's own kind to be admitted, got \
             {} with {}",
            paired.status, paired.raw
        );
    }
}

/// RULE: `UpdateDistribution` reads the same pairing — an origin may be moved onto a bare
/// address of this emulator while keeping its control, and an update that would move it onto an
/// address of another kind is refused and changes nothing.
#[tokio::test]
async fn an_update_may_move_an_origin_onto_an_address_of_this_emulator() {
    let case = "an update over a mediapackagev2-fronted origin";
    let router = emulator();
    let origin_type = "mediapackagev2";
    let control_id = control(&router, case, "address-update-control", origin_type).await;
    let reference = "address-update";
    let comment = "the configuration of an updated packager origin";
    // Created at the host form AWS publishes a MediaPackage v2 channel group's egress under,
    // which that service's type is the one for.
    let published = "a1b2c3.egress.d4e5f6.mediapackagev2.us-east-1.amazonaws.com";
    let created = create_distribution(
        &router,
        &config_xml(reference, comment, published, origin_type, &control_id),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case}: expected HTTP 201 from CreateDistribution, got {} with {}",
        created.status, created.raw
    );
    let id = created.root().text_at("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();

    // Onto the address this emulator announces the same plane at for a client that resolves no
    // host of AWS's own: admitted, and stored.
    let announced = "127.0.0.1";
    let moved = update_distribution(
        &router,
        &id,
        &config_xml(reference, comment, announced, origin_type, &control_id),
        Some(&etag),
    )
    .await;
    assert_eq!(
        moved.status, 200,
        "case {case}: expected HTTP 200 from an update onto an address of this emulator, got {} \
         with {}",
        moved.status, moved.raw
    );
    let fetched = get_distribution(&router, &id).await;
    assert_eq!(
        stored_origin(&fetched, case),
        (announced.to_string(), control_id.clone()),
        "case {case}: expected the update to store the announced address, got {}",
        fetched.raw
    );
    let etag = fetched.header("etag").to_string();

    // Onto an address whose kind is another service's: refused, and nothing changed.
    let refused = update_distribution(
        &router,
        &id,
        &config_xml(
            reference,
            comment,
            "reports.s3.us-east-1.amazonaws.com",
            origin_type,
            &control_id,
        ),
        Some(&etag),
    )
    .await;
    assert_refused(&refused, case, "UpdateDistribution");
    let fetched = get_distribution(&router, &id).await;
    assert_eq!(
        stored_origin(&fetched, case),
        (announced.to_string(), control_id.clone()),
        "case {case}: expected the refused update to leave the stored origin alone, got {}",
        fetched.raw
    );
    assert_eq!(
        fetched.header("etag"),
        etag,
        "case {case}: expected the refused update to leave the version at {etag}, got {:?}",
        fetched.header("etag")
    );
}
