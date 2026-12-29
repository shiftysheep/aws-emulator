// SPDX-License-Identifier: CC0-1.0

//! The metric category store: the id prefix, the bounds, the byte charge and the error
//! channel the metric category operations share, with the one write a category enters the
//! store by.
//!
//! The categories themselves live on the service's one state struct
//! ([`ComAmazonawsEc2Amazonec2State::metric_categories`]) as the MODELLED [`MetricCategory`]
//! shape, so `CreateMetricCategory` and `DescribeMetricCategories` cannot report one
//! category differently; only the primitives over that store live here.

use super::{tag_list_bytes, ComAmazonawsEc2Amazonec2State};
use crate::ops::types::{MetricCategory, Tag};
use crate::scaffolded::Scaffolded;

/// The id prefix a metric category is minted under.
///
/// EC2 names a resource's ids `<prefix>-<hex>`, the prefix being an abbreviation of the
/// resource kind the model spells out in its `ResourceType` catalog
/// (`metric-category`), so a metric category's ids read `mc-<hex>`.
pub const METRIC_CATEGORY_ID_PREFIX: &str = "mc";

/// The one `ResourceType` a `CreateMetricCategory` tag specification may name: "The tags to
/// apply to the metric category during creation"
/// (`CreateMetricCategoryRequest$TagSpecifications`), spelled as the modelled `ResourceType`
/// enum spells it (`smithy_query(query="shape",shape="ResourceType")`).
pub const METRIC_CATEGORY_TAGGABLE_RESOURCE: &str = "metric-category";

/// How many metric categories this emulator stores before `CreateMetricCategory` is
/// refused.
///
/// CHOSEN, like `MAX_TRAFFIC_MIRROR_FILTERS` and for the same reason: nothing in this
/// emulator reclaims a stored category, so the store needs a ceiling that is not the
/// process's memory. A count ceiling is not a memory bound on its own — see
/// `MAX_STORED_BYTES` — so the caller-chosen bytes of each record are charged against that
/// budget too ([`metric_category_payload_bytes`]).
pub const MAX_METRIC_CATEGORIES: usize = 1_000;

/// How many metric names one metric category may hold.
///
/// CHOSEN: `MetricCategoryMetricNameList` publishes no `@length`
/// (`smithy_query(query="shape",shape="MetricCategoryMetricNameList")`), so a single create
/// could otherwise hand the store an unbounded list of caller-chosen strings. The bytes
/// those names hold are charged against the store's budget as well
/// ([`metric_category_payload_bytes`]), this being a COUNT and not a size.
pub const MAX_METRICS_PER_METRIC_CATEGORY: usize = 100;

/// How long one metric name a request names may be.
///
/// CHOSEN for the same reason as [`MAX_METRICS_PER_METRIC_CATEGORY`]:
/// `MetricCategoryMetricName` is a plain string with no `@length`
/// (`smithy_query(query="shape",shape="MetricCategoryMetricName")`), and a bounded COUNT of
/// unbounded strings is not a bounded payload.
pub const MAX_METRIC_CATEGORY_METRIC_NAME_CHARS: usize = 255;

/// The largest page `DescribeMetricCategories` serves, and the page it serves when the
/// request names no size.
///
/// The top of the modelled `MaxResults` range, `DescribeMetricCategoriesMaxResults`'s
/// `range 5..100` (`smithy_query(query="operation",operation="DescribeMetricCategories")`),
/// so a request that names no page size is answered with the largest page the operation can
/// be ASKED for and the `NextToken` path behaves the same either way.
pub const MAX_METRIC_CATEGORIES_PAGE_SIZE: usize = 100;

/// EC2's code for a metric category id that names no category of the account.
///
/// EC2's model declares no error shape at all (see [`crate::scaffolded::ServiceError`]), and
/// the service answers `Invalid<Resource>Id.NotFound` for an id of a resource it cannot
/// resolve — `InvalidVolume.NotFound`, `InvalidLaunchTemplateId.NotFound` — so that is the
/// code this resource's id gets.
pub const INVALID_METRIC_CATEGORY_ID_NOT_FOUND: &str = "InvalidMetricCategoryId.NotFound";

/// EC2's quota code for one metric category too many, named the way every other
/// per-resource EC2 quota code is (`VolumeLimitExceeded`, `LaunchTemplateLimitExceeded`).
pub const METRIC_CATEGORY_LIMIT_EXCEEDED: &str = "MetricCategoryLimitExceeded";

/// The caller-chosen bytes one stored metric category holds for the process's lifetime: its
/// metric names, its tags and the client token the token map keeps for it.
///
/// Everything else on the record — the id — is derived by this crate, so it is bounded
/// already and not counted here. The ONE definition of that charge, so a writer cannot store
/// bytes the store's budget never saw.
pub fn metric_category_payload_bytes(category: &MetricCategory, client_token: Option<&str>) -> usize {
    category
        .metrics
        .iter()
        .flatten()
        .fold(0usize, |bytes, metric| bytes.saturating_add(metric.len()))
        .saturating_add(tag_list_bytes(category.tags.as_deref().unwrap_or_default()))
        .saturating_add(client_token.map_or(0, str::len))
}

/// Refuse a request that named a metric category id this account holds no category for: HTTP
/// 400 [`INVALID_METRIC_CATEGORY_ID_NOT_FOUND`].
///
/// `MetricCategoryId` publishes no pattern
/// (`smithy_query(query="shape",shape="MetricCategoryId")`), so there is no spelling to call
/// an id malformed by: one code covers an id of any shape, because an id this service never
/// minted names no category of the account whether or not it reads like one. The message
/// names the id the REQUEST gave, bounded the way every refusal of this crate bounds a value
/// the caller chose the length of, so a client reading the text sees which id it was.
pub fn invalid_metric_category_id_not_found<E>(metric_category_id: &str) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_METRIC_CATEGORY_ID_NOT_FOUND,
        400,
        format!(
            "{metric_category_id} does not exist",
            metric_category_id = super::echoed_resource_id(metric_category_id),
        ),
    )
}

/// Refuse a create that would take the store past [`MAX_METRIC_CATEGORIES`]: HTTP 400
/// [`METRIC_CATEGORY_LIMIT_EXCEEDED`].
pub fn metric_category_limit_exceeded<E>(message: impl Into<String>) -> Scaffolded<E> {
    Scaffolded::service_error(METRIC_CATEGORY_LIMIT_EXCEEDED, 400, message)
}

/// Is the stored metric category `stored` the one a create asking for `metrics` and `tags`
/// would have made?
///
/// What a replayed `ClientToken` is compared against: "Unique, case-sensitive identifier that
/// you provide to ensure the idempotency of the request"
/// (`CreateMetricCategoryRequest$ClientToken`) makes a token idempotent for the REQUEST it
/// was first given with, so a token replayed with a different request names a category the
/// caller did not ask for and is refused rather than answered. The metric names are compared
/// IN ORDER, the member being a list rather than a set, and the tags through the crate's one
/// tag comparison ([`super::same_tags`]) so every create reads "the same tags" the same way.
pub fn same_metric_category_request(stored: &MetricCategory, metrics: &[String], tags: &[Tag]) -> bool {
    stored.metrics.as_deref().unwrap_or_default() == metrics
        && super::same_tags(stored.tags.as_deref().unwrap_or_default(), tags)
}

impl ComAmazonawsEc2Amazonec2State {
    /// Whether another metric category fits inside the store's ceiling
    /// ([`MAX_METRIC_CATEGORIES`]).
    ///
    /// The same contract as [`Self::has_traffic_mirror_filter_capacity`]: a create asks first
    /// and refuses with [`metric_category_limit_exceeded`] when it answers `false`.
    pub fn has_metric_category_capacity(&self) -> bool {
        self.metric_categories.len() < MAX_METRIC_CATEGORIES
    }

    /// Store `category` under a freshly minted `MetricCategoryId`, charge the caller-chosen
    /// bytes it and `client_token` retain against the store's byte budget, and answer the id
    /// it was given.
    ///
    /// The id is minted HERE rather than by the writer, so a category never shares an id with
    /// another resource of this store, and the record is written with that id on it so no
    /// reader has to learn the key twice. The identifier is ALLOTTED out of the id space
    /// ([`Self::mint_allotted_long_id`]) rather than counted, which is the form AWS hands a
    /// resource id out in. The charge happens at the insert, so no path can store those bytes
    /// uncharged; a create still asks [`Self::has_metric_category_capacity`] and
    /// [`Self::would_exceed_stored_bytes`] first so it can refuse instead of overshooting.
    pub fn insert_metric_category(
        &mut self,
        mut category: MetricCategory,
        client_token: Option<&str>,
    ) -> String {
        let metric_category_id = self.mint_allotted_long_id(METRIC_CATEGORY_ID_PREFIX);
        category.metric_category_id = Some(metric_category_id.clone());
        self.add_stored_bytes(metric_category_payload_bytes(&category, client_token));
        if let Some(token) = client_token {
            self.metric_category_client_tokens
                .insert(token.to_string(), metric_category_id.clone());
        }
        self.metric_categories
            .insert(metric_category_id.clone(), category);
        metric_category_id
    }
}
