// SPDX-License-Identifier: CC0-1.0

//! The product resource: the record the product handlers share, the forms of the
//! identifiers the service mints for it, the rules its `apiSelectionConfiguration`
//! must satisfy, and the shapes a response reports it in.
//!
//! A product is the primary resource of API Portal: it groups Managed APIs with their
//! API pages and product pages so a portal can publish them together. `CreateProduct`
//! writes one record here, `GetProduct`/`ListProducts` read it, `UpdateProduct` merges
//! into it and `DeleteProduct` removes it, so every one of those answers is computed
//! from this one record.

use std::collections::HashMap;
use std::collections::{BTreeMap, BTreeSet};

use super::pages::{ProductApiPage, ProductPage};
use super::sharing_policy::SharingPolicy;
use crate::ops::types::{
    ApiSelectionConfiguration, DisplayOrder, ProductSummary, RuleFilter, Section,
};

/// `ACTIVE` — the product's member APIs match its `apiSelectionConfiguration`.
///
/// From `smithy_query(query="shape", shape="ProductStatus")`:
/// `ACTIVE | IN_PROGRESS | FAILED`, documented as "ACTIVE - membership matches. The
/// only status a CUSTOM product reports."
pub const PRODUCT_STATUS_ACTIVE: &str = "ACTIVE";

/// `IN_PROGRESS` — "ruleFilters changed and membership is still being evaluated",
/// per the same `ProductStatus` documentation.
pub const PRODUCT_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";

/// `CUSTOM` — "you associate APIs yourself", from
/// `smithy_query(query="shape", shape="ApiSelectionConfiguration")`. The mode a
/// product takes when a create supplies no `apiSelectionConfiguration`: it is the only
/// mode that needs no `ruleFilters`, and every product has a mode because the
/// documentation says the mode "can't be changed after the product is created".
pub const API_SELECTION_MODE_CUSTOM: &str = "CUSTOM";

/// `RULE_BASED` — "the APIs that match `ruleFilters` are selected", from the same
/// `ApiSelectionConfiguration` documentation.
pub const API_SELECTION_MODE_RULE_BASED: &str = "RULE_BASED";

/// How long after a create or update that sets `ruleFilters` the rule evaluation the
/// clock owes falls due, i.e. how long a `RULE_BASED` product stays `IN_PROGRESS`.
///
/// `ProductStatus` gives a product the non-terminal `IN_PROGRESS` status for exactly
/// this window ("ruleFilters changed and membership is still being evaluated"), so a
/// caller polling straight after the call must be able to observe it. No AWS document
/// fixes the span, so this is a CHOSEN value; it is never zero.
pub const RULE_EVALUATION_MILLIS: i64 = 3_000;

/// The page size `ListProducts` uses when the request supplies no `maxResults`, and
/// the ceiling it clamps a supplied one to.
///
/// A listing is always bounded: the model bounds `maxResults` to 1..100
/// (`smithy_query(query="operation", operation="ListProducts")`), so an absent one
/// pages at that same maximum and hands back a `nextToken` rather than collecting the
/// whole store into one response.
pub const DEFAULT_MAX_RESULTS: usize = 100;

/// The most products this emulator's store will hold.
///
/// A bound on the store rather than an AWS-published quota: nothing else limits how
/// many products a caller can create, and an in-memory store on a developer's machine
/// must not grow without one. Beyond this `CreateProduct` answers the
/// `LimitExceededException` it models.
pub const MAX_PRODUCTS: usize = 200;

/// `SELF` — "your own" products, from
/// `smithy_query(query="doc", shape="ListProductsRequest", member="resourceOwner")`.
pub const RESOURCE_OWNER_SELF: &str = "SELF";

/// `OTHER_ACCOUNTS` — "products shared with you", from the same documentation.
pub const RESOURCE_OWNER_OTHER_ACCOUNTS: &str = "OTHER_ACCOUNTS";

/// `ALL` — both, and the default "or `SELF` when `managedApiId` is supplied".
pub const RESOURCE_OWNER_ALL: &str = "ALL";

/// Whether `account_id` is the one account whose resources this emulator holds.
///
/// The emulator presents exactly one account — `engine::emulator_account_id()` — so a
/// request naming any other account names an account it holds no products for.
pub fn is_emulator_account(account_id: &str) -> bool {
    account_id == ::engine::emulator_account_id()
}

/// The `ResourceNotFoundException` message for a product the store does not hold.
///
/// The whole sentence is fixed text, in the same form as the other resources of this
/// control plane ([`super::PRODUCT_PAGE_NOT_FOUND_MESSAGE`] and its siblings): the
/// resource's name, then `not found`. The shape's own documentation ("The requested
/// resource does not exist, or you do not have access to it.") describes the error CLASS
/// and is not the wire message, and the id the request named is part of the request
/// rather than of the sentence.
pub const PRODUCT_NOT_FOUND_MESSAGE: &str = "Product not found";

/// The `BadRequestException` message for `ruleFilters` supplied in the mode that takes
/// none.
///
/// `ruleFilters` is "Required for RULE_BASED, rejected for CUSTOM"
/// (`smithy_query(query="doc", shape="ApiSelectionConfiguration", member="ruleFilters")`),
/// and this control plane states that half of the rule as ONE fixed sentence naming the
/// member and the mode the member belongs to. The whole message is fixed text: no member
/// path wrapped around it, nothing of the request echoed into it, and no closing period —
/// a client matching the sentence has to see exactly it.
pub const RULE_FILTERS_ONLY_RULE_BASED_MESSAGE: &str =
    "ruleFilters is only allowed when apiSelectionMode is RULE_BASED";

/// The same sentence for the other half of that one rule: the mode that REQUIRES
/// `ruleFilters` was named and none were supplied. Fixed text for the same reason.
pub const RULE_FILTERS_REQUIRED_MESSAGE: &str =
    "ruleFilters is required when apiSelectionMode is RULE_BASED";

/// The `BadRequestException` message for an update that names a different
/// `apiSelectionMode`.
///
/// "The selection mode can't be changed after the product is created"
/// (`smithy_query(query="doc", shape="ApiSelectionConfiguration")`), and the refusal
/// states that rule and nothing else: the product the request named and the mode it was
/// created with are both already known to the caller, so neither is part of the sentence
/// — which is what keeps one message for every product rather than one per request.
pub const API_SELECTION_MODE_IMMUTABLE_MESSAGE: &str =
    "apiSelectionMode cannot be changed after the product is created";

/// The `productId` for the `sequence`-th product this store minted.
///
/// `ProductId` is `@length(min: 10, max: 30)` with pattern `^[a-z0-9]+$`
/// (`smithy_query(query="shape", shape="ProductId")`), which this form satisfies: one
/// lowercase letter and nine lowercase hex digits, ten characters in all. It is drawn
/// from a monotonic counter, so an id is unique for the life of the store and no
/// later create reuses a deleted product's id.
pub fn product_id(sequence: u64) -> String {
    format!("p{sequence:09x}")
}

/// The `productArn` of `product_id` in `region`.
///
/// `ProductArn`'s pattern is
/// `^arn:aws[a-z\-]*:apiportal:[a-z0-9\-]+:[0-9]{12}:products/[a-z0-9]{10,30}$`
/// (`smithy_query(query="shape", shape="ProductArn")`), so the resource portion is
/// `products/<productId>`; the partition and account segments come from the emulator's
/// own ARN builder.
pub fn product_arn(region: &str, product_id: &str) -> String {
    ::engine::emulator_arn("apiportal", region, &format!("products/{product_id}"))
}

/// The `productId` a `ProductArn` names, or `None` when `arn` is not an API Portal ARN
/// of this account naming a product.
///
/// The inverse of [`product_arn`] and the ONE reading of a product ARN: every operation
/// addressed by ARN rather than by id — the tagging surface's reader and its writes —
/// resolves the same values through it, so a read and a write of one product's tags
/// cannot disagree about which product an ARN names. A resource portion carrying a
/// further `/` names a page of the product rather than the product itself.
pub fn parse_product_arn(arn: &str) -> Option<&str> {
    let product_id = super::parse_apiportal_resource(arn)?.strip_prefix("products/")?;
    (!product_id.contains('/')).then_some(product_id)
}

/// Whether two `ruleFilters` lists select the same Managed APIs.
///
/// `RuleFilter` carries no equality impl, and a list is "replaced as a whole on update,
/// not merged", so an update is a CHANGE only when the replacement differs — which is
/// what decides whether the product owes another evaluation.
fn rule_filters_match(left: Option<&Vec<RuleFilter>>, right: Option<&Vec<RuleFilter>>) -> bool {
    let key = |filters: Option<&Vec<RuleFilter>>| -> Vec<(String, Vec<String>)> {
        filters
            .map(|filters| {
                filters
                    .iter()
                    .map(|filter| (filter.key.clone(), filter.values.clone()))
                    .collect()
            })
            .unwrap_or_default()
    };
    key(left) == key(right)
}

/// Refuse an `apiSelectionConfiguration` this service's own documented rule rejects;
/// `Ok(())` when it is one the service accepts.
///
/// The rule is the model's own, from
/// `smithy_query(query="doc", shape="ApiSelectionConfiguration", member="ruleFilters")`:
/// "Required for RULE_BASED, rejected for CUSTOM." Each half is stated as the one fixed
/// sentence this control plane publishes for it ([`RULE_FILTERS_REQUIRED_MESSAGE`] and
/// [`RULE_FILTERS_ONLY_RULE_BASED_MESSAGE`]).
///
/// `apiSelectionMode` itself is NOT judged here: it is a modelled enum, so a value
/// outside its set is a constraint the validating walk ahead of every handler already
/// refuses, in AWS's own constraint envelope. Restating it would be a second spelling of
/// one rule, which is how two refusals of the same request come to read differently.
pub fn validate_api_selection_configuration(
    configuration: &ApiSelectionConfiguration,
) -> Result<(), String> {
    let mode = configuration.api_selection_mode.as_str();
    let has_rule_filters = configuration
        .rule_filters
        .as_ref()
        .is_some_and(|filters| !filters.is_empty());
    if mode == API_SELECTION_MODE_RULE_BASED && !has_rule_filters {
        return Err(RULE_FILTERS_REQUIRED_MESSAGE.to_string());
    }
    if mode != API_SELECTION_MODE_RULE_BASED && has_rule_filters {
        return Err(RULE_FILTERS_ONLY_RULE_BASED_MESSAGE.to_string());
    }
    Ok(())
}

/// `display_order` as a response reports it: the collection members a `DisplayOrder`
/// carries are reported, as the empty list when nothing is ordered — including the one
/// every `Section` of its `contents` carries.
///
/// `DisplayOrder.productPageArns`, `DisplayOrder.contents` and
/// `Section.productApiPageArns` all admit `@length(min: 0)`
/// (`smithy_query(query="shape", shape="DisplayOrder,Section")`), so "nothing ordered"
/// is the value `[]`, a member that is PRESENT and empty — not an absent one. A client
/// walking the navigation order reads a list either way.
fn reported_display_order(display_order: DisplayOrder) -> DisplayOrder {
    DisplayOrder {
        overview_page_arn: display_order.overview_page_arn,
        product_page_arns: Some(display_order.product_page_arns.unwrap_or_default()),
        contents: Some(
            display_order
                .contents
                .unwrap_or_default()
                .into_iter()
                .map(reported_section)
                .collect(),
        ),
    }
}

/// One section as a response reports it: the API pages it groups, as the empty list for
/// a section that groups none. See [`reported_display_order`] for the rule.
fn reported_section(section: Section) -> Section {
    Section {
        section_name: section.section_name,
        product_api_page_arns: Some(section.product_api_page_arns.unwrap_or_default()),
    }
}

/// One product, as the store holds it.
#[derive(Debug, Clone)]
pub struct Product {
    pub product_id: String,
    pub product_arn: String,
    pub display_name: String,
    /// `ProductDescription`. Absent until a create or update supplies one; the
    /// `GetProduct` and `ProductSummary` shapes make `description` required, so a read
    /// reports the empty string for a product that has none.
    pub description: Option<String>,
    /// `DisplayOrder`. Absent until an update supplies one — `CreateProduct` models no
    /// `displayOrder` input, so a new product has no page order yet.
    pub display_order: Option<DisplayOrder>,
    /// How this product's Managed APIs are selected. Always present: the mode "can't be
    /// changed after the product is created", so every product has one from the create
    /// onward — [`API_SELECTION_MODE_CUSTOM`] when the create supplied none.
    pub api_selection_configuration: ApiSelectionConfiguration,
    /// A `ProductStatus`; see [`PRODUCT_STATUS_ACTIVE`] / [`PRODUCT_STATUS_IN_PROGRESS`].
    pub status: String,
    /// A `ProductFailureReason`, "present only when `status` is `FAILED`". No path in
    /// this slice fails an evaluation, so it stays `None`.
    pub failure_reason: Option<String>,
    pub updated_at_millis: i64,
    /// When the `IN_PROGRESS` -> `ACTIVE` transition falls due. Stored, never slept on:
    /// [`Product::settle`] materialises it on the next call at or after this instant.
    pub evaluation_due_millis: i64,
    pub tags: BTreeMap<String, String>,
    /// The pages this product publishes, keyed by `productPageId`. A page lives in the
    /// product that owns it: its id and ARN are scoped to that product, and deleting
    /// the product takes its pages with it.
    pub pages: BTreeMap<String, ProductPage>,
    /// The product API pages this product holds, by `productApiPageId` — what
    /// `ListProductApiPages` reports and what a `displayOrder` section's
    /// `productApiPageArns` entry is resolved against. A page lives in the product that
    /// owns it, for the same reason a product page does: its id and ARN are scoped to
    /// that product, and deleting the product takes its API pages with it.
    ///
    /// `CreateProductApiPage` is the only operation that mints one, and it mints it
    /// under the product the Managed API it documents is associated with.
    pub api_pages: BTreeMap<String, ProductApiPage>,
    /// The sharing policy this product carries, the sub-resource addressed under it at
    /// `/products/{productId}/sharingpolicy`.
    ///
    /// `None` until a put creates one, and `None` again once a delete removes it: the
    /// policy is a sub-resource of the product, so a product that was never shared holds
    /// none and removing the product removes its policy with it.
    pub sharing_policy: Option<SharingPolicy>,
    /// The Managed APIs that are members of this product, as the store holds them.
    ///
    /// Membership is what `ListProducts`' `managedApiId` filter selects on. The
    /// emulator holds no Managed API records yet — every operation that would create or
    /// associate one is still scaffolded — so an evaluation over "the account's Managed
    /// APIs" selects none and this set is empty.
    pub member_managed_api_ids: BTreeSet<String>,
}

impl Product {
    /// A product as `CreateProduct` mints it: `ACTIVE` when its APIs are selected by
    /// hand, and `IN_PROGRESS` until the rule evaluation its `ruleFilters` owe falls
    /// due.
    pub fn new(
        product_id: String,
        product_arn: String,
        display_name: String,
        description: Option<String>,
        api_selection_configuration: ApiSelectionConfiguration,
        tags: BTreeMap<String, String>,
        now_millis: i64,
    ) -> Self {
        let mut product = Self {
            product_id,
            product_arn,
            display_name,
            description,
            display_order: None,
            api_selection_configuration,
            status: PRODUCT_STATUS_ACTIVE.to_string(),
            failure_reason: None,
            updated_at_millis: now_millis,
            evaluation_due_millis: now_millis,
            tags,
            pages: BTreeMap::new(),
            sharing_policy: None,
            api_pages: BTreeMap::new(),
            member_managed_api_ids: BTreeSet::new(),
        };
        if product.is_rule_based() {
            product.start_rule_evaluation(now_millis);
        }
        product
    }

    /// Whether this product's membership comes from `ruleFilters`.
    pub fn is_rule_based(&self) -> bool {
        self.api_selection_configuration.api_selection_mode == API_SELECTION_MODE_RULE_BASED
    }

    /// Owe another membership evaluation: the product reports `IN_PROGRESS` until it
    /// falls due, which is when its members are re-selected.
    fn start_rule_evaluation(&mut self, now_millis: i64) {
        self.status = PRODUCT_STATUS_IN_PROGRESS.to_string();
        self.failure_reason = None;
        self.evaluation_due_millis = now_millis + RULE_EVALUATION_MILLIS;
        // Membership is selected afresh from the account's Managed APIs, of which the
        // store holds none, so the evaluation selects nothing.
        self.member_managed_api_ids.clear();
    }

    /// Materialise the transition the clock has already made due at `now_millis`.
    ///
    /// A product whose evaluation came due is `ACTIVE` from that instant onward whether
    /// or not anybody called, so its `updatedAt` is the instant the transition fell due.
    /// An API page of this product whose content generation came due is `AVAILABLE` from
    /// that instant for the same reason, so the two are materialised together.
    pub fn settle(&mut self, now_millis: i64) {
        if self.status == PRODUCT_STATUS_IN_PROGRESS && self.evaluation_due_millis <= now_millis {
            self.status = PRODUCT_STATUS_ACTIVE.to_string();
            self.updated_at_millis = self.evaluation_due_millis;
        }
        for page in self.api_pages.values_mut() {
            page.settle(now_millis);
        }
    }

    /// Apply the members an `UpdateProduct` request supplied, leaving every absent one
    /// at its stored value, and bump `updatedAt`.
    ///
    /// A replacement `apiSelectionConfiguration` whose `ruleFilters` differ owes another
    /// evaluation, which is what puts the product back to `IN_PROGRESS`.
    pub fn apply_update(
        &mut self,
        display_name: Option<String>,
        description: Option<String>,
        display_order: Option<DisplayOrder>,
        api_selection_configuration: Option<ApiSelectionConfiguration>,
        now_millis: i64,
    ) {
        if let Some(display_name) = display_name {
            self.display_name = display_name;
        }
        if let Some(description) = description {
            self.description = Some(description);
        }
        if let Some(display_order) = display_order {
            self.display_order = Some(display_order);
        }
        self.updated_at_millis = now_millis;
        let Some(replacement) = api_selection_configuration else {
            return;
        };
        let changed = !rule_filters_match(
            replacement.rule_filters.as_ref(),
            self.api_selection_configuration.rule_filters.as_ref(),
        );
        self.api_selection_configuration = replacement;
        if changed && self.is_rule_based() {
            self.start_rule_evaluation(now_millis);
        }
    }

    /// Whether `managed_api_id` is one of this product's member Managed APIs — what
    /// `ListProducts`' `managedApiId` filter selects on.
    pub fn has_member_managed_api(&self, managed_api_id: &str) -> bool {
        self.member_managed_api_ids.contains(managed_api_id)
    }

    /// `updatedAt`, in the modelled timestamp shape.
    pub fn updated_at(&self) -> ::aws_smithy_types::DateTime {
        ::aws_smithy_types::DateTime::from_millis(self.updated_at_millis)
    }

    /// `tags` as a response reports them ([`super::reported_tags`]): the tag set this
    /// product carries, the empty map included.
    pub fn tags(&self) -> Option<HashMap<String, String>> {
        super::reported_tags(&self.tags)
    }

    /// `description` as a shape that requires it reports it: the empty string for a
    /// product that has none, which `ProductDescription`'s `@length(min: 0)` admits.
    pub fn description_or_empty(&self) -> String {
        self.description.clone().unwrap_or_default()
    }

    /// `displayOrder` as a shape that requires it reports it: the order this product
    /// holds, or one that orders nothing for a product that has none.
    pub fn display_order_or_empty(&self) -> DisplayOrder {
        reported_display_order(self.display_order.clone().unwrap_or_default())
    }

    /// `displayOrder` as a shape that makes it optional reports it: the order this
    /// product holds, and no member at all until a write gives it one.
    pub fn display_order_reported(&self) -> Option<DisplayOrder> {
        self.display_order.clone().map(reported_display_order)
    }

    /// Whether `page_id` names a product API page this product holds.
    pub fn holds_product_api_page(&self, page_id: &str) -> bool {
        self.api_pages.contains_key(page_id)
    }

    /// Persist a newly minted page of this product.
    pub fn insert_page(&mut self, page: ProductPage) {
        self.pages.insert(page.product_page_id.clone(), page);
    }

    /// Persist a newly minted API page of this product, which owns it exactly as it owns
    /// a product page: the id and the ARN are scoped to this product.
    pub fn insert_api_page(&mut self, page: ProductApiPage) {
        self.api_pages
            .insert(page.product_api_page_id.clone(), page);
    }

    /// Remove one of this product's pages, and with it every navigation entry that
    /// pointed at it. Answers the page that was removed, or `None` when the product
    /// holds no such page.
    ///
    /// A `displayOrder` entry is a REFERENCE to a page resource: once the page is gone
    /// there is nothing to dereference, so the order no longer carries it.
    pub fn remove_page(&mut self, page_id: &str) -> Option<ProductPage> {
        let page = self.pages.remove(page_id)?;
        if let Some(display_order) = self.display_order.as_mut() {
            if display_order.overview_page_arn.as_deref() == Some(page.product_page_arn.as_str()) {
                display_order.overview_page_arn = None;
            }
            if let Some(page_arns) = display_order.product_page_arns.as_mut() {
                page_arns.retain(|arn| arn != &page.product_page_arn);
            }
        }
        Some(page)
    }

    /// Remove one of this product's API pages, and with it every navigation entry that
    /// pointed at it. Answers the page that was removed, or `None` when the product holds
    /// no such page.
    ///
    /// A `displayOrder` section's entry is a REFERENCE to an API page: once the page is
    /// gone there is nothing to dereference, so the order no longer carries it — the same
    /// rule [`Self::remove_page`] applies to the other page collection.
    pub fn remove_api_page(&mut self, page_id: &str) -> Option<ProductApiPage> {
        let page = self.api_pages.remove(page_id)?;
        if let Some(display_order) = self.display_order.as_mut() {
            for section in display_order.contents.iter_mut().flatten() {
                if let Some(page_arns) = section.product_api_page_arns.as_mut() {
                    page_arns.retain(|arn| arn != &page.product_api_page_arn);
                }
            }
        }
        Some(page)
    }

    /// `apiSelectionConfiguration`, as a response reports it.
    pub fn api_selection_configuration(&self) -> Option<ApiSelectionConfiguration> {
        Some(self.api_selection_configuration.clone())
    }

    /// This product as one `ListProducts` item.
    pub fn summary(&self) -> ProductSummary {
        ProductSummary {
            product_id: self.product_id.clone(),
            product_arn: self.product_arn.clone(),
            display_name: self.display_name.clone(),
            description: self.description_or_empty(),
            updated_at: self.updated_at(),
            api_selection_configuration: self.api_selection_configuration(),
            status: Some(self.status.clone()),
            failure_reason: self.failure_reason.clone(),
        }
    }
}
