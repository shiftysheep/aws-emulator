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

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use ::smithy_server_runtime::{http, SignedUrl, SignedUrlRequest, UrlSigner};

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

/// How much of [`ICON_URL_VALIDITY`] an address this emulator already published must have
/// left for it to be published again: half of it, so a portal reading the catalog is always
/// handed an address with a usable window ahead of it, and the address it is handed changes
/// only once that window has been used up rather than once the clock has ticked.
const ICON_URL_REPUBLISH_MARGIN: Duration = Duration::from_secs(60 * 30);

/// The signed addresses this emulator has already published, keyed by the endpoint they were
/// published on and the asset they address.
///
/// A SigV4 query signature covers the instant it was made at, so signing one address twice in
/// two different seconds yields two different URLs — and a read must not change what a later
/// caller sees: the two provider reads report one entry's icon at ONE address, not at a new
/// one per call. So the address published for an asset is kept and published again while it
/// stays usable ([`ICON_URL_REPUBLISH_MARGIN`]). This holds no catalog data and nothing a
/// caller supplied — only the address this emulator has already handed out, which is what
/// makes two reads agree.
///
/// Keyed by the endpoint as well, because the address has to lead back to the endpoint the
/// caller is already talking to and one process can serve more than one emulator; and bounded
/// by [`MAX_PUBLISHED_ICON_URLS`], so it cannot grow with the endpoints a process serves.
static PUBLISHED_ICON_URLS: Mutex<BTreeMap<(String, String), PublishedIconUrl>> =
    Mutex::new(BTreeMap::new());

/// How many published addresses are held at once: one per catalog entry on each of a handful
/// of endpoints, which is every address a single emulator ever publishes. Reaching it means a
/// process has served more endpoints than that, and the held addresses are dropped — the next
/// read then publishes freshly signed ones.
const MAX_PUBLISHED_ICON_URLS: usize = super::BUILT_IN_APPLICATION_PROVIDERS.len() * 8;

/// One address this emulator has published, and the instant its signature stops verifying.
#[derive(Debug, Clone)]
struct PublishedIconUrl {
    /// The URL text, exactly as it was reported.
    url: String,
    /// When the signature on it stops verifying.
    expires_at: SystemTime,
}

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
/// The address is of the emulator that is SERVING the read — the authority is the one this
/// emulator is reached on, which the catalog cannot know — and it is time-limited
/// ([`ICON_URL_VALIDITY`]), so it is signed here rather than stored in the catalog. The
/// address a read reports is nevertheless the SAME one the next read reports: the published
/// address is held ([`PUBLISHED_ICON_URLS`]) and published again while it is still usable,
/// because a signature covers the second it was made in and a read must not change what a
/// later caller sees. The icon the address leads to is the entry's own either way
/// ([`provider_icon`]).
///
/// `None` when the address cannot be signed, which leaves the optional member absent rather
/// than reporting a URL that leads nowhere.
#[must_use]
pub fn provider_icon_url(signer: &UrlSigner, asset_id: &str) -> Option<String> {
    let path = provider_icon_path(asset_id);
    let request = SignedUrlRequest::new(http::Method::GET, ICON_SIGNING_NAME, &path);
    let signed = signer.sign(request, ICON_URL_VALIDITY).ok()?;
    Some(published_icon_url(asset_id, &signed))
}

/// The address this emulator publishes for `asset_id` given `signed`, the address it has just
/// signed for it: the one it published before, while that one has at least
/// [`ICON_URL_REPUBLISH_MARGIN`] left, and otherwise `signed` itself, which becomes the
/// published address from now on.
///
/// The endpoint comes from the freshly signed address, so an emulator reached on another
/// authority publishes an address on ITS authority and never one the caller cannot fetch.
fn published_icon_url(asset_id: &str, signed: &SignedUrl) -> String {
    published_icon_url_at(
        asset_id,
        signed.as_str(),
        signed.expires_at(),
        SystemTime::now(),
    )
}

/// The decision itself, with the instants it turns on given rather than read: `fresh` is the
/// address just signed, `expires_at` when its signature stops verifying, and `now` the instant
/// the read happens at.
fn published_icon_url_at(
    asset_id: &str,
    fresh: &str,
    expires_at: SystemTime,
    now: SystemTime,
) -> String {
    let Some(endpoint) = signed_endpoint(fresh) else {
        return fresh.to_string();
    };
    let key = (endpoint, asset_id.to_string());
    let mut published = PUBLISHED_ICON_URLS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(held) = published.get(&key) {
        let usable = held
            .expires_at
            .duration_since(now)
            .is_ok_and(|left| left >= ICON_URL_REPUBLISH_MARGIN);
        if usable {
            return held.url.clone();
        }
    }
    if published.len() >= MAX_PUBLISHED_ICON_URLS {
        published.clear();
    }
    published.insert(
        key,
        PublishedIconUrl {
            url: fresh.to_string(),
            expires_at,
        },
    );
    fresh.to_string()
}

/// The endpoint `url` addresses — its scheme and authority — or `None` for a URL that names
/// neither, which is no endpoint a published address could be held under.
fn signed_endpoint(url: &str) -> Option<String> {
    let parsed = url.parse::<http::Uri>().ok()?;
    let scheme = parsed.scheme_str()?;
    let authority = parsed.authority()?;
    Some(format!("{scheme}://{authority}"))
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

    /// RULE: the address published for one asset on one endpoint is the SAME address the next
    /// read publishes, while that address is still usable — so a read does not change what a
    /// later caller sees, even though each signature is made in the second it was made in.
    ///
    /// The rows differ along what the rule turns on: how far apart two reads are, which asset
    /// is addressed, which endpoint the emulator is reached on, and how much of the published
    /// address's window is left when it is read again — including each side of the
    /// republishing margin.
    #[test]
    fn one_assets_address_is_published_again_while_it_stays_usable() {
        // Assets of this test's own, because the published addresses are the process's: the
        // rows must not be read against another test's.
        let asset = "aaaa000000000001";
        let other_asset = "aaaa000000000002";
        let signed_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let expires_at = signed_at + ICON_URL_VALIDITY;
        let first = address_signed_as(TEST_ENDPOINT, asset, 1);
        let published = published_icon_url_at(asset, &first, expires_at, signed_at);
        assert_eq!(
            published, first,
            "case \"the first read\": the freshly signed address must be published, got \
             {published:?}"
        );

        // Every row reads the SAME asset with a freshly signed address, at an instant inside
        // the window the published address carries, and must be answered that address.
        for (case, read_at) in [
            ("the same second", signed_at),
            ("a second later", signed_at + Duration::from_secs(1)),
            ("a minute later", signed_at + Duration::from_secs(60)),
            (
                "with exactly the republishing margin left",
                expires_at - ICON_URL_REPUBLISH_MARGIN,
            ),
        ] {
            let fresh = address_signed_as(TEST_ENDPOINT, asset, 2);
            let published = published_icon_url_at(asset, &fresh, expires_at, read_at);
            assert_eq!(
                published, first,
                "case {case:?}: the address already published must be published again, got \
                 {published:?}"
            );
        }

        // Another asset is its own address, and so is the same asset on another endpoint:
        // what is held is one address per asset per endpoint.
        let other = address_signed_as(TEST_ENDPOINT, other_asset, 1);
        let published = published_icon_url_at(other_asset, &other, expires_at, signed_at);
        assert_eq!(
            published, other,
            "case \"another asset\": an asset must be published at its own address, got \
             {published:?}"
        );
        let elsewhere = address_signed_as("https://127.0.0.1:4566", asset, 1);
        let published = published_icon_url_at(asset, &elsewhere, expires_at, signed_at);
        assert_eq!(
            published, elsewhere,
            "case \"another endpoint\": the address must lead back to the endpoint it was \
             signed for, got {published:?}"
        );

        // And once the published address has less than the margin left, the freshly signed one
        // is published instead, so a caller is never handed an address about to expire. A
        // freshly signed address carries a fresh window, as the signer gives it.
        let fresh = address_signed_as(TEST_ENDPOINT, asset, 3);
        let read_at = expires_at - ICON_URL_REPUBLISH_MARGIN + Duration::from_secs(1);
        let refreshed_expiry = read_at + ICON_URL_VALIDITY;
        let published = published_icon_url_at(asset, &fresh, refreshed_expiry, read_at);
        assert_eq!(
            published, fresh,
            "case \"one second past the republishing margin\": expected the freshly signed \
             address, got {published:?}"
        );
        // Which is then the address published from then on.
        let later = address_signed_as(TEST_ENDPOINT, asset, 4);
        let published = published_icon_url_at(asset, &later, refreshed_expiry, read_at);
        assert_eq!(
            published, fresh,
            "case \"after republishing\": the newly published address must be the one published \
             again, got {published:?}"
        );
    }

    /// The endpoint the rows above are published on.
    const TEST_ENDPOINT: &str = "https://emulator.invalid";

    /// One signed address of `asset_id` on `endpoint`, in the shape the signer writes: the
    /// asset's own path with a signed query, whose signature differs per `signature` — which
    /// is what makes two signings of one address two different URLs.
    fn address_signed_as(endpoint: &str, asset_id: &str, signature: u8) -> String {
        format!(
            "{endpoint}{}?X-Amz-Signature={signature:064}",
            provider_icon_path(asset_id)
        )
    }

    /// RULE: a URL naming no endpoint is published as it is — nothing is held under an
    /// endpoint that cannot be read, so no caller is handed another endpoint's address.
    #[test]
    fn an_address_naming_no_endpoint_is_published_as_it_is() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for case in ["/applicationProviders/app-x/icons/default.png", "", "::::"] {
            let published =
                published_icon_url_at("aaaa000000000003", case, now + ICON_URL_VALIDITY, now);
            assert_eq!(
                published, case,
                "case {case:?}: expected the address itself, got {published:?}"
            );
        }
    }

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
