// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-apiportal-apiportalcontrolservice service.
//!
//! One store per emulator, reached by every handler through [`service_state`]. The
//! store holds this service's control plane; the product resource — the primary
//! resource of API Portal — lives in [`products`], which also owns the rules the
//! product handlers share (its id and ARN forms, its API-selection validation and the
//! shape every response reports it in). The pages a product publishes, and the parsing
//! a page reference in its navigation order goes through, live in [`pages`]; the sharing
//! policy a product may carry, and the reading a policy document goes through, live in
//! [`sharing_policy`]. [`tagging`] owns the rule the ARN-addressed tagging operations
//! share: which resource an ARN names, and how a tag set is reported. The account's
//! discovery configuration — the singleton the discovery operations read and write —
//! lives in [`discovery`]; the APIs discovery finds for the sources it names — read from
//! the front-door plane that owns each resource serving one — live in [`api_inventory`],
//! and the Managed APIs a promotion makes of them — the resource an API page documents —
//! live in [`managed_apis`].
//! The portal — the resource that publishes the documentation of
//! the products it includes — lives in [`portals`], which also owns the forms of its
//! identifiers, the domains the service assigns it and the resolution an included-product
//! reference goes through; the preview of a portal's content — the address this emulator
//! publishes for it and the page served there — lives in [`portal_preview`].

mod api_inventory;
mod discovery;
mod managed_apis;
mod pages;
mod portal_preview;
mod portals;
mod products;
mod sharing_policy;
mod tagging;

pub use api_inventory::*;
pub use discovery::*;
pub use managed_apis::*;
pub use pages::*;
pub use portal_preview::*;
pub use portals::*;
pub use products::*;
pub use sharing_policy::*;
pub use tagging::*;

use std::collections::BTreeMap;

use crate::ops::types::{DisplayOrder, Section};

/// The region an ARN carries when the request's SigV4 credential scope names none the
/// modelled ARN patterns would accept.
const DEFAULT_REGION: &str = "us-east-1";

/// Wall-clock now, as milliseconds since the Unix epoch.
pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

/// The region this request was signed for, for the ARNs the service mints.
///
/// Read from the SigV4 credential scope — the only region a request carries — and
/// refused back to [`DEFAULT_REGION`] when it is not a region the modelled
/// `ProductArn` pattern (`[a-z0-9\-]+`) would accept, so a minted ARN always
/// satisfies its own pattern.
pub fn request_region(parts: &::http::request::Parts) -> String {
    match ::emulator_server::sigv4_credential_scope(&parts.headers) {
        Some(scope) if region_is_well_formed(&scope.region) => scope.region,
        _ => DEFAULT_REGION.to_string(),
    }
}

/// Whether `region` matches the region segment of the modelled ARN patterns.
fn region_is_well_formed(region: &str) -> bool {
    !region.is_empty()
        && region.split('-').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// The most tags one resource carries.
///
/// `Tags` is documented as "up to 50 tags per request, matching API Gateway's limit of
/// 50 tags per resource" (`smithy_query(query="shape", shape="Tags")`), so 50 is the
/// resource's limit as well as the request's.
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// Add or replace the tags a tagging request supplied, leaving every other tag the
/// resource carries in place; `Err` with the quota sentence when the resource would be
/// left carrying more tags than [`MAX_TAGS_PER_RESOURCE`].
///
/// `TagResource` "adds or updates tags on an API Portal resource"
/// (`smithy_query(query="doc", shape="TagResource")`), so a key the request names takes
/// the request's value and a key it does not name keeps the value the resource already
/// had.
pub fn merge_tags(
    tags: &mut BTreeMap<String, String>,
    supplied: std::collections::HashMap<String, String>,
) -> Result<(), String> {
    let mut merged = tags.clone();
    merged.extend(supplied);
    if merged.len() > MAX_TAGS_PER_RESOURCE {
        return Err(format!(
            "A service quota was exceeded: a resource can carry up to \
             {MAX_TAGS_PER_RESOURCE} tags. Reduce the number of resources and try again."
        ));
    }
    *tags = merged;
    Ok(())
}

/// A `nextToken` resuming after the resource id `id`.
///
/// The token encodes a POSITION, not a secret and not a capability: it names the
/// resource the previous page stopped on, which the caller already received. A caller
/// that forges or edits one can reach nothing it could not already list, and
/// [`decode_page_token`]'s caller refuses a token that names no resource it holds. It
/// is opaque in the sense the API contract needs: clients must not parse or construct
/// it, and its form is free to change.
pub fn encode_page_token(id: &str) -> String {
    ::hex::encode(id)
}

/// The resource id a `nextToken` resumes after, or `None` when the token was not
/// minted by [`encode_page_token`].
pub fn decode_page_token(token: &str) -> Option<String> {
    String::from_utf8(::hex::decode(token).ok()?).ok()
}

/// The `BadRequestException` message every paginated operation of this service refuses a
/// `nextToken` it never issued with.
///
/// `BadRequestException` is documented as "the message identifies the field or value that
/// failed validation" (`smithy_query(query="shape", shape="BadRequestException")`), and a
/// pagination token is opaque, so the only requirement the sentence can state is where a
/// valid one comes from. One sentence for every listing: the member is the same member,
/// so two listings must not word the same refusal differently.
pub const NEXT_TOKEN_NOT_ISSUED_MESSAGE: &str =
    "The value of nextToken is not valid: it is not a token this service issued.";

/// Per-service state for com-amazonaws-apiportal-apiportalcontrolservice. A handler reaches it through [`service_state`].
///
/// The store holds the resources of exactly one account — the emulator's single
/// `engine::emulator_account_id()` — so a resource id is a resource's complete
/// identity here: no record carries an owner discriminator, because there is no second
/// account whose resources could be reached. Growth is bounded by [`MAX_PRODUCTS`],
/// which `CreateProduct` enforces, and released by `DeleteProduct`; a product's own
/// pages are bounded by [`MAX_PAGES_PER_PRODUCT`], its API pages by
/// [`MAX_API_PAGES_PER_PRODUCT`] and its tags by [`MAX_TAGS_PER_RESOURCE`].
#[derive(Debug, Default)]
pub struct ComAmazonawsApiportalApiportalcontrolserviceState {
    /// Products, keyed by `productId`. A `BTreeMap` keeps one deterministic order for
    /// every caller, so `ListProducts` pages reproducibly and a `nextToken` naming the
    /// product a page stopped on resumes at exactly the next one.
    pub products: BTreeMap<String, Product>,
    /// Portals, keyed by `portalId`, for the same reason a `BTreeMap` holds the products:
    /// the ids this service mints are drawn from a monotonic counter and written at a
    /// fixed width ([`portal_id`]), so one deterministic key order IS the account's
    /// creation order, and a `nextToken` naming the portal a page stopped on resumes at
    /// exactly the next one.
    pub portals: BTreeMap<String, Portal>,
    /// Monotonic counter behind every `portalId` this service mints, so an id is unique
    /// for the life of the store and is never reused by a later create.
    pub next_portal_seq: u64,
    /// Monotonic counter behind every `productId` this service mints, so an id is
    /// unique for the life of the store and is never reused by a later create.
    pub next_product_seq: u64,
    /// Monotonic counter behind every `productPageId` this service mints, for the same
    /// reason. Product pages live in the [`Product`] record that owns them, so the
    /// counter — the one thing they share across products — lives here.
    pub next_product_page_seq: u64,
    /// Monotonic counter behind every `productApiPageId` this service mints, for the
    /// same reason and in the same place as the product page's.
    pub next_product_api_page_seq: u64,
    /// The account's Managed APIs, keyed by `managedApiId` — the account-level resource
    /// an API page documents, which a product associates to become one of its members
    /// ([`Product::member_managed_api_ids`]).
    pub managed_apis: BTreeMap<String, ManagedApi>,
    /// The account's discovery configuration, the singleton described in
    /// [`DiscoveryConfiguration`].
    ///
    /// `None` until a put creates it: the configuration is "account-level", nothing
    /// mints one implicitly, and a read of an account that never wrote one finds no
    /// resource to report.
    pub discovery_configuration: Option<DiscoveryConfiguration>,
}

impl ComAmazonawsApiportalApiportalcontrolserviceState {
    /// The next value of the product id counter. Unique for the life of the store.
    pub fn next_product_sequence(&mut self) -> u64 {
        self.next_product_seq += 1;
        self.next_product_seq
    }

    /// The next value of the product page id counter. Unique for the life of the store.
    pub fn next_product_page_sequence(&mut self) -> u64 {
        self.next_product_page_seq += 1;
        self.next_product_page_seq
    }

    /// The next value of the API page id counter. Unique for the life of the store.
    pub fn next_product_api_page_sequence(&mut self) -> u64 {
        self.next_product_api_page_seq += 1;
        self.next_product_api_page_seq
    }

    /// The next value of the portal id counter. Unique for the life of the store.
    pub fn next_portal_sequence(&mut self) -> u64 {
        self.next_portal_seq += 1;
        self.next_portal_seq
    }

    /// Persist a newly minted portal.
    pub fn insert_portal(&mut self, portal: Portal) {
        self.portals.insert(portal.portal_id.clone(), portal);
    }

    /// Remove a portal. Answers whether it was there to remove.
    pub fn remove_portal(&mut self, portal_id: &str) -> bool {
        self.portals.remove(portal_id).is_some()
    }

    /// The product `product_id` names, or the `ResourceNotFoundException` message that
    /// names the product as the missing resource.
    ///
    /// The ONE resolution of a `{productId}` path label: a product is the parent of
    /// every resource addressed under `/products/{productId}/...`, so the operations
    /// that address one resolve the parent through this and report the PARENT as
    /// missing when it is the resource that does not resolve.
    pub fn product(&self, product_id: &str) -> Result<&Product, &'static str> {
        self.products
            .get(product_id)
            .ok_or(PRODUCT_NOT_FOUND_MESSAGE)
    }

    /// The same resolution for an operation that writes the product it resolves.
    pub fn product_mut(&mut self, product_id: &str) -> Result<&mut Product, &'static str> {
        self.products
            .get_mut(product_id)
            .ok_or(PRODUCT_NOT_FOUND_MESSAGE)
    }

    /// The page `/products/{productId}/productpages/{productPageId}` names, or the
    /// message naming the FIRST resource of that path this store cannot resolve.
    ///
    /// A path names its resources in order — the parent product, then the page under it
    /// — and a refusal names the first one that does not resolve: `Product not found`
    /// when the product is gone (there is nothing left to look a page up in), and
    /// `ProductPage not found` only for a page missing under a product that does exist.
    /// A client branching on the refusal can then tell which resource it has to
    /// re-create.
    pub fn product_page(
        &self,
        product_id: &str,
        product_page_id: &str,
    ) -> Result<&ProductPage, &'static str> {
        self.product(product_id)?
            .pages
            .get(product_page_id)
            .ok_or(PRODUCT_PAGE_NOT_FOUND_MESSAGE)
    }

    /// The same resolution for an operation that writes the page it resolves.
    pub fn product_page_mut(
        &mut self,
        product_id: &str,
        product_page_id: &str,
    ) -> Result<&mut ProductPage, &'static str> {
        self.product_mut(product_id)?
            .pages
            .get_mut(product_page_id)
            .ok_or(PRODUCT_PAGE_NOT_FOUND_MESSAGE)
    }

    /// The API page `/products/{productId}/apipages/{productApiPageId}` names, or the
    /// message naming the FIRST resource of that path this store cannot resolve — the
    /// same order [`Self::product_page`] reads the other page collection in.
    pub fn product_api_page(
        &self,
        product_id: &str,
        product_api_page_id: &str,
    ) -> Result<&ProductApiPage, &'static str> {
        self.product(product_id)?
            .api_pages
            .get(product_api_page_id)
            .ok_or(PRODUCT_API_PAGE_NOT_FOUND_MESSAGE)
    }

    /// The same resolution for an operation that writes the API page it resolves.
    pub fn product_api_page_mut(
        &mut self,
        product_id: &str,
        product_api_page_id: &str,
    ) -> Result<&mut ProductApiPage, &'static str> {
        self.product_mut(product_id)?
            .api_pages
            .get_mut(product_api_page_id)
            .ok_or(PRODUCT_API_PAGE_NOT_FOUND_MESSAGE)
    }

    /// Remove the API page that path names, answering the record that was removed, or the
    /// message naming the first resource of the path that does not resolve — the same
    /// order [`Self::product_api_page`] reads it in.
    pub fn remove_product_api_page(
        &mut self,
        product_id: &str,
        product_api_page_id: &str,
    ) -> Result<ProductApiPage, &'static str> {
        self.product_mut(product_id)?
            .remove_api_page(product_api_page_id)
            .ok_or(PRODUCT_API_PAGE_NOT_FOUND_MESSAGE)
    }

    /// The Managed API `managed_api_id` names AS A MEMBER of the product
    /// `product_id` names, or the message naming the first of the two this store cannot
    /// resolve.
    ///
    /// A page "documents a Managed API in a product", and that Managed API "must already
    /// be associated with the product" (`smithy_query(query="doc",
    /// shape="CreateProductApiPageRequest", member="managedApiId")`), so the resolution
    /// is scoped to the product's own membership: an id naming no Managed API of this
    /// account, and one naming a Managed API the product has not associated, both name
    /// nothing this product can document.
    pub fn associated_managed_api(
        &self,
        product_id: &str,
        managed_api_id: &str,
    ) -> Result<&ManagedApi, &'static str> {
        let product = self.product(product_id)?;
        if !product.has_member_managed_api(managed_api_id) {
            return Err(MANAGED_API_NOT_FOUND_MESSAGE);
        }
        self.managed_apis
            .get(managed_api_id)
            .ok_or(MANAGED_API_NOT_FOUND_MESSAGE)
    }

    /// Persist a Managed API of this account.
    pub fn insert_managed_api(&mut self, managed_api: ManagedApi) {
        self.managed_apis
            .insert(managed_api.managed_api_id.clone(), managed_api);
    }

    /// Remove the page that path names, answering the record that was removed, or the
    /// message naming the first resource of the path that does not resolve — the same
    /// order [`Self::product_page`] reads it in.
    pub fn remove_product_page(
        &mut self,
        product_id: &str,
        product_page_id: &str,
    ) -> Result<ProductPage, &'static str> {
        self.product_mut(product_id)?
            .remove_page(product_page_id)
            .ok_or(PRODUCT_PAGE_NOT_FOUND_MESSAGE)
    }

    /// Whether `arn` names a product API page this store holds.
    ///
    /// A navigation reference resolves only to a page of the product it names: the
    /// `productId` is part of the ARN, so an entry naming a page nothing ever created
    /// resolves to nothing.
    pub fn holds_product_api_page(&self, arn: &str) -> bool {
        parse_product_api_page_arn(arn).is_some_and(|(product_id, page_id)| {
            self.products
                .get(product_id)
                .is_some_and(|product| product.holds_product_api_page(page_id))
        })
    }

    /// Whether `arn` names a product page this store holds, resolved the same way.
    pub fn holds_product_page(&self, arn: &str) -> bool {
        parse_product_page_arn(arn).is_some_and(|(product_id, page_id)| {
            self.products
                .get(product_id)
                .is_some_and(|product| product.pages.contains_key(page_id))
        })
    }

    /// Whether every product page `display_order` points at is one this store holds.
    ///
    /// `overviewPageArn` and `productPageArns` are references to page resources, so an
    /// order naming a page the service does not hold names a page no client could
    /// fetch.
    pub fn holds_every_product_page_reference(&self, display_order: &DisplayOrder) -> bool {
        display_order
            .overview_page_arn
            .iter()
            .chain(display_order.product_page_arns.iter().flatten())
            .all(|arn| self.holds_product_page(arn))
    }

    /// `display_order` as the service persists it: every section keeps only the
    /// `productApiPageArns` entries that resolve to a product API page this store
    /// holds, and a section left with none keeps the member, holding nothing.
    ///
    /// A navigation entry is a REFERENCE to a page resource, so the service keeps only
    /// the references it can dereference; one that names no page is not part of the
    /// product's order. Dropping an entry never drops the MEMBER that listed it:
    /// `ProductApiPageArnList` admits `@length(min: 0)`, so a section that lists nothing
    /// holds the empty list.
    pub fn resolved_display_order(&self, display_order: DisplayOrder) -> DisplayOrder {
        let contents = display_order.contents.map(|contents| {
            contents
                .into_iter()
                .map(|section| Section {
                    section_name: section.section_name,
                    product_api_page_arns: section.product_api_page_arns.map(|arns| {
                        arns.into_iter()
                            .filter(|arn| self.holds_product_api_page(arn))
                            .collect()
                    }),
                })
                .collect()
        });
        DisplayOrder {
            contents,
            ..display_order
        }
    }

    /// Materialise every transition the clock has already made due at `now_millis`.
    ///
    /// The only write a reporting operation makes: a product whose rule evaluation
    /// came due is `ACTIVE` from that instant onward whether or not anybody called, so
    /// its `updatedAt` is the instant the transition fell due, not the instant it was
    /// observed. A started discovery source whose provisioning came due is `RUNNING`
    /// from that instant for the same reason, and a portal's preview build whose
    /// completion came due is ready from that instant.
    pub fn settle(&mut self, now_millis: i64) {
        for product in self.products.values_mut() {
            product.settle(now_millis);
        }
        for portal in self.portals.values_mut() {
            portal.settle(now_millis);
        }
        if let Some(configuration) = self.discovery_configuration.as_mut() {
            configuration.settle(now_millis);
        }
    }

    /// Persist a newly minted product.
    pub fn insert_product(&mut self, product: Product) {
        self.products.insert(product.product_id.clone(), product);
    }

    /// Remove a product. Answers whether it was there to remove.
    pub fn remove_product(&mut self, product_id: &str) -> bool {
        self.products.remove(product_id).is_some()
    }
}

/// Whether every `productApiPageArns` entry of `display_order` is a ProductApiPage ARN
/// at all.
///
/// A navigation entry is a REFERENCE to a page resource, so a value that is not an ARN
/// of that resource ([`is_well_formed_product_api_page_arn`]) names nothing the service
/// could ever dereference — it is a malformed value rather than a reference to a page
/// the product does not carry, which is what separates the two answers a write earns.
pub fn every_product_api_page_reference_is_well_formed(display_order: &DisplayOrder) -> bool {
    display_order
        .contents
        .iter()
        .flatten()
        .flat_map(|section| section.product_api_page_arns.iter().flatten())
        .all(|arn| is_well_formed_product_api_page_arn(arn))
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsApiportalApiportalcontrolserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsApiportalApiportalcontrolserviceState>)
}
