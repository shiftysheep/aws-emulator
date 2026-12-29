// SPDX-License-Identifier: CC0-1.0

//! The portal ICON of an application-provider catalog entry: the address the catalog PUBLISHES
//! it at.
//!
//! `DisplayData$IconUrl` is "a URL that points to an icon that represents the application
//! provider" — an absolute address a portal fetches to render the provider's tile, and one of
//! the three members of a catalog entry's display data. Like the entry's display name, it is
//! data the catalog publishes about that entry: the icon of a pre-integrated application is the
//! application vendor's artwork, published on the service's own static-asset host, so the
//! address is the same text for every reader of the catalog and is NOT composed from the
//! endpoint, host or Region of the request that read it.
//!
//! So an address here has exactly two parts, and only one of them differs between two entries:
//!
//! * the fixed part — the static-asset host the catalog publishes its icons on
//!   ([`ICON_ASSET_HOST`]) and the per-asset collection and file the icon is published as
//!   ([`published_icon_url`]);
//! * the entry's own asset ([`crate::state::BuiltInApplicationProvider::icon_asset_id`]), the
//!   one variable part, so no entry is published under another's asset.
//!
//! A catalog's icon address is a STATIC asset reference: a client caches it with the page it
//! read, stores it in a UI manifest, and compares it between reads to notice that a provider's
//! branding changed. So it carries no query string, no signature and no validity window, and
//! reading one entry twice reports the identical text.

/// The host the published catalog addresses every entry's portal icon on: the global static
/// asset host of IAM Identity Center, which serves the catalog's artwork to every reader of the
/// catalog rather than to the caller of one API endpoint.
///
/// SOURCE: recorded behavior — the model constrains `DisplayData$IconUrl` only as an
/// `^(http|https)://.*$` of 1..768 characters
/// (`smithy_query(query="shape",shape="DisplayData")`), so WHERE an icon is published is the
/// service's own published data, and every icon address the recorded catalog publishes names
/// this host.
const ICON_ASSET_HOST: &str = "https://static.global.sso.amazonaws.com";

/// The first part of the asset segment of an icon address: this prefix followed by the
/// catalog entry's own asset id, which is the only part of the address that differs between
/// two entries.
///
/// SOURCE: recorded behavior — the published catalog addresses an entry's icon under an asset
/// segment spelled this way (`app-d77638588eff9057`), as the FIRST segment of the path.
const ICON_ASSET_PREFIX: &str = "app-";

/// The collection segment under an asset: the icons that asset publishes.
const ICON_DIRECTORY: &str = "icons";

/// WHICH icon of the asset is published: the asset publishes one icon, so it is the default
/// image OF that asset rather than a file named per provider.
const ICON_FILE_NAME: &str = "default.png";

/// `DisplayData$IconUrl` for the catalog entry whose icon asset id is `asset_id`: the address
/// the published catalog addresses that asset's icon at.
///
/// Composed of the catalog's own published parts alone — the static-asset host and the asset's
/// collection and file — and the entry's asset, so it is the same text on every read of one
/// entry, whichever endpoint this emulator is published on, whichever authority the reader
/// dialled and whichever Region the reader signed for. A catalog page a client caches, forwards
/// or compares therefore carries the address the service publishes rather than one of the
/// environment the page was read through.
#[must_use]
pub fn published_icon_url(asset_id: &str) -> String {
    format!("{ICON_ASSET_HOST}/{ICON_ASSET_PREFIX}{asset_id}/{ICON_DIRECTORY}/{ICON_FILE_NAME}")
}

/// The asset id this emulator publishes the icon of the catalog entry `provider_id` under,
/// for an entry whose published asset id the recorded catalog does not name.
///
/// Derived from the entry's own id through the workspace's one mixing of a value a service
/// derives and then puts on the wire (`service_common::stable_hex_id`), so it is stable across
/// reads, restarts and builds, one asset per entry, and in the FORM a published asset id has
/// (16 hex digits). It is an OPAQUE id: nothing authenticates on it, and it names the asset of
/// the entry it was derived from.
#[must_use]
pub fn derived_icon_asset_id(provider_id: &str) -> String {
    ::service_common::stable_hex_id(&[provider_id])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::BUILT_IN_APPLICATION_PROVIDERS;

    /// How many hex digits a published asset id carries.
    ///
    /// SOURCE: recorded behavior — every icon address the recorded catalog publishes carries a
    /// 16 hex-digit asset id (`app-d77638588eff9057`), whatever the entry.
    const ICON_ASSET_ID_HEX_DIGITS: usize = 16;

    /// The query fields a SigV4 query-signed address carries, none of which a published catalog
    /// address may: they would give the address a validity window and make it differ per read.
    const SIGNING_FIELDS: [&str; 6] = [
        "X-Amz-Algorithm",
        "X-Amz-Credential",
        "X-Amz-Date",
        "X-Amz-Expires",
        "X-Amz-SignedHeaders",
        "X-Amz-Signature",
    ];

    /// RULE: the icon address published for one asset is the catalog's own published address of
    /// that asset — the static asset host, the asset segment, the icon collection and the
    /// default image — PLAIN, with no query string, hence no signature and no validity window,
    /// and identical on every read.
    ///
    /// The rows differ along what the rule turns on: which asset is addressed (a recorded id, a
    /// derived one, an id of another length, the empty asset) and how many times the address is
    /// read.
    #[test]
    fn a_published_icon_address_is_the_catalogs_own_and_identical_on_every_read() {
        let assets = [
            "d77638588eff9057",
            "aaaa000000000001",
            "0123456789abcdef",
            "ab",
            "",
        ];
        for asset in assets {
            let case = format!("asset {asset:?}");
            let url = published_icon_url(asset);
            assert_eq!(
                url,
                format!("https://static.global.sso.amazonaws.com/app-{asset}/icons/default.png"),
                "case {case:?}: expected the published address of the entry's own asset, got \
                 {url:?}"
            );
            assert!(
                !url.contains('?'),
                "case {case:?}: a published catalog address carries no query string, got {url:?}"
            );
            for field in SIGNING_FIELDS {
                assert!(
                    !url.contains(field),
                    "case {case:?}: a published catalog address is not signed ({field}), got \
                     {url:?}"
                );
            }
            // Read again, and again: the published address is the same text every time, so a
            // client that stored it or compares two reads sees no change.
            for read in 1..=3 {
                let again = published_icon_url(asset);
                assert_eq!(
                    again, url,
                    "case {case:?}: read {read} must publish the identical address, got \
                     {again:?}"
                );
            }
        }
    }

    /// RULE: every entry of the published catalog publishes an icon under an asset of its own,
    /// at the catalog's published address of that asset.
    ///
    /// The rows are EVERY entry of the catalog, so the rule holds over the whole published set
    /// and not over one row of it: both id forms (`catalog/<Name>` and a service slug), entries
    /// whose published asset id the recorded catalog names and entries it does not.
    #[test]
    fn every_entry_publishes_the_icon_of_its_own_catalog_asset() {
        let mut asset_ids: Vec<String> = Vec::new();
        for provider in BUILT_IN_APPLICATION_PROVIDERS {
            let case = provider.id;
            let asset_id = provider.icon_asset_id();
            assert_eq!(
                asset_id.chars().count(),
                ICON_ASSET_ID_HEX_DIGITS,
                "case {case:?}: an asset id is {ICON_ASSET_ID_HEX_DIGITS} hex digits, got \
                 {asset_id:?}"
            );
            assert!(
                !asset_ids.contains(&asset_id),
                "case {case:?}: every entry is published under an asset of its own, got \
                 {asset_id:?} twice"
            );

            let url = provider.icon_url();
            assert_eq!(
                url,
                published_icon_url(&asset_id),
                "case {case:?}: an entry publishes the address of its own asset, got {url:?}"
            );
            assert!(
                url.contains(&format!("/app-{asset_id}/")),
                "case {case:?}: expected the entry's asset in the address, got {url:?}"
            );
            asset_ids.push(asset_id);
        }
        assert!(
            asset_ids.len() > 1,
            "the catalog must publish more than one icon for this rule to be observable, got {}",
            asset_ids.len()
        );
    }

    /// RULE: the asset id of an entry whose published id the recorded catalog does not name is
    /// derived from that entry's own id — the same one on every call, a different one per
    /// entry, in the form a published asset id has.
    ///
    /// The rows differ along the form of the entry id: both catalog id forms, two ids differing
    /// in one character, and the empty id (which no entry has, so the derivation must still be
    /// total).
    #[test]
    fn a_derived_asset_id_is_the_entrys_own_and_has_the_published_form() {
        let mut derived: Vec<String> = Vec::new();
        for provider_id in [
            "catalog/DuoNetworkGateway",
            "catalog/DuoNetworkGatewaz",
            "glue",
            "custom",
            "",
        ] {
            let asset_id = derived_icon_asset_id(provider_id);
            assert_eq!(
                asset_id.chars().count(),
                ICON_ASSET_ID_HEX_DIGITS,
                "case {provider_id:?}: expected {ICON_ASSET_ID_HEX_DIGITS} hex digits, got \
                 {asset_id:?}"
            );
            assert!(
                asset_id
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                "case {provider_id:?}: a published asset id is lowercase hex, got {asset_id:?}"
            );
            assert_eq!(
                asset_id,
                derived_icon_asset_id(provider_id),
                "case {provider_id:?}: the same entry derives the same asset id"
            );
            assert!(
                !derived.contains(&asset_id),
                "case {provider_id:?}: every entry derives an asset id of its own, got \
                 {asset_id:?} twice"
            );
            derived.push(asset_id);
        }
    }
}
