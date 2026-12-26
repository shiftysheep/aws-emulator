// SPDX-License-Identifier: CC0-1.0

//! The portal resource: the record `CreatePortal` writes, `GetPortal` reads and
//! `ListPortals` reports a summary of, the forms of the identifiers the service mints
//! for it, and the rules every writer of a portal shares.
//!
//! A portal "publishes documentation for the products it includes"
//! (`smithy_query(query="doc", shape="CreatePortal")`), so the products it includes are
//! REFERENCES to the product records in [`super::products`]: the resolution a reference
//! has to pass lives here, beside the record that carries it, so every writer of a
//! portal's included products resolves them the one way.

use std::collections::BTreeMap;
use std::collections::HashMap;

use crate::ops::types::{
    Authorization, EndpointConfigurationRequest, EndpointConfigurationResponse, PortalContent,
    PortalStatusException, PortalSummary, Preview,
};

/// The most portals this emulator's store will hold.
///
/// A bound on the store rather than an AWS-published quota, the same bound
/// [`super::MAX_PRODUCTS`] puts on the other account-level resource of this control
/// plane: nothing else limits how many portals a caller can create, and an in-memory
/// store on a developer's machine must not grow without one. Beyond this `CreatePortal`
/// answers the `LimitExceededException` it models.
pub const MAX_PORTALS: usize = 200;

/// The `ResourceNotFoundException` message for a portal the store does not hold.
///
/// The whole sentence is fixed text, in the same form as the other resources of this
/// control plane ([`super::PRODUCT_NOT_FOUND_MESSAGE`] and its siblings): the resource's
/// name, then `not found`. The id the request named is part of the request rather than
/// of the sentence.
pub const PORTAL_NOT_FOUND_MESSAGE: &str = "Portal not found";

/// The `portalId` for the `sequence`-th portal this store minted.
///
/// `PortalId` is `@length(min: 10, max: 30)` with pattern `^[a-z0-9]+$`
/// (`smithy_query(query="shape", shape="PortalId")`), which this form satisfies: two
/// lowercase letters and eight lowercase hex digits, ten characters in all. It is drawn
/// from a monotonic counter, so an id is unique for the life of the store and no later
/// create reuses a deleted portal's id. Written in its own prefix, so a portal id is
/// never mistaken for one of the product ids [`super::product_id`] mints.
pub fn portal_id(sequence: u64) -> String {
    format!("pt{sequence:08x}")
}

/// The segment that names a portal inside an API Portal ARN's resource portion, the same
/// one the operation URIs address a portal by (`/portals/{portalId}`).
const PORTAL_RESOURCE_PREFIX: &str = "portals/";

/// The `portalArn` of `portal_id` in `region`.
///
/// `PortalArn` carries `@length(min: 20, max: 1011)` and an `@arnReference` to
/// `AWS::APIPortal::Portal` rather than a pattern of its own
/// (`smithy_query(query="shape", shape="PortalArn")`), so the resource portion follows
/// the form the other resources of this service are named by
/// ([`super::product_arn`]): the collection the operation URIs address, then the id. The
/// partition and account segments come from the emulator's own ARN builder.
pub fn portal_arn(region: &str, portal_id: &str) -> String {
    ::engine::emulator_arn(
        "apiportal",
        region,
        &format!("{PORTAL_RESOURCE_PREFIX}{portal_id}"),
    )
}

/// The `portalId` a `PortalArn` names, or `None` when `arn` is not an API Portal ARN of
/// this account naming a portal.
///
/// The inverse of [`portal_arn`] and the ONE reading of a portal ARN, so the
/// ARN-addressed tagging surface and the portal's own reads cannot disagree about which
/// portal an ARN names. A resource portion carrying a further `/` names a sub-resource of
/// the portal rather than the portal itself.
pub fn parse_portal_arn(arn: &str) -> Option<&str> {
    let portal_id = super::parse_apiportal_resource(arn)?.strip_prefix(PORTAL_RESOURCE_PREFIX)?;
    (!portal_id.is_empty() && !portal_id.contains('/')).then_some(portal_id)
}

/// The label that names the portal plane inside the host a portal is served on, between
/// the portal's own id and the Region it lives in.
const PORTAL_DEFAULT_DOMAIN_LABEL: &str = "portal";

/// The default domain name assigned to a portal
/// (`EndpointConfigurationResponse$portalDefaultDomainName`, `@required`):
/// `{portalId}.portal.{region}.localhost`.
///
/// The member is a bare host matching `^(([a-z0-9-]+\.)+[a-z0-9-]+)$`
/// (`smithy_query(query="shape", shape="PortalDomainName")`), the service ASSIGNS it, and
/// it is the one address a reader of the portal is handed — so it names ONE portal and
/// nothing else, and it is written in the zone a resolver answers with the interface this
/// process is reached on (`service_common::data_plane_addressing::LOOPBACK_ZONE`). A name
/// written in a zone of AWS's own would resolve nowhere near this process, or at genuine
/// AWS infrastructure, so no name this emulator assigns may be written there.
///
/// Settled ONCE, by the create, and stored on the record, so every later reader of the
/// portal reports that one value.
pub fn portal_default_domain_name(region: &str, portal_id: &str) -> String {
    format!(
        "{portal_id}.{PORTAL_DEFAULT_DOMAIN_LABEL}.{}.{}",
        ::service_common::data_plane_addressing::dns_label(region),
        ::service_common::data_plane_addressing::LOOPBACK_ZONE
    )
}

/// How many characters follow the leading `Z` of a hosted zone id, the width of the ids
/// AWS publishes for its own endpoint hosted zones.
const HOSTED_ZONE_ID_WIDTH: usize = 13;

/// The hosted zone of the portal domain
/// (`EndpointConfigurationResponse$portalDomainHostedZoneId`, `@required`): the zone a
/// caller writes an alias record for a custom domain against.
///
/// Every portal in a Region is served on the domain this service assigns there
/// ([`portal_default_domain_name`]), so the zone is a fact about the REGION: one id per
/// Region, the same for every portal created in it and for every read of one. AWS assigns
/// such an id and publishes no formula for it, and this service cites none for API
/// Portal, so the id is MINTED from the Region in the published `Z`-prefixed form — the
/// digits-and-uppercase alphabet a server-assigned id is written in
/// (`service_common::minted_base36`, the tree's one mint for such an id). Reporting
/// nothing instead would say the portal's domain sits in no hosted zone at all, which is
/// true of no portal.
pub fn portal_domain_hosted_zone_id(region: &str) -> String {
    format!(
        "Z{}",
        ::service_common::minted_base36(
            &format!("apiportal-portal-domain/{region}"),
            HOSTED_ZONE_ID_WIDTH
        )
    )
}

/// The domain configuration a portal reports, built from the configuration the request
/// brought and the two values the SERVICE assigns.
///
/// `EndpointConfigurationRequest` is a union: `none` is "serve the portal only on its
/// default domain" and `acmManaged` is the account's own domain with the ACM certificate
/// that covers it (`smithy_query(query="shape", shape="EndpointConfigurationRequest")`),
/// so `domainName` and `certificateArn` are reported for the second alternative and for
/// no other — "absent if the portal has no custom domain". The portal's own default
/// domain and its hosted zone are the service's, never the request's.
pub fn portal_endpoint_configuration(
    portal_default_domain_name: String,
    portal_domain_hosted_zone_id: String,
    requested: &EndpointConfigurationRequest,
) -> EndpointConfigurationResponse {
    let acm_managed = match requested {
        EndpointConfigurationRequest::acmManaged(acm_managed) => Some(acm_managed),
        EndpointConfigurationRequest::None(_) => None,
    };
    EndpointConfigurationResponse {
        domain_name: acm_managed.map(|managed| managed.domain_name.clone()),
        certificate_arn: acm_managed.map(|managed| managed.certificate_arn.clone()),
        portal_domain_hosted_zone_id,
        portal_default_domain_name,
    }
}

/// `portal_content` as the service persists it: the display settings the request brought,
/// with `theme.logoUploadedAt` set to the instant the logo this call uploaded was
/// uploaded, and absent when the request brought no logo.
///
/// `PortalTheme$logoUploadedAt` is "when the portal logo was last uploaded. Absent if the
/// portal has no logo" (`smithy_query(query="shape", shape="PortalTheme")`) — a fact about
/// an upload the SERVICE performed rather than a value a caller owns, so it is taken from
/// this call and not from whatever the request filled the member in with. The logo itself
/// is `logoUri`, "the S3 location of the portal logo", which the request carries beside
/// the content.
pub fn uploaded_portal_content(
    mut portal_content: PortalContent,
    logo_uri: Option<&String>,
    now_millis: i64,
) -> PortalContent {
    portal_content.theme.logo_uploaded_at =
        logo_uri.map(|_| ::aws_smithy_types::DateTime::from_millis(now_millis));
    portal_content
}

/// The message a portal write naming an `includedProductArns` entry of THIS account that
/// it holds no product under is refused with, or `None` when every entry resolves.
///
/// "The ARNs of the products the portal includes" name the products a portal PUBLISHES
/// documentation for (`smithy_query(query="doc", shape="CreatePortal")`), so a portal
/// cannot include a product of the account that does not exist: the write is refused with
/// the sentence this control plane reports a product it holds no record of with
/// ([`super::PRODUCT_NOT_FOUND_MESSAGE`]). The FIRST unresolved entry decides, in the
/// order the request listed them.
///
/// An ARN naming ANOTHER account's product is not resolved and not refused: a product is
/// a shareable resource — `PutProductSharingPolicy` shares it and `ListProducts`'
/// `resourceOwner` reads the products other accounts shared — so such an ARN is a
/// legitimate inclusion this store holds no record of, the same reading every other
/// cross-account question of this crate takes of a record it cannot see.
///
/// The entries have already been held to their FORM by the validating walk ahead of the
/// handler, since `IncludedProductArns`' member carries `ProductArn`'s own `@pattern`.
///
/// Shared by every writer of a portal's included products, so two writers cannot differ
/// about which products a portal may include.
pub fn unresolved_included_product<'a, I>(
    products: &BTreeMap<String, super::Product>,
    arns: I,
) -> Option<String>
where
    I: IntoIterator<Item = &'a str>,
{
    for arn in arns {
        let Some((account, _)) = super::parse_apiportal_arn(arn) else {
            continue;
        };
        if !account.is_empty() && !super::is_emulator_account(account) {
            continue;
        }
        if super::parse_product_arn(arn).is_none_or(|product_id| !products.contains_key(product_id))
        {
            return Some(super::PRODUCT_NOT_FOUND_MESSAGE.to_string());
        }
    }
    None
}

/// One portal, as the store holds it.
#[derive(Debug, Clone)]
pub struct Portal {
    pub portal_id: String,
    pub portal_arn: String,
    /// `PortalContent`: the portal's display name, description and theme, as
    /// [`uploaded_portal_content`] persists it.
    pub portal_content: PortalContent,
    /// `Authorization`: how readers sign in, and whether fine-grained access control is
    /// on. Required on the request and on every response, so a portal always carries one.
    pub authorization: Authorization,
    /// The domain configuration this portal reports, settled once by the create
    /// ([`portal_endpoint_configuration`]) so every later read answers the same domains.
    pub endpoint_configuration: EndpointConfigurationResponse,
    /// The ARNs of the products this portal includes, in the order the request listed
    /// them: `includedProductArns` is a list, so its order is the request's and the
    /// response reports it back.
    pub included_product_arns: Vec<String>,
    /// `logoUri`, "the S3 location of the portal logo". No response member reports it —
    /// what a reader sees of it is `theme.logoUploadedAt` — so it is held for the portal
    /// that carries it rather than echoed.
    pub logo_uri: Option<String>,
    /// `rumAppMonitorName`, the CloudWatch RUM app monitor that collects reader
    /// telemetry. Absent until a write supplies one.
    pub rum_app_monitor_name: Option<String>,
    /// A `PublishStatus`. `None` until a publish request moves it: the member is "absent
    /// if the portal has never been published"
    /// (`smithy_query(query="doc", shape="PortalSummary", member="publishStatus")`), and
    /// `UpdatePortalPublishStatus` is the operation that publishes a portal.
    pub publish_status: Option<String>,
    /// "The description supplied with the most recent publish request", so absent until
    /// one is made.
    pub publish_description: Option<String>,
    /// "When the portal was last published", absent for the same reason.
    pub published_at_millis: Option<i64>,
    /// A `PortalStatusException`, the failure detail attached to a publish or preview
    /// status. Absent while nothing has failed.
    pub status_exception: Option<PortalStatusException>,
    /// "The most recent preview of the portal. Absent if no preview has been created"
    /// (`smithy_query(query="doc", shape="PortalSummary", member="preview")`), which
    /// `CreatePortalPreview` is the operation that creates.
    pub preview: Option<Preview>,
    pub updated_at_millis: i64,
    pub tags: BTreeMap<String, String>,
}

impl Portal {
    /// `updatedAt`, in the modelled timestamp shape.
    pub fn updated_at(&self) -> ::aws_smithy_types::DateTime {
        ::aws_smithy_types::DateTime::from_millis(self.updated_at_millis)
    }

    /// `publishedAt`, in the modelled timestamp shape, for a portal that has been
    /// published.
    pub fn published_at(&self) -> Option<::aws_smithy_types::DateTime> {
        self.published_at_millis
            .map(::aws_smithy_types::DateTime::from_millis)
    }

    /// `tags` as a response reports them ([`super::reported_tags`]): the tag set this
    /// portal carries, the empty map included.
    pub fn tags(&self) -> Option<HashMap<String, String>> {
        super::reported_tags(&self.tags)
    }

    /// This portal as one `ListPortals` item.
    ///
    /// `PortalSummary` carries every member `GetPortal` reports but the tags, so a
    /// listing and a read of one portal report the same record.
    pub fn summary(&self) -> PortalSummary {
        PortalSummary {
            portal_id: self.portal_id.clone(),
            portal_arn: self.portal_arn.clone(),
            endpoint_configuration: self.endpoint_configuration.clone(),
            authorization: self.authorization.clone(),
            portal_content: self.portal_content.clone(),
            included_product_arns: self.included_product_arns.clone(),
            publish_status: self.publish_status.clone(),
            status_exception: self.status_exception.clone(),
            updated_at: self.updated_at(),
            published_at: self.published_at(),
            publish_description: self.publish_description.clone(),
            rum_app_monitor_name: self.rum_app_monitor_name.clone(),
            preview: self.preview.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minted portal ARN parses back to the portal it names, and an ARN of another
    /// resource, another account or another service does not resolve as one.
    ///
    /// The rows differ in the segment that leaves the issued form: the collection, a
    /// sub-resource under it, the account, the service, and a value that is no ARN.
    #[test]
    fn a_portal_arn_parses_back_to_the_portal_it_names() {
        let arn = portal_arn("us-west-2", "pt00000001");
        assert_eq!(
            parse_portal_arn(&arn),
            Some("pt00000001"),
            "case {arn:?}: a minted PortalArn must parse back to its portal"
        );

        for arn in [
            "arn:aws:apiportal:us-west-2:000000000000:products/p000000001",
            "arn:aws:apiportal:us-west-2:000000000000:portals/pt00000001/preview",
            "arn:aws:apiportal:us-west-2:000000000000:portals/",
            "arn:aws:apiportal:us-west-2:111111111111:portals/pt00000001",
            "arn:aws:apigateway:us-west-2:000000000000:portals/pt00000001",
            "not-an-arn",
        ] {
            assert_eq!(
                parse_portal_arn(arn),
                None,
                "case {arn:?}: expected no Portal reference, got one"
            );
        }
    }

    /// The hosted zone of a portal domain is one id per Region: the same for every read
    /// and every portal of a Region, different for different Regions, and written in the
    /// `Z`-prefixed form AWS publishes such an id in.
    #[test]
    fn the_portal_domain_hosted_zone_is_one_id_per_region() {
        let regions = ["us-east-1", "us-west-2", "eu-central-1", "ap-southeast-2"];
        for region in regions {
            let id = portal_domain_hosted_zone_id(region);
            assert_eq!(
                id,
                portal_domain_hosted_zone_id(region),
                "case {region:?}: the hosted zone id must be stable across reads, got {id}"
            );
            assert_eq!(
                id.len(),
                HOSTED_ZONE_ID_WIDTH + 1,
                "case {region:?}: a hosted zone id is a Z and {HOSTED_ZONE_ID_WIDTH} \
                 characters, got {id}"
            );
            let Some(minted) = id.strip_prefix('Z') else {
                panic!("case {region:?}: a hosted zone id starts with Z, got {id}");
            };
            assert!(
                minted
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()),
                "case {region:?}: a hosted zone id is digits and uppercase letters, got {id}"
            );
        }
        for (left, right) in [
            ("us-east-1", "us-west-2"),
            ("us-west-2", "eu-central-1"),
            ("eu-central-1", "ap-southeast-2"),
        ] {
            assert_ne!(
                portal_domain_hosted_zone_id(left),
                portal_domain_hosted_zone_id(right),
                "case {left:?}/{right:?}: two Regions must not report one hosted zone id"
            );
        }
    }

    /// The domain a portal is assigned names that portal, in the zone that resolves to
    /// the interface this process is reached on, and satisfies `PortalDomainName`'s own
    /// pattern — one row per Region shape the service mints an ARN in.
    #[test]
    fn the_assigned_portal_domain_names_the_portal_on_the_loopback_zone() {
        for (region, portal) in [
            ("us-west-2", "pt00000001"),
            ("eu-central-1", "pt0000000a"),
            ("us-gov-east-1", &"z".repeat(30)),
        ] {
            let domain = portal_default_domain_name(region, portal);
            assert!(
                domain.starts_with(&format!("{portal}.")),
                "case {region:?}/{portal:?}: the domain must name the portal, got {domain}"
            );
            assert!(
                domain.ends_with(&format!(
                    ".{}",
                    ::service_common::data_plane_addressing::LOOPBACK_ZONE
                )),
                "case {region:?}/{portal:?}: the domain must sit in the zone that resolves \
                 to this process, got {domain}"
            );
            assert!(
                ::service_common::data_plane_addressing::names_the_loopback_interface(&domain),
                "case {region:?}/{portal:?}: {domain} must resolve to this process"
            );
            let labelled = domain.split('.').all(|label| {
                !label.is_empty()
                    && label
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            });
            assert!(
                labelled && domain.contains('.'),
                "case {region:?}/{portal:?}: {domain} must satisfy PortalDomainName's pattern"
            );
        }
    }
}
