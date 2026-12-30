// SPDX-License-Identifier: CC0-1.0

//! Tags as the tagging operations reach them: the tag set of the resource an ARN names,
//! and the shape a response reports a tag set in.
//!
//! `ListTagsForResource` / `TagResource` / `UntagResource` address a resource by ARN
//! rather than by id, so the rule all three share lives here: the tags a request means
//! are the ones persisted on the record whose ARN the request carries, and nothing
//! else. The resolution of that ARN to a record is the one this service already
//! performs — [`super::parse_apiportal_resource`] and the page readers beside it — so a
//! reader and a writer of one resource's tags resolve the same values.

use std::collections::{BTreeMap, HashMap};

use super::ComAmazonawsApiportalApiportalcontrolserviceState;

/// The `BadRequestException` message a tagging write naming NO TAG AT ALL is refused with.
///
/// `TagResource.tags` is `@required` and `Tags` is `@length(min: 1)`
/// (`smithy_query(query="operation", operation="TagResource")`), so a map holding nothing is a
/// request that asks the tagging surface to write no tag: it is refused by that surface with its
/// own sentence rather than with the constraint envelope a value outside a bound earns. The whole
/// message is fixed text — it names no member path and echoes nothing of the request, so the same
/// empty map reads identically whichever resource it was sent for.
pub const EMPTY_TAGS_MAP_MESSAGE: &str = "Invalid request input, expected non-empty tags map";

/// The `ResourceNotFoundException` message every ARN-addressed tagging operation refuses a
/// `resourceArn` this store holds no record under with.
///
/// All three tagging operations address their resource through one shared, resource-agnostic
/// path — `/tags/{resourceArn}` (`smithy_query(query="operation",
/// operation="ListTagsForResource,TagResource,UntagResource")`) — whose only input about the
/// resource is the ARN itself, so the refusal is resource-INDEPENDENT: the whole sentence is
/// fixed text, naming no resource type and echoing no id, so the same refusal reads identically
/// whichever taggable resource kind the ARN named. The typed readers of this control plane name
/// their resource instead ([`super::PRODUCT_NOT_FOUND_MESSAGE`] and its siblings), because each
/// of those serves exactly one resource kind.
pub const TAGGING_RESOURCE_NOT_FOUND_MESSAGE: &str = "Resource was not found";

/// A tag set as a response reports it: always present, and empty for a resource that
/// carries no tags.
///
/// Reporting a tag set is not supplying one: `Tags` is `@length(min: 1, max: 50)`
/// (`smithy_query(query="shape", shape="Tags")`), which bounds what a tag WRITE may
/// carry, while a read reports the tag set the resource actually holds — the empty map
/// when that set is empty, so a caller can tell "this resource has no tags" from "this
/// response does not report them". Dropping the entries never drops the MEMBER that
/// lists them, exactly as [`super::ComAmazonawsApiportalApiportalcontrolserviceState::resolved_display_order`]
/// keeps an empty navigation list. The one place that rule is applied, so every shape of
/// this service that carries `tags` reports an untagged resource alike.
///
/// The `Option` is the shape's, not a judgement: `tags` is an optional member on every
/// output that carries it, and this reporter fills it in every case — the member is
/// present whenever the resource the response describes exists.
pub fn reported_tags(tags: &BTreeMap<String, String>) -> Option<HashMap<String, String>> {
    Some(
        tags.iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

/// Which record of this store an ARN-addressed tagging request names.
///
/// The ONE reading of a tagging request's `resourceArn`: the reader and the two writers
/// resolve an ARN through this, so they cannot disagree about which record a tag belongs
/// to. Each variant names a record that keeps a tag set of its own — the one the
/// resource's own read reports it from. An ARN of any other API Portal resource names no
/// record this store holds, because the operations that would mint those resources are
/// still scaffolded.
enum TaggedResource<'a> {
    /// A product, by `productId`.
    Product(&'a str),
    /// A portal, by `portalId`: `CreatePortal` supplies its tags and `GetPortal` reports
    /// them, so the portal record keeps a tag set of its own.
    Portal(&'a str),
    /// One page of a product, by `(productId, productPageId)`.
    ProductPage(&'a str, &'a str),
    /// One API page of a product, by `(productId, productApiPageId)`: the other page
    /// resource a product publishes — `CreateProductApiPage` supplies its tags and
    /// `GetProductApiPage` reports them, so the API page record keeps a tag set of its
    /// own.
    ProductApiPage(&'a str, &'a str),
    /// The sharing policy a product carries, by the `productId` that owns it: the policy
    /// is a tag-carrying sub-resource in its own right — `PutProductSharingPolicy`
    /// supplies its tags and `GetProductSharingPolicy` reports them — addressed by the
    /// ARN of the sub-resource it is.
    SharingPolicy(&'a str),
}

/// The record `resource_arn` names, or `None` for an ARN of no resource kind this
/// service holds. The ARN forms are read the one way this service reads each of them.
fn tagged_resource(resource_arn: &str) -> Option<TaggedResource<'_>> {
    if let Some(product_id) = super::parse_product_arn(resource_arn) {
        return Some(TaggedResource::Product(product_id));
    }
    if let Some(portal_id) = super::parse_portal_arn(resource_arn) {
        return Some(TaggedResource::Portal(portal_id));
    }
    if let Some((product_id, page_id)) = super::parse_product_page_arn(resource_arn) {
        return Some(TaggedResource::ProductPage(product_id, page_id));
    }
    if let Some((product_id, page_id)) = super::parse_product_api_page_arn(resource_arn) {
        return Some(TaggedResource::ProductApiPage(product_id, page_id));
    }
    super::parse_sharing_policy_arn(resource_arn).map(TaggedResource::SharingPolicy)
}

impl ComAmazonawsApiportalApiportalcontrolserviceState {
    /// The tag set persisted on the resource `resource_arn` names, or `None` when this
    /// store holds no resource under that ARN.
    ///
    /// The READ counterpart of [`Self::tags_for_resource_mut`], resolving the ARN
    /// through the same [`TaggedResource`] reading: each resource keeps its tags on its
    /// own record — the record that resource's own read reports them from — so one
    /// resource's tags have exactly one home.
    pub fn tags_for_resource(&self, resource_arn: &str) -> Option<&BTreeMap<String, String>> {
        match tagged_resource(resource_arn)? {
            TaggedResource::Product(product_id) => Some(&self.products.get(product_id)?.tags),
            TaggedResource::Portal(portal_id) => Some(&self.portals.get(portal_id)?.tags),
            TaggedResource::ProductPage(product_id, page_id) => {
                Some(&self.products.get(product_id)?.pages.get(page_id)?.tags)
            }
            TaggedResource::ProductApiPage(product_id, page_id) => {
                Some(&self.products.get(product_id)?.api_pages.get(page_id)?.tags)
            }
            TaggedResource::SharingPolicy(product_id) => Some(
                &self
                    .products
                    .get(product_id)?
                    .sharing_policy
                    .as_ref()?
                    .tags,
            ),
        }
    }

    /// The same tag set, for a `TagResource` or `UntagResource` write: the tags are
    /// written onto the resource's own record, so every read of that resource reports
    /// them.
    pub fn tags_for_resource_mut(
        &mut self,
        resource_arn: &str,
    ) -> Option<&mut BTreeMap<String, String>> {
        match tagged_resource(resource_arn)? {
            TaggedResource::Product(product_id) => {
                Some(&mut self.products.get_mut(product_id)?.tags)
            }
            TaggedResource::Portal(portal_id) => Some(&mut self.portals.get_mut(portal_id)?.tags),
            TaggedResource::ProductPage(product_id, page_id) => Some(
                &mut self
                    .products
                    .get_mut(product_id)?
                    .pages
                    .get_mut(page_id)?
                    .tags,
            ),
            TaggedResource::ProductApiPage(product_id, page_id) => Some(
                &mut self
                    .products
                    .get_mut(product_id)?
                    .api_pages
                    .get_mut(page_id)?
                    .tags,
            ),
            TaggedResource::SharingPolicy(product_id) => Some(
                &mut self
                    .products
                    .get_mut(product_id)?
                    .sharing_policy
                    .as_mut()?
                    .tags,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{ApiSelectionConfiguration, DisplayContent};
    use crate::state::{
        product_api_page_arn, product_arn, product_page_arn, Product, ProductPage, SharingPolicy,
        API_SELECTION_MODE_CUSTOM,
    };

    const REGION: &str = "us-west-2";
    const PRODUCT_ID: &str = "p000000001";
    const PAGE_ID: &str = "pg00000001";

    /// A tag set as the store holds one.
    type TagSet = BTreeMap<String, String>;

    /// One row of the resolution table: the case, the ARN a request carries, and the tag
    /// set it must resolve to.
    type ResolutionRow = (&'static str, String, Option<TagSet>);

    /// A one-entry tag set, so each fixture resource carries a set distinguishable from
    /// every other one's.
    fn tag(key: &str, value: &str) -> TagSet {
        BTreeMap::from([(key.to_string(), value.to_string())])
    }

    /// A store holding one product that carries a page and a sharing policy — every
    /// tag-carrying resource kind this store holds — each with a tag set of its own.
    fn store_with_every_tagged_resource() -> ComAmazonawsApiportalApiportalcontrolserviceState {
        let mut product = Product::new(
            PRODUCT_ID.to_string(),
            product_arn(REGION, PRODUCT_ID),
            "tagged".to_string(),
            None,
            ApiSelectionConfiguration {
                api_selection_mode: API_SELECTION_MODE_CUSTOM.to_string(),
                rule_filters: None,
            },
            tag("team", "payments"),
            0,
        );
        product.insert_page(ProductPage::new(
            PAGE_ID.to_string(),
            product_page_arn(REGION, PRODUCT_ID, PAGE_ID),
            DisplayContent {
                title: "Overview".to_string(),
                body: "body".to_string(),
            },
            tag("team", "docs"),
            0,
        ));
        product.sharing_policy = Some(SharingPolicy {
            policy_document: "{}".to_string(),
            tags: tag("tier", "gold"),
        });
        let mut store = ComAmazonawsApiportalApiportalcontrolserviceState::default();
        store.insert_product(product);
        store
    }

    /// The ARN a tagging request carries resolves to the tag set of the resource it
    /// names — every tag-carrying resource kind this store holds, the sharing-policy
    /// sub-resource included — and to nothing for an ARN naming no record it holds.
    ///
    /// The rows differ in which resource kind the ARN names and in which part of it
    /// names nothing: the page, the product, the sub-resource, a kind the store holds
    /// none of, and another service entirely.
    #[test]
    fn a_tagging_arn_resolves_to_the_tag_set_of_the_resource_it_names() {
        let store = store_with_every_tagged_resource();
        let product = product_arn(REGION, PRODUCT_ID);
        let page = product_page_arn(REGION, PRODUCT_ID, PAGE_ID);
        let policy = format!("{product}/sharingpolicy");

        let rows: Vec<ResolutionRow> = vec![
            (
                "the product itself",
                product.clone(),
                Some(tag("team", "payments")),
            ),
            (
                "one of the product's pages",
                page.clone(),
                Some(tag("team", "docs")),
            ),
            (
                "the sharing policy the product carries",
                policy.clone(),
                Some(tag("tier", "gold")),
            ),
            (
                "a page of that product the store does not hold",
                product_page_arn(REGION, PRODUCT_ID, "pg00000099"),
                None,
            ),
            (
                "a product the store does not hold",
                product_arn(REGION, "zzzzzzzzzz"),
                None,
            ),
            (
                "the sharing policy of a product the store does not hold",
                format!("{}/sharingpolicy", product_arn(REGION, "zzzzzzzzzz")),
                None,
            ),
            (
                "an API page of that product the store does not hold",
                product_api_page_arn(REGION, PRODUCT_ID, "ap00000001"),
                None,
            ),
            (
                "an ARN of another service entirely",
                "arn:aws:s3:::an-example-bucket-name".to_string(),
                None,
            ),
        ];

        for (case, resource_arn, expected) in rows {
            let actual = store.tags_for_resource(&resource_arn).cloned();
            assert_eq!(
                actual, expected,
                "case {case:?}: {resource_arn} must resolve to {expected:?}, got {actual:?}"
            );
        }

        // A product this store DOES hold that carries no policy: the sub-resource is
        // what the ARN names, so it resolves to no tag set even though the product does.
        let mut unshared = store_with_every_tagged_resource();
        unshared
            .products
            .get_mut(PRODUCT_ID)
            .expect("the fixture product")
            .sharing_policy = None;
        let actual = unshared.tags_for_resource(&policy).cloned();
        assert_eq!(
            actual, None,
            "case {:?}: {policy} must resolve to no tag set, got {actual:?}",
            "the sharing-policy ARN of a product that carries no policy"
        );
        assert!(
            unshared.tags_for_resource(&product).is_some(),
            "case {:?}: the owning product must still resolve",
            "the sharing-policy ARN of a product that carries no policy"
        );
    }

    /// A tag written through one resource's ARN lands on that resource's own record and
    /// leaves every other resource's tag set exactly as it was — one row per resource
    /// kind the tagging surface addresses.
    #[test]
    fn a_tag_written_through_one_arn_leaves_every_other_tag_set_untouched() {
        let product = product_arn(REGION, PRODUCT_ID);
        let page = product_page_arn(REGION, PRODUCT_ID, PAGE_ID);
        let policy = format!("{product}/sharingpolicy");

        for (case, written_to) in [
            ("the product", product.clone()),
            ("one of its pages", page.clone()),
            ("the sharing policy it carries", policy.clone()),
        ] {
            let mut store = store_with_every_tagged_resource();
            store
                .tags_for_resource_mut(&written_to)
                .unwrap_or_else(|| panic!("case {case:?}: {written_to} must resolve to a tag set"))
                .insert("stage".to_string(), "blue".to_string());

            for (other, resource_arn, stored) in [
                ("the product", &product, tag("team", "payments")),
                ("one of its pages", &page, tag("team", "docs")),
                ("the sharing policy it carries", &policy, tag("tier", "gold")),
            ] {
                let mut expected = stored;
                if resource_arn == &written_to {
                    expected.insert("stage".to_string(), "blue".to_string());
                }
                let actual = store.tags_for_resource(resource_arn).cloned();
                assert_eq!(
                    actual,
                    Some(expected.clone()),
                    "case {case:?}: after writing a tag through {case}'s ARN, {other} must \
                     carry {expected:?}, got {actual:?}"
                );
            }
        }
    }
}
