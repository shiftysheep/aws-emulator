// SPDX-License-Identifier: CC0-1.0

//! The buyer-facing pages a fulfillment option's record names, and the address this emulator
//! serves each of them at.
//!
//! Two arms of the `FulfillmentOption` union carry an address a BUYER follows rather than
//! calls: a SaaS option's `fulfillmentUrl`, "The URL of the seller's software registration
//! landing page", and `launchUrl`, "The URL that a buyer uses to launch the seller's SaaS
//! product" (`smithy_query(query="shape",shape="SaasFulfillmentOption")`), and an API option's
//! `registrationWithSeller` access model, which names that same registration landing page
//! (`smithy_query(query="shape",shape="ApiRegistrationWithSellerConfiguration")`). AWS serves
//! them on the seller's own hosts, which this emulator neither owns nor answers on, so what it
//! publishes is an address of its OWN: the address this process answers requests at
//! ([`super::announced_page_base`]) followed by the path the RECORD stores, which
//! `crate::service` answers from that same stored record. A URL published on any other address
//! is one the client can render but never dereference.
//!
//! Which of those pages an option has is therefore a property of its RECORD, read off the
//! member that carries the address ([`FulfillmentOptionRecord::stored_page`]): the option
//! announces exactly the pages the catalog holds for it, no member is composed for a record
//! that names none, and the address that is served here is the one the record stores — so the
//! page a buyer opens and the page the option publishes cannot drift apart.

use super::*;

/// Which buyer-facing page of a SaaS fulfillment option an address names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaasPage {
    /// The seller's software registration landing page, which `fulfillmentUrl` names.
    Registration,
    /// The page a launch of the product sends the buyer to, which `launchUrl` names.
    Launch,
}

impl SaasPage {
    /// The last path segment that names this page.
    const fn segment(self) -> &'static str {
        match self {
            Self::Registration => "register",
            Self::Launch => "launch",
        }
    }

    /// The page a path segment names, and `None` for a segment naming neither.
    const fn from_segment(segment: &str) -> Option<Self> {
        match segment.as_bytes() {
            b"register" => Some(Self::Registration),
            b"launch" => Some(Self::Launch),
            _ => None,
        }
    }

    /// What the page is headed, which is what it is FOR: registering for the product, or
    /// launching it.
    const fn heading(self) -> &'static str {
        match self {
            Self::Registration => "Register for this product",
            Self::Launch => "Launch this product",
        }
    }
}

/// Which buyer-facing pages a fulfillment option's record names, as the SEED states them.
///
/// A record names none by default ([`Default`]), so an option announces a page only where the
/// catalog holds one for it — the members that carry those addresses are all optional and the
/// presence of one is what a client branches on. What the record then STORES is each named
/// page's own path ([`saas_page_path`]), so the option's record is the one statement of which
/// pages it has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SaasServedPages {
    /// Whether the record names a registration landing page.
    pub registration: bool,
    /// Whether the record names a launch page.
    pub launch: bool,
}

impl SaasServedPages {
    /// Whether this record names `page`.
    pub const fn names(self, page: SaasPage) -> bool {
        match page {
            SaasPage::Registration => self.registration,
            SaasPage::Launch => self.launch,
        }
    }
}

/// The segment that names this service's SaaS fulfillment plane, behind the reserved
/// namespace segment every plane this emulator serves at its own front door is addressed
/// under (`service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`):
/// `/_aws/marketplace-discovery-saas-fulfillment/{fulfillmentOptionId}/{authenticator}/{page}`.
///
/// Shared by the URL an option announces and by the route that answers there, so the address
/// this service publishes is the address it serves.
pub const SAAS_FULFILLMENT_PLANE_SEGMENT: &str = "marketplace-discovery-saas-fulfillment";

/// The media type a buyer-facing page is served as: a web page, from this emulator's own
/// origin.
pub const SAAS_PAGE_MEDIA_TYPE: &str = "text/html; charset=utf-8";

/// The request path `page` of the fulfillment option `fulfillment_option_id` is served at.
///
/// The address carries the authenticator this process minted for that option
/// ([`super::media_address`]), because a buyer's browser opens it with no credential of its
/// own: an address assembled from the option id alone is one this service never handed out.
pub fn saas_page_path(fulfillment_option_id: &str, page: SaasPage) -> String {
    format!(
        "/{}/{SAAS_FULFILLMENT_PLANE_SEGMENT}/{fulfillment_option_id}/{}/{}",
        ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE,
        super::media_address::authenticator(fulfillment_option_id),
        page.segment()
    )
}

/// Where a buyer reaches `page` of the fulfillment option `fulfillment_option_id`: the
/// endpoint THIS emulator is served at (`endpoint_base`) followed by that page's own path.
pub fn saas_page_url(endpoint_base: &str, fulfillment_option_id: &str, page: SaasPage) -> String {
    format!(
        "{}{}",
        endpoint_base.trim_end_matches('/'),
        saas_page_path(fulfillment_option_id, page)
    )
}

/// The fulfillment option and page a request `uri` addresses, for a path of the form
/// [`saas_page_path`] mints, and `None` for every other path.
///
/// The inverse of the minting above, read through the shared addressing module, so a URL
/// this service published resolves back to the record behind it. The authenticator the
/// address carries is checked here, before any store is reached, so a path a caller
/// assembled addresses nothing. Nothing below the page's own segment is this route: a page
/// is one document, not a path space.
pub fn saas_page_route(uri: &str) -> Option<(&str, SaasPage)> {
    use ::service_common::data_plane_addressing::{first_segment, EMULATOR_PATH_NAMESPACE};
    let (namespace, rest) = first_segment(request_target_path(uri))?;
    if namespace != EMULATOR_PATH_NAMESPACE {
        return None;
    }
    let (plane, rest) = first_segment(rest)?;
    if plane != SAAS_FULFILLMENT_PLANE_SEGMENT {
        return None;
    }
    let (fulfillment_option_id, rest) = first_segment(rest)?;
    let (authenticator, rest) = first_segment(rest)?;
    let (page, below) = first_segment(rest)?;
    if fulfillment_option_id.is_empty()
        || below != "/"
        || !super::media_address::authenticates(fulfillment_option_id, authenticator)
    {
        return None;
    }
    SaasPage::from_segment(page).map(|page| (fulfillment_option_id, page))
}

/// The PATH of a request target, whether it arrived in origin form (`/a/b?q`) or in absolute
/// form (`https://host/a/b?q`), which is how a request that carries its endpoint in the URI
/// spells the same address.
///
/// Shared with the catalog's other served planes ([`super::listing_logo`],
/// [`super::catalog_pages`]), so every address this service publishes is read back out of a
/// request the same way.
pub(super) fn request_target_path(uri: &str) -> &str {
    let path = uri.split(['?', '#']).next().unwrap_or(uri);
    match path.split_once("://") {
        Some((_scheme, authority_and_path)) => authority_and_path
            .find('/')
            .map_or("/", |at| &authority_and_path[at..]),
        None => path,
    }
}

impl ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState {
    /// The page this emulator serves at the address `page` of the fulfillment option
    /// `fulfillment_option_id` is published at.
    ///
    /// `None` when the catalog holds no option of that id, and when the option it holds stores
    /// no such page — so only an address this service actually published answers with a page,
    /// whichever arm of the union published it.
    ///
    /// A READ of the catalog: the page restates the stored record, so opening it changes
    /// nothing a later caller sees.
    pub fn saas_fulfillment_page(
        &self,
        fulfillment_option_id: &str,
        page: SaasPage,
    ) -> Option<String> {
        let (product, record) = self.products.values().find_map(|product| {
            product
                .fulfillment_options
                .iter()
                .find(|record| record.id() == fulfillment_option_id)
                .map(|record| (product, record))
        })?;
        // Served because the RECORD stores this very address for that page: the stored path is
        // read back and compared with the path this address spells, so an option whose record
        // names no such page — or names it somewhere this emulator does not serve — is served
        // nothing here.
        if record.stored_page(page)? != saas_page_path(fulfillment_option_id, page) {
            return None;
        }
        Some(saas_page(product, record, page))
    }
}

/// The `quickLaunch` a fulfillment option states, and `None` for an arm of the union that
/// models none.
///
/// Two arms model it: `SaasFulfillmentOption$quickLaunch` (`@required`) and
/// `ApiFulfillmentOption$quickLaunch` (optional)
/// (`smithy_query(query="shape",shape="SaasFulfillmentOption,ApiFulfillmentOption")`).
fn quick_launch(option: &FulfillmentOption) -> Option<&str> {
    match option {
        FulfillmentOption::saasFulfillmentOption(saas) => Some(&saas.quick_launch),
        FulfillmentOption::apiFulfillmentOption(api) => api.quick_launch.as_deref(),
        _ => None,
    }
}

/// The `usageInstructions` a fulfillment option that publishes a buyer-facing page states, and
/// `None` for a record that states none.
fn usage_instructions(option: &FulfillmentOption) -> Option<&str> {
    match option {
        FulfillmentOption::saasFulfillmentOption(saas) => saas.usage_instructions.as_deref(),
        FulfillmentOption::apiFulfillmentOption(api) => api.usage_instructions.as_deref(),
        _ => None,
    }
}

/// The page a fetch of one of an option's published addresses renders: the product the option
/// fulfils and the option itself, as the catalog holds them right now.
///
/// Every value comes from the stored record, so the page a buyer opens cannot disagree with
/// what `ListFulfillmentOptions` reports about the same option. Each value is written through
/// the escaping of the `html-escape` crate, so no stored string can open or close an element
/// of the document it is written into.
fn saas_page(product: &Product, record: &FulfillmentOptionRecord, page: SaasPage) -> String {
    let option = &record.default;
    let name = &product.text.text(DEFAULT_LOCALE).name;
    let display_name = fulfillment_option_display_name(record.option_type());
    // A row per fact the record states, and none for a fact the arm of the union models no
    // member for.
    let quick_launch = quick_launch(option)
        .map(|status| format!("<dt>Quick launch</dt><dd>{}</dd>\n", escaped(status)))
        .unwrap_or_default();
    let instructions = usage_instructions(option)
        .map(|instructions| format!("<p>{}</p>\n", escaped(instructions)))
        .unwrap_or_default();
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <title>{title}</title>\n</head>\n<body>\n<h1>{heading}</h1>\n<h2>{name}</h2>\n\
         <dl>\n<dt>Product</dt><dd>{product_id}</dd>\n\
         <dt>Fulfillment option</dt><dd>{option_id}</dd>\n\
         <dt>Fulfilled as</dt><dd>{display_name_row}</dd>\n\
         {quick_launch}</dl>\n{instructions}</body>\n</html>\n",
        title = escaped(&format!("{name} \u{2014} {display_name}")),
        heading = page.heading(),
        name = escaped(name),
        product_id = escaped(&product.product_id),
        option_id = escaped(record.id()),
        display_name_row = escaped(&display_name),
    )
}

/// The page a fetch of an address of this shape that names no published page renders: a
/// fulfillment option this catalog does not hold, or one whose record names no such page.
pub fn saas_page_not_found_page() -> String {
    "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
     <title>AWS Marketplace fulfillment</title>\n</head>\n<body>\n\
     <h1>No such fulfillment page</h1>\n</body>\n</html>\n"
        .to_string()
}

/// `value` as text inside an HTML element, through the `html-escape` crate's own escaping.
///
/// Shared with the catalog's other served pages ([`super::catalog_pages`]), so every
/// document this service writes escapes its stored values the same way.
pub(super) fn escaped(value: &str) -> String {
    ::html_escape::encode_safe(value).into_owned()
}
