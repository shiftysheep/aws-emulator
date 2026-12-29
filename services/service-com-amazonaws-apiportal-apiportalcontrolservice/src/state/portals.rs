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

/// The default domain name assigned to a portal
/// (`EndpointConfigurationResponse$portalDefaultDomainName`, `@required`): the host this
/// emulator ANSWERS on, read off the endpoint it is served at (`served_base`, which
/// [`::smithy_server_runtime::OperationContext::endpoint`] reports).
///
/// "The default domain name assigned to the portal" is the host a reader of the portal
/// DIALS, carried as a bare name matching `^(([a-z0-9-]+\.)+[a-z0-9-]+)$` with no port
/// (`smithy_query(query="shape", shape="PortalDomainName")`), so it has to be a host this
/// process answers on: a name under a zone AWS serves resolves nowhere near this process,
/// or at genuine AWS infrastructure, and a name COMPOSED under the loopback zone is no
/// better, because a resolver answers the single label that zone reserves and not labels
/// prepended to it. The workspace's one reading of which host this emulator may announce
/// as a bare hostname answers that question
/// ([`::service_common::data_plane_addressing::announced_dns_host`]).
///
/// That reading answers a host the member's own form may not admit — the ONE label RFC 6761
/// reserves for the loopback interface, where this emulator is served on no port at all or
/// at an address no client can dial a name at, and any single-label name an operator serves
/// it under. For such a host the member carries the ADDRESS of the interface the core binds
/// its listeners on instead ([`::service_common::data_plane_addressing::SERVED_LOOPBACK_ADDRESS`]),
/// which `PortalDomainName` does admit: a name the member cannot carry is no address to
/// publish, and that address is the spelling of this process left.
///
/// Settled ONCE, by the create, and stored on the record, so every later reader of the
/// portal reports that one value.
pub fn portal_default_domain_name(served_base: &str) -> String {
    use ::service_common::data_plane_addressing as addressing;
    // A DNS name is case-insensitive and the member's pattern is lower case, so the host is
    // written in the case the member admits rather than the case it was reached in.
    let announced = addressing::announced_dns_host(served_base).to_ascii_lowercase();
    match is_portal_domain_name(&announced) {
        true => announced,
        false => addressing::SERVED_LOOPBACK_ADDRESS.to_string(),
    }
}

/// `PortalDomainName`'s `@length`, from
/// `smithy_query(query="shape", shape="PortalDomainName")`.
const PORTAL_DOMAIN_NAME_LENGTH: ::std::ops::RangeInclusive<usize> = 3..=256;

/// Whether `host` is a value `PortalDomainName` admits: [`PORTAL_DOMAIN_NAME_LENGTH`]
/// characters matching `^(([a-z0-9-]+\.)+[a-z0-9-]+)$` — two labels or more, each of
/// lowercase letters, digits and hyphens.
fn is_portal_domain_name(host: &str) -> bool {
    PORTAL_DOMAIN_NAME_LENGTH.contains(&host.len())
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

/// How many characters follow the leading `Z` of a hosted zone id, the width of the ids
/// AWS publishes for its own endpoint hosted zones.
const HOSTED_ZONE_ID_WIDTH: usize = 13;

/// The hosted zone of the portal domain
/// (`EndpointConfigurationResponse$portalDomainHostedZoneId`, `@required`): the zone a
/// caller writes an alias record for a custom domain against.
///
/// Every portal in a Region is served on the domain this service assigns there, so the
/// zone is a fact about the REGION: one id per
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

/// The publish state of a portal that nothing has published: publishing is OFF for it.
///
/// `PublishStatus` spells the state a portal is in with respect to publishing —
/// `PUBLISHED`, the two in-progress states, the two failure states and `DISABLED`
/// (`smithy_query(query="shape", shape="PublishStatus")`) — and a portal whose
/// documentation is not published is in the last of them: that is what a created portal
/// reports on the wire, before any publish request is made, and `UpdatePortalPublishStatus`
/// is what moves it. So the state is settled by the CREATE rather than left unset: a client
/// that branches on the publish state of the portal it just created reads a state, not an
/// absent member.
pub const PUBLISH_STATUS_DISABLED: &str = "DISABLED";

/// A preview the service is still building (`PreviewStatus`, `smithy_query(query="shape",
/// shape="PreviewStatus")`).
pub const PREVIEW_STATUS_IN_PROGRESS: &str = "PREVIEW_IN_PROGRESS";

/// A preview whose build has finished, which is the state `previewUrl` is reported in —
/// "present when `previewStatus` is `PREVIEW_READY`"
/// (`smithy_query(query="shape", shape="Preview")`).
pub const PREVIEW_STATUS_READY: &str = "PREVIEW_READY";

/// How long after the write that STARTS a preview build the `PREVIEW_IN_PROGRESS` ->
/// `PREVIEW_READY` transition falls due.
///
/// The same span this service gives every transition the clock owes
/// ([`super::RULE_EVALUATION_MILLIS`], [`super::DISCOVERY_PROVISIONING_MILLIS`]): the span
/// is never zero, so a caller polling straight after the write still observes the
/// transient state the real service reports while the build runs.
pub const PREVIEW_BUILD_MILLIS: i64 = 3_000;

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
    /// A `PublishStatus`: the state this portal is in with respect to publishing. Settled
    /// by the create at [`PUBLISH_STATUS_DISABLED`] — nothing has published the portal, so
    /// publishing is off for it — and moved from there by
    /// `UpdatePortalPublishStatus`, the operation that publishes a portal.
    pub publish_status: Option<String>,
    /// "The description supplied with the most recent publish request", so absent until
    /// one is made.
    pub publish_description: Option<String>,
    /// "When the portal was last published", absent for the same reason.
    pub published_at_millis: Option<i64>,
    /// A `PortalStatusException`, the failure detail attached to a publish or preview
    /// status. Absent while nothing has failed.
    pub status_exception: Option<PortalStatusException>,
    /// The `PreviewStatus` of the most recent preview build of this portal's content, or
    /// `None` for a portal no build was ever started for.
    ///
    /// A preview is "the most recent preview of the portal"
    /// (`smithy_query(query="doc", shape="PortalSummary", member="preview")`) and
    /// `CreatePortalPreview` "starts building a preview of the portal's current content"
    /// (`smithy_query(query="doc", shape="CreatePortalPreview")`) — so what the store holds
    /// is the BUILD: the status it is in, and the instant it falls ready
    /// ([`Portal::preview_ready_due_millis`]). The projection a response reports is
    /// [`Portal::preview`].
    pub preview_status: Option<String>,
    /// When the `PREVIEW_IN_PROGRESS` -> `PREVIEW_READY` transition of the current build
    /// falls due. Stored, never slept on: a reader materialises it once the clock has
    /// passed it ([`Portal::settle`]).
    pub preview_ready_due_millis: i64,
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

    /// Start a preview build of this portal's content: the build is
    /// [`PREVIEW_STATUS_IN_PROGRESS`] and falls ready [`PREVIEW_BUILD_MILLIS`] after the
    /// write that started it.
    ///
    /// Called by every write that starts one, so two writers cannot differ about what a
    /// started build reports.
    pub fn start_preview(&mut self, now_millis: i64) {
        self.preview_status = Some(PREVIEW_STATUS_IN_PROGRESS.to_string());
        self.preview_ready_due_millis = now_millis + PREVIEW_BUILD_MILLIS;
    }

    /// Materialise the transition the clock has already made due at `now_millis`: a
    /// preview build whose completion came due is ready from that instant onward whether
    /// or not anybody called.
    ///
    /// The portal itself was not updated by its own build finishing, so `updatedAt` does
    /// not move: what the clock owed is the build's status and nothing else.
    pub fn settle(&mut self, now_millis: i64) {
        if self.preview_status.as_deref() == Some(PREVIEW_STATUS_IN_PROGRESS)
            && self.preview_ready_due_millis <= now_millis
        {
            self.preview_status = Some(PREVIEW_STATUS_READY.to_string());
        }
    }

    /// The `Preview` this portal reports, for an emulator served at `endpoint_base`, or
    /// `None` for a portal no preview build was ever started for.
    ///
    /// `previewUrl` is "the URL to view the preview. Present when `previewStatus` is
    /// `PREVIEW_READY`" (`smithy_query(query="shape", shape="Preview")`), so it is reported
    /// for a finished build and for no other \u2014 and it addresses the preview plane THIS
    /// emulator serves the portal's page on ([`super::portal_preview_url`]), computed per
    /// read so the address always leads back to the endpoint the reader is talking to.
    pub fn preview(&self, endpoint_base: &str) -> Option<Preview> {
        let preview_status = self.preview_status.clone()?;
        let preview_url = (preview_status == PREVIEW_STATUS_READY)
            .then(|| super::portal_preview_url(endpoint_base, &self.portal_id));
        Some(Preview {
            preview_url,
            // A failure detail is attached to a build that FAILED, and nothing has failed
            // for this one: the page is rendered from the portal's own stored content.
            status_exception: ::std::option::Option::None,
            preview_status,
        })
    }

    /// This portal as one `ListPortals` item, for an emulator served at `endpoint_base`.
    ///
    /// `PortalSummary` carries every member `GetPortal` reports but the tags, so a
    /// listing and a read of one portal report the same record.
    pub fn summary(&self, endpoint_base: &str) -> PortalSummary {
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
            preview: self.preview(endpoint_base),
        }
    }

    /// Merge what an `UpdatePortal` request supplied into this record and bump
    /// `updatedAt`.
    ///
    /// "Only the fields supplied in the request are changed"
    /// (`smithy_query(query="doc", shape="UpdatePortal")`), so an absent member leaves the
    /// stored value exactly as it was, and a supplied one REPLACES it \u2014 `portalContent` is
    /// "the new display name, description, and theme", `includedProductArns` "replaces the
    /// current list", and an empty `logoUri` "removes the logo"
    /// (`smithy_query(query="operation", operation="UpdatePortal")`).
    ///
    /// Two things stay the SERVICE's whatever the request brought: `theme.logoUploadedAt`
    /// is "when the portal logo was last uploaded" \u2014 a fact about an upload this service
    /// performed, so it is taken from this call for a logo this call supplied, dropped with
    /// a logo this call removed, and otherwise left standing \u2014 and the portal's own default
    /// domain and hosted zone, which the create settled
    /// ([`portal_endpoint_configuration`] reports the request's custom domain over them).
    #[allow(clippy::too_many_arguments)]
    pub fn apply_update(
        &mut self,
        portal_content: Option<PortalContent>,
        endpoint_configuration: Option<&EndpointConfigurationRequest>,
        authorization: Option<Authorization>,
        rum_app_monitor_name: Option<String>,
        included_product_arns: Option<Vec<String>>,
        logo_uri: Option<String>,
        now_millis: i64,
    ) {
        let (logo_uri, logo_uploaded_at) = match logo_uri {
            // An empty string removes the logo, and with it the instant one was uploaded.
            Some(uri) if uri.is_empty() => (::std::option::Option::None, None),
            // A new location is a logo THIS call uploaded.
            Some(uri) => (
                Some(uri),
                Some(::aws_smithy_types::DateTime::from_millis(now_millis)),
            ),
            // Omitted: the logo the portal already had, and its upload instant, stand.
            None => (
                self.logo_uri.clone(),
                self.portal_content.theme.logo_uploaded_at,
            ),
        };
        self.logo_uri = logo_uri;
        if let Some(portal_content) = portal_content {
            self.portal_content = portal_content;
        }
        self.portal_content.theme.logo_uploaded_at = logo_uploaded_at;
        if let Some(authorization) = authorization {
            self.authorization = authorization;
        }
        if let Some(rum_app_monitor_name) = rum_app_monitor_name {
            self.rum_app_monitor_name = Some(rum_app_monitor_name);
        }
        if let Some(included_product_arns) = included_product_arns {
            self.included_product_arns = included_product_arns;
        }
        if let Some(requested) = endpoint_configuration {
            self.endpoint_configuration = portal_endpoint_configuration(
                self.endpoint_configuration.portal_default_domain_name.clone(),
                self.endpoint_configuration
                    .portal_domain_hosted_zone_id
                    .clone(),
                requested,
            );
        }
        self.updated_at_millis = now_millis;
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

    /// RULE: the domain a portal is assigned is the host this emulator ANSWERS on, read
    /// off the endpoint it is served at — never a name composed under a zone no resolver
    /// outside this process answers, and never one of AWS's own — and it satisfies
    /// `PortalDomainName`'s length and pattern.
    ///
    /// The rows span the bases `OperationContext::endpoint` reports: a loopback address
    /// literal with a port, the loopback NAME with one, a name an operator serves this
    /// emulator under, that name in capitals, a SINGLE-LABEL name of its own, a routable
    /// address, a bracketed IPv6 literal, a base in a zone AWS serves, and an emulator
    /// served on no port at all.
    #[test]
    fn the_assigned_portal_domain_is_a_host_this_emulator_answers_on() {
        use ::service_common::data_plane_addressing as addressing;
        let loopback = addressing::SERVED_LOOPBACK_ADDRESS.to_string();
        // (case, the base this emulator is served at, the domain a portal is assigned)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", "127.0.0.1"),
            ("the loopback name", "https://localhost:9297", &loopback),
            (
                "a name of its own",
                "https://emulator.example.test:39355",
                "emulator.example.test",
            ),
            (
                "that name in capitals",
                "https://Emulator.Example.Test:39355",
                "emulator.example.test",
            ),
            (
                "a single-label name of its own",
                "http://emulator:8080",
                &loopback,
            ),
            (
                "a routable address",
                "https://198.51.100.7:8443",
                "198.51.100.7",
            ),
            ("a bracketed IPv6 literal", "https://[::1]:8443", &loopback),
            (
                "a base in a zone AWS serves",
                "https://apiportal.us-west-2.amazonaws.com",
                &loopback,
            ),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                &loopback,
            ),
        ];
        for (case, served_base, expected) in rows {
            let domain = portal_default_domain_name(served_base);
            assert_eq!(
                &domain, expected,
                "case {case:?}: expected the domain {expected:?}, got {domain:?}"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&domain),
                "case {case:?}: the assigned domain must name no endpoint of AWS's own, got \
                 {domain:?}"
            );
            assert!(
                addressing::is_announceable_host(&domain),
                "case {case:?}: the assigned domain must be a host a client can dial, got \
                 {domain:?}"
            );
            // `PortalDomainName`: `@length(3, 256)` and `^(([a-z0-9-]+\.)+[a-z0-9-]+)$`
            // (`smithy_query(query="shape", shape="PortalDomainName")`).
            assert!(
                is_portal_domain_name(&domain),
                "case {case:?}: {domain:?} must satisfy PortalDomainName's length and pattern"
            );
        }
    }
}
