// SPDX-License-Identifier: CC0-1.0

//! DATA PRODUCTS: the stored record of a data product, the items it packages, and the
//! views every operation that reports one renders it with.
//!
//! A data product "combines data assets with their associated metadata, documentation, and
//! access controls" (smithy_query query="doc" shape="CreateDataProduct"), so what a stored
//! product holds is its identity — the domain and the project it belongs to — plus one
//! record per revision of its metadata, exactly the way an [`super::Asset`] holds its
//! revisions. A revision already recorded is never rewritten, so an earlier one stays
//! readable by number after a later one is added.
//!
//! A concern of its own, so it lives in its own module beside `state.rs`; everything it
//! declares is re-exported there, so a handler reaches it as `crate::state::…` like the
//! rest of the store.

use std::collections::BTreeMap;

use super::{detailed_glossary_terms, revision_number, Domain, StoredForm, ENTITY_TYPE_ASSET};

/// The `DataProductStatus` members (smithy_query shape="DataProductStatus": CREATED |
/// CREATING | CREATE_FAILED).
///
/// `CREATED` is the status the model declares as the member's default (smithy_query
/// operation="CreateDataProduct"), and it is TERMINAL: a product's metadata is stored by
/// the call that creates it, so the status it reports owes the clock no later transition.
pub const DATA_PRODUCT_STATUS_CREATED: &str = "CREATED";

/// The api type name a data product is named by in a name-conflict refusal
/// ([`super::name_conflict_message`]), in the camel-cased form the service's conflict
/// sentences use for every other kind.
pub const API_TYPE_NAME_DATA_PRODUCT: &str = "dataProduct";

/// The `ResourceNotFoundException` message DataZone answers for a data product it cannot
/// find — [`super::ResourceKind::DataProduct`]'s not-found text, recorded from the service
/// and worded the way a missing prediction's is
/// ([`super::METADATA_GENERATION_RUN_NOT_FOUND_MESSAGE`]).
///
/// Fixed text with no variable part: the product is named by its API member spelling
/// ([`API_TYPE_NAME_DATA_PRODUCT`]) and nothing the caller sent appears in it — no
/// data-product identifier, no domain identifier and no revision — so a product nothing
/// created, one a delete has removed and a revision this product has no record of are all
/// answered with exactly this sentence. Every handler that resolves a data product by its
/// identifier (`GetDataProduct`, `CreateDataProductRevision`, `ListDataProductRevisions`,
/// `DeleteDataProduct`, and `CreateListingChangeSet` for a data-product entity) answers
/// this one text, so they cannot drift.
pub const DATA_PRODUCT_NOT_FOUND_MESSAGE: &str = "Requested dataProduct cannot be found in domain";

/// The `ValidationException` message DataZone answers a request whose `items` name data
/// assets, or asset revisions, the domain holds no record of.
///
/// The item set is weighed as part of the REQUEST rather than as a resource the call
/// addresses: an item names an asset to package by `identifier` and may pin a `revision` of
/// it, so an identifier or a revision nothing stored answers makes the item list itself
/// invalid, and the refusal is the operation's `ValidationException` rather than a report of
/// a missing resource. Fixed text with no variable part: neither the asset identifier nor
/// the revision appears in it, because the whole identifier set is reported as one. Every
/// operation that takes an item list (`CreateDataProduct`, `CreateDataProductRevision`)
/// answers this one text, so they cannot drift.
pub const DATA_PRODUCT_ITEMS_INVALID_MESSAGE: &str =
    "One or more assets with versions provided in the input are invalid.";

/// The only `DataProductItemType` member (smithy_query shape="DataProductItemType": ASSET)
/// — what a data product's items are, so a published product groups the catalog records of
/// its ASSETS.
pub const DATA_PRODUCT_ITEM_TYPE_ASSET: &str = "ASSET";

/// The most data products this emulator stores in one domain, bounding the store the way
/// [`super::MAX_ASSETS_PER_DOMAIN`] bounds a domain's assets, so a create loop cannot grow
/// the emulator's heap without limit.
pub const MAX_DATA_PRODUCTS_PER_DOMAIN: usize = 500;

/// The most revisions this emulator records for one data product. Each
/// `CreateDataProductRevision` appends one, so this is the bound on that caller-driven
/// growth, exactly as [`super::MAX_ASSET_REVISIONS`] bounds an asset's history;
/// `CreateDataProductRevision` models no `ServiceQuotaExceededException` (smithy_query
/// operation="CreateDataProductRevision"), so the refusal past it is its
/// `ValidationException`.
pub const MAX_DATA_PRODUCT_REVISIONS: usize = 100;

/// One stored data product: its identity, and every revision of its metadata.
///
/// What identifies the product — its id, and the domain and project it belongs to — stays
/// here, unchanged by any revision (`CreateDataProductRevisionInput` names neither,
/// smithy_query operation="CreateDataProductRevision"), while everything a revision can
/// restate lives on the [`DataProductRevisionRecord`].
#[derive(Debug, Clone)]
pub struct DataProduct {
    pub id: String,
    pub domain_id: String,
    pub owning_project_id: String,
    /// Every recorded revision, keyed by its number so the greatest key is the latest and
    /// the least is the first. NEVER empty: a created data product is its own first
    /// revision, and the operation that records a further one bounds how many there may be.
    pub revisions: BTreeMap<u32, DataProductRevisionRecord>,
}

impl DataProduct {
    /// The greatest revision number recorded: the revision a call that names none reads,
    /// and the one a new revision supersedes.
    #[must_use]
    pub fn latest_revision(&self) -> Option<&DataProductRevisionRecord> {
        self.revisions.values().next_back()
    }

    /// The least revision number recorded — the one `CreateDataProduct` minted — which is
    /// what the `firstRevisionCreatedBy`/`firstRevisionCreatedAt` members report.
    #[must_use]
    pub fn first_revision(&self) -> Option<&DataProductRevisionRecord> {
        self.revisions.values().next()
    }

    /// The revision addressed by a `Revision` string, by the rule
    /// [`super::revision_number`] states. `None` when this product has no such revision.
    #[must_use]
    pub fn revision(&self, revision: &str) -> Option<&DataProductRevisionRecord> {
        self.revisions.get(&revision_number(revision)?)
    }

    /// The number the NEXT recorded revision gets: one past the greatest ever recorded, so
    /// a product's revision numbers never go backwards and a revision already recorded is
    /// never rewritten.
    #[must_use]
    pub fn next_revision_number(&self) -> u32 {
        self.revisions.keys().next_back().copied().unwrap_or(0) + 1
    }

    /// The revision carrying `token`, if a call with that `clientToken` already recorded one
    /// of this product's revisions.
    ///
    /// The `@idempotencyToken` of `CreateDataProductRevision` (smithy_query
    /// operation="CreateDataProductRevision"): a replay answers with the revision the first
    /// call recorded rather than appending a second one.
    #[must_use]
    pub fn revision_with_token(&self, token: &str) -> Option<&DataProductRevisionRecord> {
        self.revisions
            .values()
            .find(|revision| revision.client_token.as_deref() == Some(token))
    }
}

/// One recorded revision of a data product: the product's metadata as the call that
/// recorded that revision set it.
#[derive(Debug, Clone)]
pub struct DataProductRevisionRecord {
    /// The revision number, rendered as the modelled `Revision` string: the revision
    /// `CreateDataProduct` records renders as [`super::FIRST_REVISION`].
    pub revision: u32,
    pub name: String,
    pub description: Option<String>,
    pub glossary_terms: Vec<String>,
    /// The metadata forms attached at this revision, in the order the request listed them
    /// and keyed by form name (a name appears at most once), read by the rule
    /// [`super::stored_forms`] states.
    pub forms: Vec<StoredForm>,
    /// The data assets this revision packages, in the order the request listed them.
    pub items: Vec<StoredDataProductItem>,
    /// One of the [`DATA_PRODUCT_STATUS_CREATED`] family; a stored revision carries the
    /// status the call that recorded it reported.
    pub status: String,
    /// The caller that recorded this revision, and when — the `createdBy`/`createdAt` a
    /// product read at this revision reports.
    pub created_by: String,
    pub created_at_ms: i64,
    /// The `clientToken` of the call that recorded this revision, so a replay of that
    /// request answers with the revision it already recorded instead of recording a second
    /// one. Stored on the revision (rather than in a side map) so the token goes with the
    /// record it created, the way [`super::AssetFilter::client_token`] does.
    pub client_token: Option<String>,
}

impl DataProductRevisionRecord {
    /// This revision as the modelled `Revision` string.
    #[must_use]
    pub fn revision_string(&self) -> String {
        self.revision.to_string()
    }
}

/// One data asset a data product packages: the stored form of the modelled
/// `DataProductItem`.
///
/// Mirrored member for member, so a read reports exactly what the request named —
/// including an item that pinned no `revision` of the asset it names.
#[derive(Debug, Clone)]
pub struct StoredDataProductItem {
    pub item_type: String,
    pub identifier: String,
    pub revision: Option<String>,
    pub glossary_terms: Vec<String>,
}

/// The items a request's item list packages, in stored form.
#[must_use]
pub fn stored_data_product_items(
    items: Vec<crate::ops::types::DataProductItem>,
) -> Vec<StoredDataProductItem> {
    items
        .into_iter()
        .map(|item| StoredDataProductItem {
            item_type: item.item_type,
            identifier: item.identifier,
            revision: item.revision,
            glossary_terms: item.glossary_terms.unwrap_or_default(),
        })
        .collect()
}

/// The stored items as every operation reporting a data product reports them: the modelled
/// `DataProductItems`, or no member at all for a product that packages nothing.
///
/// The list is `len 1..` (smithy_query shape="DataProductItems"), so a product with no item
/// is reported with the member ABSENT rather than with an empty list the model does not
/// admit.
#[must_use]
pub fn data_product_items_view(
    items: &[StoredDataProductItem],
) -> Option<Vec<crate::ops::types::DataProductItem>> {
    if items.is_empty() {
        return None;
    }
    Some(
        items
            .iter()
            .map(|item| crate::ops::types::DataProductItem {
                item_type: item.item_type.clone(),
                identifier: item.identifier.clone(),
                revision: item.revision.clone(),
                glossary_terms: (!item.glossary_terms.is_empty())
                    .then(|| item.glossary_terms.clone()),
            })
            .collect(),
    )
}

/// The first item of `items` that names no data asset `domain` holds, if any.
///
/// A data product packages the domain's OWN assets: an item names one by its `AssetId`
/// (smithy_query shape="DataProductItem" member="identifier"), so an identifier the domain
/// stores no asset for names nothing to package, and an item pinning a `revision` that
/// asset has no record of names nothing either — the rule `GetAsset` resolves a pinned
/// revision by. Shared by every operation that takes an item list (`CreateDataProduct`,
/// `CreateDataProductRevision`) so they cannot read one differently; each refuses such a
/// list as an invalid REQUEST ([`DATA_PRODUCT_ITEMS_INVALID_MESSAGE`]).
#[must_use]
pub fn absent_data_product_item<'a>(
    domain: &Domain,
    items: &'a [StoredDataProductItem],
) -> Option<&'a StoredDataProductItem> {
    items.iter().find(|item| {
        let Some(asset) = domain.assets.get(&item.identifier) else {
            return true;
        };
        item.revision
            .as_deref()
            .is_some_and(|pinned| asset.revision(pinned).is_none())
    })
}

/// The member records a published data product listing keeps, out of the items the
/// published revision packages.
///
/// A member is grouped through the catalog record of its asset, and one domain holds at most
/// [`super::MAX_LISTINGS_PER_DOMAIN`] of those, so a listing can group no more than that
/// many however long the item list a request packaged is: the snapshot a publish stores is
/// taken up to that ceiling. Bounds what one publish copies into the store, the way
/// [`super::MAX_LISTING_REVISIONS`] bounds how many snapshots one listing keeps.
#[must_use]
pub fn listing_member_items(items: &[StoredDataProductItem]) -> Vec<StoredDataProductItem> {
    items
        .iter()
        .take(super::MAX_LISTINGS_PER_DOMAIN)
        .cloned()
        .collect()
}

/// The catalog records of the data assets a published data product packages, as the
/// modelled `ListingSummaries` a `DataProductListing` groups them in.
///
/// A data product listing's `items` are "the data assets of the data product listing"
/// (smithy_query shape="DataProductListing" member="items") and a `ListingSummary` names a
/// LISTING — its id, its revision and the glossary terms that listing recorded (smithy_query
/// shape="ListingSummary") — so each member asset is reported through the catalog record of
/// that asset ([`member_asset_listings`]). A product that packages nothing groups an EMPTY
/// list, the way every other list member of a listing is reported.
#[must_use]
pub fn data_product_listing_items(
    domain: &Domain,
    items: &[StoredDataProductItem],
) -> Vec<crate::ops::types::ListingSummary> {
    member_asset_listings(domain, items)
        .map(|(listing, revision)| crate::ops::types::ListingSummary {
            listing_id: Some(listing.id.clone()),
            listing_revision: Some(revision.revision.to_string()),
            glossary_terms: Some(detailed_glossary_terms(&revision.glossary_terms)),
        })
        .collect()
}

/// The same member records, as the modelled `AssetInDataProductListingItem` list the
/// SUBSCRIPTION surface reports a subscribed product listing's assets with.
///
/// That surface names each published asset by its own identity rather than by its listing
/// (`entityId`/`entityRevision`/`entityType`, smithy_query
/// shape="AssetInDataProductListingItem"), so each is read off the catalog record the
/// product groups: the asset the member listing records, at the revision that record
/// snapshotted.
#[must_use]
pub fn data_product_asset_listings(
    domain: &Domain,
    items: &[StoredDataProductItem],
) -> Vec<crate::ops::types::AssetInDataProductListingItem> {
    member_asset_listings(domain, items)
        .map(
            |(listing, revision)| crate::ops::types::AssetInDataProductListingItem {
                entity_id: Some(listing.entity_id.clone()),
                entity_revision: Some(revision.entity_revision.clone()),
                entity_type: Some(revision.entity_type_name.clone()),
            },
        )
        .collect()
}

/// The catalog record each item of a published data product's item list is grouped through,
/// in the order the product listed them.
///
/// An item names an ASSET ([`DATA_PRODUCT_ITEM_TYPE_ASSET`] is the only
/// `DataProductItemType`), and the record of a published asset is its listing, so the lookup
/// is against the listings `domain` holds. An item whose asset has no catalog record carries
/// nothing to group and is left out, so what a product listing reports is the member records
/// that actually exist — the one lookup both projections of a product listing's members
/// share.
fn member_asset_listings<'a>(
    domain: &'a Domain,
    items: &'a [StoredDataProductItem],
) -> impl Iterator<Item = (&'a super::Listing, &'a super::ListingRevision)> + 'a {
    items
        .iter()
        .filter(|item| item.item_type == DATA_PRODUCT_ITEM_TYPE_ASSET)
        .filter_map(|item| {
            let listing = domain.listing_for_entity(ENTITY_TYPE_ASSET, &item.identifier)?;
            Some((listing, listing.latest_revision()?))
        })
}

impl Domain {
    /// The data product of this domain that already holds `name`, if any.
    ///
    /// The uniqueness scope a create is refused a collision in: "The name must be unique
    /// within the domain (no existing data product with the same name)" (smithy_query
    /// query="doc" shape="CreateDataProduct"), and a product is named by the revision it is
    /// read at, so the name compared is the one its LATEST revision carries. A linear scan
    /// over a map bounded by [`MAX_DATA_PRODUCTS_PER_DOMAIN`] — the trade every lookup in
    /// this store makes: one rule every handler shares, rather than a second index to keep
    /// in step.
    #[must_use]
    pub fn data_product_named(&self, name: &str) -> Option<&DataProduct> {
        self.data_products.values().find(|product| {
            product
                .latest_revision()
                .is_some_and(|revision| revision.name == name)
        })
    }

    /// The data product of this domain whose creation carried `token`, if any.
    ///
    /// `clientToken` is an `@idempotencyToken` (smithy_query operation="CreateDataProduct"),
    /// so a replay of the create answers with the product the first call created rather than
    /// minting a second one. The token is remembered on the revision that call recorded
    /// ([`DataProductRevisionRecord::client_token`]), so it is released with the product
    /// itself; a token that recorded a LATER revision belongs to that revision's own call,
    /// which is why only the first revision answers a create's replay.
    #[must_use]
    pub fn data_product_created_with(&self, token: &str) -> Option<&DataProduct> {
        self.data_products.values().find(|product| {
            product
                .first_revision()
                .is_some_and(|revision| revision.client_token.as_deref() == Some(token))
        })
    }
}
