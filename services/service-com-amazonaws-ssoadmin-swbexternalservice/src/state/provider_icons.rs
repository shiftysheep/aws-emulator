// SPDX-License-Identifier: CC0-1.0

//! The portal ICON of an application-provider catalog entry: the address the two provider
//! reads publish it at, and the image this emulator serves there.
//!
//! `DisplayData$IconUrl` is "a URL that points to an icon that represents the application
//! provider" — not a label but an absolute address a portal FETCHES next, to render the
//! provider's tile. An address a reporting operation hands a client is only usable if it leads
//! back to the endpoint that client is already talking to, so the icon of a catalog entry is
//! addressed on THIS emulator's own base URL, at a path built from the entry's own published
//! asset ([`provider_icon_path`]), SigV4 query-signed through the emulator's own signer
//! ([`provider_icon_url`]) — and this emulator serves the image there
//! (`crate::service::provider_icon`, over [`provider_icon`]).
//!
//! Two consequences, and they are the reason the composition lives here rather than in a
//! handler:
//!
//! * the catalog stores no absolute address for an entry at all: the authority is whatever this
//!   emulator is reached on at the moment of the read, which the catalog cannot know, and the
//!   per-entry part is the entry's own asset
//!   ([`crate::state::BuiltInApplicationProvider::icon_asset_id`]), so no entry can be published
//!   under another's asset and no entry can name an address this emulator does not answer on;
//! * the asset segment is the only part of one entry's address that differs from another's, so
//!   the address a read hands out and the image the fetch of it is served are decided by the
//!   same catalog data ([`provider_icon`]), which is what keeps the two from drifting apart.
//!
//! The address is signed, so the framework verifies the fetch of it — its signature and the
//! window the signer wrote — before the serving route runs. WHICH image it then leads to is
//! decided by the catalog: an asset no entry is published under is served nothing.

use std::time::Duration;

use ::smithy_server_runtime::{http, SignedUrlRequest, UrlSigner};

/// The signing name this service's requests are signed under, which an address on this
/// emulator's base URL is signed with so the router resolves it back to this service (the
/// model's `sigv4Name`/`endpointPrefix`, `smithy_query(query="service_info")`).
pub const ICON_SIGNING_NAME: &str = "sso";

/// The media type the icon is served as, and the format the shared renderer writes: a PNG,
/// which is what the `.png` address names
/// (`service_common::record_identicon::IDENTICON_MEDIA_TYPE`).
pub const ICON_MEDIA_TYPE: &str = ::service_common::record_identicon::IDENTICON_MEDIA_TYPE;

/// The first path segment of every icon address: the catalog the entry whose icon it is
/// belongs to.
const ICON_PATH_ROOT: &str = "applicationProviders";

/// The first part of the asset segment of an icon address: this prefix followed by the
/// catalog entry's own asset id, which is the only part of the address that differs between
/// two entries.
///
/// SOURCE: recorded behavior — the published catalog addresses an entry's icon under an asset
/// segment spelled this way (`app-d77638588eff9057`), so the entry's asset is published under
/// the same spelling here.
const ICON_ASSET_PREFIX: &str = "app-";

/// The collection segment under an asset: the icons that asset publishes.
const ICON_DIRECTORY: &str = "icons";

/// WHICH icon of the asset is published: the asset publishes one icon, so it is the default
/// image OF that asset rather than a file named per provider.
const ICON_FILE_NAME: &str = "default.png";

/// How long the signed address of a catalog entry's icon stays valid.
///
/// The service documents no validity for a provider icon, so this one is the emulator's
/// CHOICE: long enough for a portal that read a page of the catalog to fetch every tile's icon
/// on it (and to re-render the page it cached), short enough that an address copied out of one
/// response does not stay fetchable indefinitely.
const ICON_URL_VALIDITY: Duration = Duration::from_secs(60 * 60);

/// The path this emulator serves the icon of the catalog entry whose asset is `asset_id` at,
/// decoded, as the signer takes it.
///
/// The ONE statement of that layout: [`provider_icon_url`] signs this path and
/// [`icon_asset_in_path`] reads it back, so an address handed out and an address served cannot
/// drift apart. The asset id is placed in the path as written, which is a round trip because a
/// published asset id is hex digits ([`derived_icon_asset_id`] and the recorded ids the catalog
/// carries), and so is one path segment carrying no character a URL encodes.
#[must_use]
pub fn provider_icon_path(asset_id: &str) -> String {
    format!("/{ICON_PATH_ROOT}/{ICON_ASSET_PREFIX}{asset_id}/{ICON_DIRECTORY}/{ICON_FILE_NAME}")
}

/// The icon ASSET `segments` addresses — the decoded path segments of a request, in order — or
/// `None` when the path is not an icon address at all.
///
/// Only the layout [`provider_icon_path`] writes is read back; WHICH entry an asset belongs to,
/// and whether any does, is decided by the catalog ([`provider_icon`]) rather than by the path
/// text.
#[must_use]
pub fn icon_asset_in_path(segments: &[String]) -> Option<&str> {
    match segments {
        [root, asset, directory, file]
            if root == ICON_PATH_ROOT && directory == ICON_DIRECTORY && file == ICON_FILE_NAME =>
        {
            asset.strip_prefix(ICON_ASSET_PREFIX)
        }
        _ => None,
    }
}

/// `DisplayData$IconUrl` for the catalog entry whose icon asset id is `asset_id`: the signed
/// address of [`provider_icon_path`] on this emulator's base URL.
///
/// Signed per read rather than stored, because it is a TIME-LIMITED address
/// ([`ICON_URL_VALIDITY`]) of the emulator that is serving it: the authority is the one this
/// emulator is reached on when the read happens, which the catalog cannot know, and the window
/// has to start at the read rather than at whenever the catalog was written. The icon the
/// address leads to is the entry's own either way ([`provider_icon`]).
///
/// `None` when the address cannot be signed, which leaves the optional member absent rather
/// than reporting a URL that leads nowhere.
#[must_use]
pub fn provider_icon_url(signer: &UrlSigner, asset_id: &str) -> Option<String> {
    let path = provider_icon_path(asset_id);
    let request = SignedUrlRequest::new(http::Method::GET, ICON_SIGNING_NAME, &path);
    signer
        .sign(request, ICON_URL_VALIDITY)
        .ok()
        .map(|url| url.as_str().to_string())
}

/// The asset id this emulator publishes the icon of the catalog entry `provider_id` under,
/// for an entry whose published asset id the recorded catalog does not name.
///
/// Derived from the entry's own id through the workspace's one mixing of a value a service
/// derives and then puts on the wire (`service_common::stable_hex_id`), so it is stable across
/// reads, restarts and builds, one asset per entry, and in the FORM a published asset id has
/// (16 hex digits). It is an OPAQUE id: nothing authenticates on it, and the image it leads to
/// is the one the catalog entry it belongs to publishes.
#[must_use]
pub fn derived_icon_asset_id(provider_id: &str) -> String {
    ::service_common::stable_hex_id(&[provider_id])
}

/// The icon image the address of `asset_id` leads to, or `None` when this emulator publishes
/// no icon under that asset — which is what the serving route answers "nothing here" for.
///
/// Read through the catalog the two provider reads report, so an address is served an image
/// exactly while the catalog publishes the entry it belongs to, and the image is rendered from
/// the entry's own id rather than from the requested text.
///
/// The image itself is the one every service that publishes a picture of a record it holds no
/// uploaded bytes for serves (`service_common::record_identicon`), derived from the entry's own
/// id: the catalog needs no image file beside it, two entries cannot share an icon, and nothing
/// about the image depends on the request or the clock.
#[must_use]
pub fn provider_icon(asset_id: &str) -> Option<Vec<u8>> {
    let provider = super::provider_published_under_icon_asset(asset_id)?;
    ::service_common::record_identicon::identicon_png(provider.id)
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

    /// The first eight bytes of every PNG file, which is what the `.png` address serves.
    const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

    /// RULE: every entry of the published catalog publishes an icon under an asset of its own,
    /// at the path this emulator serves that asset's icon at — and the fetch of that path is
    /// served the entry's own image.
    ///
    /// The rows are EVERY entry of the catalog, so the rule holds over the whole published set
    /// and not over one row of it: both id forms (`catalog/<Name>` and a service slug), entries
    /// whose published asset id the recorded catalog names and entries it does not.
    #[test]
    fn every_entry_is_served_the_icon_of_its_own_catalog_asset() {
        let mut asset_ids: Vec<String> = Vec::new();
        let mut images: Vec<Vec<u8>> = Vec::new();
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

            // The path the address names, and the asset it is read back as: one layout, two
            // directions.
            let path = provider_icon_path(&asset_id);
            assert_eq!(
                path,
                format!("/applicationProviders/app-{asset_id}/icons/default.png"),
                "case {case:?}: expected the path of the entry's own asset, got {path:?}"
            );
            let segments: Vec<String> = path
                .trim_start_matches('/')
                .split('/')
                .map(str::to_string)
                .collect();
            assert_eq!(
                icon_asset_in_path(&segments),
                Some(asset_id.as_str()),
                "case {case:?}: the address of an asset must read back as that asset, got \
                 {path:?}"
            );

            // And the fetch of it is served THIS entry's image.
            let image = provider_icon(&asset_id)
                .unwrap_or_else(|| panic!("case {case:?}: expected an image at {path:?}"));
            assert!(
                image.starts_with(&PNG_SIGNATURE),
                "case {case:?}: expected PNG bytes, got {} bytes starting {:?}",
                image.len(),
                image.get(..PNG_SIGNATURE.len())
            );
            assert!(
                !images.contains(&image),
                "case {case:?}: every entry is served an image of its own, got the same bytes \
                 twice"
            );
            asset_ids.push(asset_id);
            images.push(image);
        }
        assert!(
            asset_ids.len() > 1,
            "the catalog must publish more than one icon for this rule to be observable, got {}",
            asset_ids.len()
        );
    }

    /// RULE: an asset no catalog entry is published under is served nothing, and neither is a
    /// path this emulator never handed out.
    ///
    /// The rows differ along how a request can miss: an asset id of the published form that no
    /// entry carries, the asset segment without its prefix, a path whose collection or file
    /// segment is another, a path with too few and with too many segments, and the empty asset.
    #[test]
    fn an_address_this_catalog_did_not_publish_is_served_nothing() {
        for asset_id in ["", "0000000000000000", "not-an-asset"] {
            assert!(
                provider_icon(asset_id).is_none(),
                "case {asset_id:?}: no entry is published under this asset, so nothing may be \
                 served for it"
            );
        }

        let published = BUILT_IN_APPLICATION_PROVIDERS
            .first()
            .expect("the catalog publishes at least one entry")
            .icon_asset_id();
        for segments in [
            vec!["applicationProviders", "app-", "icons", "default.png"],
            vec![
                "applicationProviders",
                published.as_str(),
                "icons",
                "default.png",
            ],
            vec!["applications", "app-x", "icons", "default.png"],
            vec!["applicationProviders", "app-x", "images", "default.png"],
            vec!["applicationProviders", "app-x", "icons", "icon.png"],
            vec!["applicationProviders", "app-x", "icons"],
            vec!["applicationProviders", "app-x", "icons", "default.png", "x"],
        ] {
            let owned: Vec<String> = segments.iter().map(|s| (*s).to_string()).collect();
            let read = icon_asset_in_path(&owned);
            let published_asset = read.and_then(provider_icon);
            assert!(
                published_asset.is_none(),
                "case {segments:?}: this is not an address the catalog published, got an image \
                 for asset {read:?}"
            );
        }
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
