// SPDX-License-Identifier: CC0-1.0

//! The product page resource, the product API page resource, and the page references a
//! product's `displayOrder` carries.
//!
//! A product page is "free-form documentation" a product publishes
//! (`smithy_query(query="operation", operation="CreateProductPage")`), and an API page is
//! the documentation it publishes for one Managed API; a product's navigation order
//! points at both kinds by ARN. `CreateProductPage` writes one product-page record here,
//! `GetProductPage` reads it and `DeleteProductPage` removes it; `CreateProductApiPage`
//! writes one API-page record, `GetProductApiPage` reads it and `ListProductApiPages`
//! reports the set a product holds — and because a navigation entry is a REFERENCE to one
//! of these records, the same module owns the forms those ARNs take and the parsing a
//! reference has to go through to be resolved.

use std::collections::BTreeMap;
use std::collections::HashMap;

use super::managed_apis::ManagedApi;
use crate::ops::types::{
    ApiId, ApiPageDisplayContent, ApiPageDisplayContentResponse, DisplayContent,
    DisplayContentOverrides, ProductApiPageStatusException, ProductApiPageSummaryNoBody,
};

/// The most product pages one product holds.
///
/// Documented twice in the model: `CreateProductPage` says "A product can have up to 40
/// pages", and `ProductPageArnList` (`smithy_query(query="shape",
/// shape="ProductPageArnList")`) carries `@length(max: 40)` with the note that "a
/// product has at most ... (40) pages".
pub const MAX_PAGES_PER_PRODUCT: usize = 40;

/// The most API pages one product holds in this emulator's store.
///
/// A bound on the store rather than an AWS-published quota: the model states that for API
/// pages "no service-side limit exists today" (`smithy_query(query="shape",
/// shape="ProductApiPageArnList")`), so nothing else limits how many a caller can create,
/// and an in-memory store on a developer's machine must not grow without one. It is sized
/// to the most API pages one navigation section can reference — that list's own
/// `@length(max: 1000)` — so no page this store accepts is one a product's navigation
/// could not carry. Beyond it `CreateProductApiPage` answers the
/// `LimitExceededException` it models.
pub const MAX_API_PAGES_PER_PRODUCT: usize = 1_000;

/// `IN_PROGRESS` — the page's content "is generated asynchronously"
/// (`smithy_query(query="operation", operation="CreateProductApiPage")`), so a page is in
/// this status "while it is generated" (`smithy_query(query="shape", shape="Status")`).
pub const PAGE_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";

/// `AVAILABLE` — the status the same documentation gives a page whose content has been
/// generated.
pub const PAGE_STATUS_AVAILABLE: &str = "AVAILABLE";

/// `ENABLED` / `DISABLED` — a `TryItState`, "whether readers can call the API from the
/// page with Try-It" (`smithy_query(query="shape", shape="TryItState")`). `DISABLED` is
/// the value a create that names none takes: "Defaults to `DISABLED`".
pub const TRY_IT_STATE_ENABLED: &str = "ENABLED";
pub const TRY_IT_STATE_DISABLED: &str = "DISABLED";

/// How long after the create that starts it the page content the service generates falls
/// due, i.e. how long a new API page stays [`PAGE_STATUS_IN_PROGRESS`].
///
/// `CreateProductApiPage` reports a page in the non-terminal `IN_PROGRESS` status ("the
/// page content is generated asynchronously. Use `status` to track it"), so a caller
/// polling straight after the call must be able to observe it. No AWS document fixes the
/// span, so this is a CHOSEN value; it is never zero.
pub const PAGE_CONTENT_GENERATION_MILLIS: i64 = 3_000;

/// The `BadRequestException` message for a create that asks for Try-It on a page whose
/// API is not called over HTTPS.
///
/// `tryItState` is documented "to enable it, the page's API URL must use HTTPS on a domain
/// that supports Try-It" (`smithy_query(query="doc",
/// shape="CreateProductApiPageRequest", member="tryItState")`), and this control plane
/// states that requirement as ONE fixed sentence naming the member and what the page's URL
/// must be — the URL itself is part of the request or of the Managed API it came from
/// rather than of the sentence.
pub const TRY_IT_REQUIRES_HTTPS_MESSAGE: &str =
    "tryItState can only be ENABLED when the page's apiUrl uses HTTPS";

/// The most characters an `ApiPageBody` carries: `@length(min: 1, max: 32768)`
/// (`smithy_query(query="shape", shape="ApiPageBody")`), which generated content is held
/// to as well.
const API_PAGE_BODY_MAX: usize = 32_768;

/// The `ResourceNotFoundException` message for a product page the store does not hold.
///
/// The whole sentence is fixed text, in the same form as the other resources of this
/// control plane: the resource's name, then `not found`.
pub const PRODUCT_PAGE_NOT_FOUND_MESSAGE: &str = "ProductPage not found";

/// The same sentence for a product API page, the other page resource a product's
/// navigation order references.
pub const PRODUCT_API_PAGE_NOT_FOUND_MESSAGE: &str = "ProductApiPage not found";

/// The `productPageId` for the `sequence`-th product page this store minted.
///
/// `ProductPageId` is `@length(min: 10, max: 30)` with pattern `^[a-z0-9]+$`
/// (`smithy_query(query="shape", shape="ProductPageId")`), which this form satisfies:
/// two lowercase letters and eight lowercase hex digits, ten characters in all. It is
/// drawn from a monotonic counter, so an id is unique for the life of the store.
pub fn product_page_id(sequence: u64) -> String {
    format!("pg{sequence:08x}")
}

/// The `productApiPageId` for the `sequence`-th API page this store minted.
///
/// `ProductApiPageId` is `@length(min: 10, max: 30)` with pattern `^[a-z0-9]+$`
/// (`smithy_query(query="shape", shape="ProductApiPageId")`), which this form satisfies,
/// exactly as [`product_page_id`] satisfies the product page's: two lowercase letters and
/// eight lowercase hex digits, drawn from a monotonic counter, so an id is unique for the
/// life of the store.
pub fn product_api_page_id(sequence: u64) -> String {
    format!("ap{sequence:08x}")
}

/// The `productPageArn` of `product_page_id` under `product_id` in `region`.
///
/// `ProductPageArn`'s pattern is
/// `^arn:aws[a-z\-]*:apiportal:[a-z0-9\-]+:[0-9]{12}:products/[a-z0-9]{10,30}/productpages/[a-z0-9]{10,30}$`
/// (`smithy_query(query="shape", shape="ProductPageArn")`), so the resource portion is
/// `products/<productId>/productpages/<productPageId>`.
pub fn product_page_arn(region: &str, product_id: &str, product_page_id: &str) -> String {
    ::engine::emulator_arn(
        "apiportal",
        region,
        &format!("products/{product_id}/productpages/{product_page_id}"),
    )
}

/// The `(productId, pageId)` a `ProductPageArn` names, or `None` when `arn` is not of
/// that form.
pub fn parse_product_page_arn(arn: &str) -> Option<(&str, &str)> {
    parse_page_arn(arn, "productpages")
}

/// The `productApiPageArn` of `product_api_page_id` under `product_id` in `region`.
///
/// `ProductApiPageArn` differs from `ProductPageArn` in exactly one segment —
/// `apipages` rather than `productpages` (`smithy_query(query="shape",
/// shape="ProductApiPageArn")`) — so the resource portion is
/// `products/<productId>/apipages/<productApiPageId>`. The ONE form this service issues
/// an API page ARN in, which is also what [`is_well_formed_product_api_page_arn`] reads
/// an incoming reference against.
pub fn product_api_page_arn(region: &str, product_id: &str, product_api_page_id: &str) -> String {
    ::engine::emulator_arn(
        "apiportal",
        region,
        &format!("products/{product_id}/apipages/{product_api_page_id}"),
    )
}

/// The `(productId, pageId)` a `ProductApiPageArn` names, or `None` when `arn` is not
/// of that form.
pub fn parse_product_api_page_arn(arn: &str) -> Option<(&str, &str)> {
    parse_page_arn(arn, "apipages")
}

/// The `BadRequestException` message for a navigation entry that is not a
/// `ProductApiPageArn` at all.
///
/// The whole sentence is fixed text, in the same form as the `not found` sentences of
/// this control plane: the resource's name, then what is wrong with the value — the
/// offending ARN is part of the request rather than of the sentence.
pub const PRODUCT_API_PAGE_ARN_MALFORMED_MESSAGE: &str = "ProductApiPage ARN is malformed";

/// Whether `arn` is an ARN that names a product API page of this service at all.
///
/// A reference member is read against the ARN form the service ISSUES for that resource
/// — `arn:aws:apiportal:<region>:<account>:products/<productId>/apipages/<productApiPageId>`
/// as [`product_api_page_arn`] builds it, with ids of the `@length(min: 10, max: 30)`,
/// `^[a-z0-9]+$` form `ProductApiPageId` and `ProductId` declare
/// (`smithy_query(query="shape", shape="ProductApiPageId")`) — and not against the
/// member's `@pattern` alone, which admits ARNs of a partition, service or account no
/// resource of this emulator is issued in. An ARN outside that form names nothing this
/// service could ever hold, whereas one inside it that resolves to no stored page is a
/// reference the product simply does not carry.
pub fn is_well_formed_product_api_page_arn(arn: &str) -> bool {
    // The region is the one segment the minted form below cannot supply, since an ARN
    // names the region its resource lives in; everything else about the form — the
    // prefix, the partition, the service, the account and the resource portion — is
    // decided by comparing the whole value with the ARN this service would issue.
    let Some(region) = arn.split(':').nth(3) else {
        return false;
    };
    let Some((product_id, page_id)) = parse_product_api_page_arn(arn) else {
        return false;
    };
    super::region_is_well_formed(region)
        && is_well_formed_page_identifier(product_id)
        && is_well_formed_page_identifier(page_id)
        && arn == product_api_page_arn(region, product_id, page_id)
}

/// Whether `identifier` is of the form every identifier this control plane mints takes:
/// `@length(min: 10, max: 30)` over `^[a-z0-9]+$`, which `ProductId`, `ProductPageId`
/// and `ProductApiPageId` all declare.
fn is_well_formed_page_identifier(identifier: &str) -> bool {
    (10..=30).contains(&identifier.len())
        && identifier
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// The `(productId, pageId)` an `arn:...:products/<productId>/<collection>/<pageId>`
/// ARN names, or `None` when `arn` is not an apiportal ARN of that collection.
///
/// Only the structure both page ARN patterns share is checked here; the member-level
/// `@pattern` is enforced at the boundary, before a handler sees the request.
fn parse_page_arn<'a>(arn: &'a str, collection: &str) -> Option<(&'a str, &'a str)> {
    let resource = parse_apiportal_resource(arn)?;
    let (product_id, rest) = resource.strip_prefix("products/")?.split_once('/')?;
    let page_id = rest.strip_prefix(collection)?.strip_prefix('/')?;
    if product_id.is_empty() || page_id.is_empty() || page_id.contains('/') {
        return None;
    }
    Some((product_id, page_id))
}

/// The resource portion of an apiportal ARN of the account this emulator presents, or
/// `None` for any other ARN.
pub fn parse_apiportal_resource(arn: &str) -> Option<&str> {
    let (account, resource) = parse_apiportal_arn(arn)?;
    if !account.is_empty() && !super::is_emulator_account(account) {
        return None;
    }
    Some(resource)
}

/// The `(account, resource)` portions of an apiportal ARN of ANY account, or `None` when
/// `arn` is not an ARN of this service.
///
/// The ONE reading of an apiportal ARN's segments, which
/// [`parse_apiportal_resource`] narrows to the account this emulator presents. An
/// operation that is handed the ARN of a resource an OTHER account owns — a discovery
/// configuration an org admin names, say — needs that account segment to tell a
/// well-formed ARN naming a resource this store does not hold from a value that is no
/// ARN at all.
pub fn parse_apiportal_arn(arn: &str) -> Option<(&str, &str)> {
    let mut segments = arn.splitn(6, ':');
    let prefix = segments.next()?;
    let partition = segments.next()?;
    let service = segments.next()?;
    let _region = segments.next()?;
    let account = segments.next()?;
    let resource = segments.next()?;
    if prefix != "arn" || !partition.starts_with("aws") || service != "apiportal" {
        return None;
    }
    Some((account, resource))
}

/// One product page, as the store holds it.
#[derive(Debug, Clone)]
pub struct ProductPage {
    pub product_page_id: String,
    pub product_page_arn: String,
    /// `DisplayContent`: "the title and body of the page", both `@required`.
    pub title: String,
    pub body: String,
    pub updated_at_millis: i64,
    pub tags: BTreeMap<String, String>,
}

impl ProductPage {
    /// A page as `CreateProductPage` mints it.
    pub fn new(
        product_page_id: String,
        product_page_arn: String,
        display_content: DisplayContent,
        tags: BTreeMap<String, String>,
        now_millis: i64,
    ) -> Self {
        Self {
            product_page_id,
            product_page_arn,
            title: display_content.title,
            body: display_content.body,
            updated_at_millis: now_millis,
            tags,
        }
    }

    /// `displayContent`, as a response reports it.
    pub fn display_content(&self) -> DisplayContent {
        DisplayContent {
            title: self.title.clone(),
            body: self.body.clone(),
        }
    }

    /// Apply the content an `UpdateProductPage` request supplied, and bump `updatedAt`.
    ///
    /// `displayContent` is "the new title and body of the page. Omit it to keep the
    /// current content." (`smithy_query(query="doc", shape="UpdateProductPageRequest",
    /// member="displayContent")`), and both of its members are `@required`, so a request
    /// that carries it replaces the page's whole content and one that omits it leaves
    /// every stored member where it was. `updatedAt` is "when the resource was last
    /// updated", which is this call.
    pub fn apply_update(&mut self, display_content: Option<DisplayContent>, now_millis: i64) {
        if let Some(display_content) = display_content {
            self.title = display_content.title;
            self.body = display_content.body;
        }
        self.updated_at_millis = now_millis;
    }

    /// `updatedAt`, in the modelled timestamp shape.
    pub fn updated_at(&self) -> ::aws_smithy_types::DateTime {
        ::aws_smithy_types::DateTime::from_millis(self.updated_at_millis)
    }

    /// `tags` as a response reports them ([`super::reported_tags`]): the tag set this
    /// page carries, the empty map included.
    pub fn tags(&self) -> Option<HashMap<String, String>> {
        super::reported_tags(&self.tags)
    }
}

/// The content overrides a `CreateProductApiPage` request carries, or `None` when it
/// chose the content generated from the Managed API.
///
/// `ApiPageDisplayContent` is a union whose `none` alternative means "use the content
/// generated from the Managed API" and whose `overrides` alternative means "replace the
/// generated content with your own" (`smithy_query(query="shape",
/// shape="ApiPageDisplayContent")`); a request that omits the member entirely chose
/// nothing, which is the same default.
fn display_content_overrides(
    display_content: Option<&ApiPageDisplayContent>,
) -> Option<&DisplayContentOverrides> {
    match display_content {
        Some(ApiPageDisplayContent::Overrides(overrides)) => Some(overrides),
        Some(ApiPageDisplayContent::None(_)) | Option::None => Option::None,
    }
}

/// The invoke URL a page documenting `managed_api` shows: the one the request overrode,
/// or the URL read off the Managed API's own signature ([`ManagedApi::invoke_url`]).
///
/// Read by the create BEFORE the page is minted as well as by the page itself, because
/// whether Try-It may be enabled is decided by this URL.
pub fn page_api_url(
    managed_api: &ManagedApi,
    display_content: Option<&ApiPageDisplayContent>,
) -> String {
    display_content_overrides(display_content)
        .and_then(|overrides| overrides.api_url.clone())
        .unwrap_or_else(|| managed_api.invoke_url())
}

/// The Markdown body generated for a page documenting `managed_api`.
///
/// The page "documents a Managed API in a product" and its content "is generated"
/// (`smithy_query(query="operation", operation="CreateProductApiPage")`), so the
/// generated body is written from that Managed API's own signature: the request the API
/// answers, the URL it is invoked at and the resource that serves it. Held to
/// [`API_PAGE_BODY_MAX`], so generated content satisfies the member it is reported in.
fn generated_page_body(managed_api: &ManagedApi) -> String {
    let signature = &managed_api.api_signature;
    format!(
        "# {title}\n\n`{method} {url}`\n\nServed by `{resource_arn}`.\n",
        title = managed_api.generated_operation_name(),
        method = signature.method,
        url = managed_api.invoke_url(),
        resource_arn = signature.resource_arn,
    )
    .chars()
    .take(API_PAGE_BODY_MAX)
    .collect()
}

/// One product API page, as the store holds it.
///
/// An API page is the documentation a product publishes for one of its Managed APIs
/// (`smithy_query(query="operation", operation="CreateProductApiPage")`), so the record
/// holds what a read of it reports: the API the page documents, the operation name shown
/// as its title, the invoke URL Try-It calls, whether Try-It is enabled, and the status
/// of the content generated for it. The page BODY is not part of a listing — "the
/// results do not include page bodies" — so it belongs to the operations that report one.
#[derive(Debug, Clone)]
pub struct ProductApiPage {
    pub product_api_page_id: String,
    pub product_api_page_arn: String,
    /// The `managedApiId` of the Managed API this page documents, the record its `apiId`
    /// and its generated content are read from — so an update that asks for the generated
    /// content again reads the same Managed API the create did.
    pub managed_api_id: String,
    /// `apiId`: "the API the page documents", by the resource, method and path that
    /// identify it.
    pub api_id: ApiId,
    /// `operationName`, "the operation name shown as the page title"; absent on a page
    /// that carries none, which the member's optionality admits.
    pub operation_name: Option<String>,
    /// `apiUrl`, "the invoke URL shown on the page and used by Try-It".
    pub api_url: String,
    /// A `TryItState` — `ENABLED | DISABLED` (`smithy_query(query="shape",
    /// shape="TryItState")`) — "whether Try-It is enabled on the page".
    pub try_it_state: String,
    /// A `Status` — `AVAILABLE | IN_PROGRESS | FAILED` (`smithy_query(query="shape",
    /// shape="Status")`) — "the status of the page content".
    pub status: String,
    /// `statusException`, the "failure detail attached to a ProductApiPage's status":
    /// carried only by a page whose content generation failed.
    pub status_exception: Option<ProductApiPageStatusException>,
    /// The Markdown content this page publishes: the body the create overrode, or the
    /// body generated from the Managed API when it overrode none. Reported only once the
    /// content generation has fallen due, since the body is "absent while the page is
    /// `IN_PROGRESS`" (`smithy_query(query="shape",
    /// shape="ApiPageDisplayContentResponse", member="body")`).
    pub body: Option<String>,
    /// When the `IN_PROGRESS` -> `AVAILABLE` transition falls due. Stored, never slept
    /// on: [`ProductApiPage::settle`] materialises it on the next call at or after this
    /// instant.
    pub generation_due_millis: i64,
    pub updated_at_millis: i64,
    /// The tags this page carries: `CreateProductApiPage` supplies them and every read of
    /// the page reports them, so the page record keeps a tag set of its own.
    pub tags: BTreeMap<String, String>,
}

impl ProductApiPage {
    /// A page as `CreateProductApiPage` mints it, documenting `managed_api`.
    ///
    /// "The page's API identifier is taken from the Managed API rather than supplied by
    /// the caller" (`smithy_query(query="doc", shape="CreateProductApiPageRequest",
    /// member="managedApiId")`), so `apiId` and the content defaults are READ from that
    /// record; `displayContent` chooses between them and the caller's own — `none` to
    /// "use the content generated from the Managed API", `overrides` to "replace the
    /// generated content with your own" (`smithy_query(query="shape",
    /// shape="ApiPageDisplayContent")`), member by member, since every member of
    /// `DisplayContentOverrides` is optional. The content is "generated asynchronously",
    /// so the page starts `IN_PROGRESS` and owes the transition [`settle`] materialises.
    ///
    /// [`settle`]: ProductApiPage::settle
    pub fn new(
        product_api_page_id: String,
        product_api_page_arn: String,
        managed_api: &ManagedApi,
        display_content: Option<ApiPageDisplayContent>,
        try_it_state: Option<String>,
        tags: BTreeMap<String, String>,
        now_millis: i64,
    ) -> Self {
        let overrides = display_content_overrides(display_content.as_ref());
        Self {
            product_api_page_id,
            product_api_page_arn,
            managed_api_id: managed_api.managed_api_id.clone(),
            api_id: managed_api.api_id(),
            operation_name: overrides
                .and_then(|overrides| overrides.operation_name.clone())
                .or_else(|| Some(managed_api.generated_operation_name())),
            api_url: page_api_url(managed_api, display_content.as_ref()),
            // "Defaults to `DISABLED`."
            try_it_state: try_it_state.unwrap_or_else(|| TRY_IT_STATE_DISABLED.to_string()),
            status: PAGE_STATUS_IN_PROGRESS.to_string(),
            status_exception: None,
            body: Some(
                overrides
                    .and_then(|overrides| overrides.body.clone())
                    .unwrap_or_else(|| generated_page_body(managed_api)),
            ),
            generation_due_millis: now_millis + PAGE_CONTENT_GENERATION_MILLIS,
            updated_at_millis: now_millis,
            tags,
        }
    }

    /// Materialise the transition the clock has already made due at `now_millis`.
    ///
    /// A page whose content generation came due is `AVAILABLE` from that instant onward
    /// whether or not anybody called, so its `updatedAt` is the instant the transition
    /// fell due, not the instant it was observed.
    pub fn settle(&mut self, now_millis: i64) {
        if self.status == PAGE_STATUS_IN_PROGRESS && self.generation_due_millis <= now_millis {
            self.status = PAGE_STATUS_AVAILABLE.to_string();
            self.updated_at_millis = self.generation_due_millis;
        }
    }

    /// Apply the content an `UpdateProductApiPage` request supplied, and bump
    /// `updatedAt`.
    ///
    /// "Only the fields supplied in the request are changed"
    /// (`smithy_query(query="doc", shape="UpdateProductApiPage")`), and every member of
    /// `DisplayContentOverrides` is optional, so a `displayContent` that carries
    /// `overrides` replaces exactly the members it names; its `none` alternative asks for
    /// "the content generated from the Managed API" again, which puts back the title, the
    /// URL and the body read off `managed_api`. The page's `apiId` is not a field a
    /// caller supplies at all — it is taken from the Managed API — so no update changes
    /// it.
    pub fn apply_update(
        &mut self,
        managed_api: Option<&ManagedApi>,
        display_content: Option<ApiPageDisplayContent>,
        try_it_state: Option<String>,
        now_millis: i64,
    ) {
        match display_content {
            Some(ApiPageDisplayContent::Overrides(overrides)) => {
                if let Some(operation_name) = overrides.operation_name {
                    self.operation_name = Some(operation_name);
                }
                if let Some(api_url) = overrides.api_url {
                    self.api_url = api_url;
                }
                if let Some(body) = overrides.body {
                    self.body = Some(body);
                }
            }
            Some(ApiPageDisplayContent::None(_)) => {
                if let Some(managed_api) = managed_api {
                    self.operation_name = Some(managed_api.generated_operation_name());
                    self.api_url = managed_api.invoke_url();
                    self.body = Some(generated_page_body(managed_api));
                }
            }
            Option::None => {}
        }
        if let Some(try_it_state) = try_it_state {
            self.try_it_state = try_it_state;
        }
        self.updated_at_millis = now_millis;
    }

    /// Whether this page's API is called over HTTPS, which is what Try-It requires of it.
    pub fn uses_https(&self) -> bool {
        self.api_url.starts_with("https://")
    }

    /// `displayContent`, "the content shown on the page", as a read of this page reports
    /// it: the title, the invoke URL and the body — the body only once the content has
    /// been generated.
    pub fn display_content(&self) -> ApiPageDisplayContentResponse {
        ApiPageDisplayContentResponse {
            operation_name: self.operation_name.clone(),
            api_url: self.api_url.clone(),
            body: self.published_body(),
        }
    }

    /// The Markdown body a read reports, which is "absent while the page is
    /// `IN_PROGRESS`" — and absent for a page whose generation ended `FAILED`, which
    /// published no content at all.
    pub fn published_body(&self) -> Option<String> {
        if self.status == PAGE_STATUS_AVAILABLE {
            self.body.clone()
        } else {
            Option::None
        }
    }

    /// `tags` as a response reports them ([`super::reported_tags`]): the tag set this
    /// page carries, the empty map included.
    pub fn tags(&self) -> Option<HashMap<String, String>> {
        super::reported_tags(&self.tags)
    }

    /// This page as one `ListProductApiPages` item: every member of
    /// `ProductApiPageSummaryNoBody`, which is the page without its body.
    pub fn summary(&self) -> ProductApiPageSummaryNoBody {
        ProductApiPageSummaryNoBody {
            product_api_page_id: self.product_api_page_id.clone(),
            product_api_page_arn: self.product_api_page_arn.clone(),
            api_id: self.api_id.clone(),
            operation_name: self.operation_name.clone(),
            api_url: self.api_url.clone(),
            try_it_state: self.try_it_state.clone(),
            updated_at: self.updated_at(),
            status: self.status.clone(),
            status_exception: self.status_exception.clone(),
        }
    }

    /// `updatedAt`, in the modelled timestamp shape.
    pub fn updated_at(&self) -> ::aws_smithy_types::DateTime {
        ::aws_smithy_types::DateTime::from_millis(self.updated_at_millis)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minted page ARN parses back to the product and page it was minted for, and an
    /// ARN of the other page collection — or of another service — does not resolve as
    /// one.
    #[test]
    fn a_page_arn_parses_back_to_the_page_it_names() {
        let arn = product_page_arn("us-west-2", "p000000001", "pg00000001");
        assert_eq!(
            parse_product_page_arn(&arn),
            Some(("p000000001", "pg00000001")),
            "case {arn:?}: a minted ProductPageArn must parse back to its page"
        );
        assert_eq!(
            parse_product_api_page_arn(&arn),
            None,
            "case {arn:?}: a ProductPageArn is not a ProductApiPageArn"
        );

        for arn in [
            "arn:aws:apigateway:us-west-2:000000000000:products/p000000001/productpages/pg00000001",
            "arn:aws:apiportal:us-west-2:000000000000:products/p000000001",
            "arn:aws:apiportal:us-west-2:000000000000:products/p000000001/productpages/",
            "not-an-arn",
        ] {
            assert_eq!(
                parse_product_page_arn(arn),
                None,
                "case {arn:?}: expected no ProductPage reference, got one"
            );
        }
    }

    /// An API page reference is read against the ARN form this service ISSUES, not
    /// against the member's `@pattern` alone: the rows differ in the segment that leaves
    /// the issued form (partition, service, account, the page collection, the id form,
    /// the region form) and in the region and id lengths an issued ARN admits.
    #[test]
    fn an_api_page_reference_is_read_against_the_form_the_service_issues() {
        let well_formed = [
            product_api_page_arn("us-west-2", "p000000001", "ap00000001"),
            product_api_page_arn("eu-central-1", &"a".repeat(30), &"b".repeat(30)),
            product_api_page_arn("us-gov-east-1", "p000000001", "ap00000001"),
        ];
        for arn in &well_formed {
            assert!(
                is_well_formed_product_api_page_arn(arn),
                "case {arn:?}: an ARN of the issued form must be read as one, got malformed"
            );
        }

        let malformed = [
            // A partition, service or account no resource of this emulator is issued in,
            // each still inside `ProductApiPageArn`'s own `@pattern`.
            "arn:awsxxxxxxxx:apiportal:us-west-2:000000000000:products/p000000001/apipages/ap00000001",
            "arn:aws-not-a-partition:apiportal:us-west-2:000000000000:products/p000000001/apipages/ap00000001",
            "arn:aws:apiportal:us-west-2:111111111111:products/p000000001/apipages/ap00000001",
            // The other page collection, the product itself, and values that are no ARN.
            "arn:aws:apiportal:us-west-2:000000000000:products/p000000001/productpages/pg00000001",
            "arn:aws:apiportal:us-west-2:000000000000:products/p000000001",
            "arn:aws:apigateway:us-west-2:000000000000:products/p000000001/apipages/ap00000001",
            "not-an-arn",
            "",
            // Identifiers outside the 10..30 `^[a-z0-9]+$` form, and an empty region.
            "arn:aws:apiportal:us-west-2:000000000000:products/short/apipages/ap00000001",
            "arn:aws:apiportal:us-west-2:000000000000:products/p000000001/apipages/AP00000001",
            "arn:aws:apiportal::000000000000:products/p000000001/apipages/ap00000001",
        ];
        for arn in malformed {
            assert!(
                !is_well_formed_product_api_page_arn(arn),
                "case {arn:?}: an ARN outside the issued form must be read as malformed"
            );
        }
    }
}
