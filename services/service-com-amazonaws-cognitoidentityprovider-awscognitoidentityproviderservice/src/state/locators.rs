// SPDX-License-Identifier: CC0-1.0

//! The locators this service publishes for a client to fetch later: the hosted UI
//! (classic) logo and style sheet of a level of a user pool.
//!
//! Each one is paired with the route that serves it (`crate::service`), so a
//! locator this service hands out and the request a client then makes with it
//! cannot drift, and this emulator answers the published path whichever authority
//! the locator carries. Both the LOGO and the STYLE SHEET locator address a
//! document this process serves itself, so both name an endpoint of this
//! emulator: the one the request being answered reached
//! ([`reached_endpoint_authority`]), and the authority the pool's hosted UI is
//! served on ([`UserPool::hosted_ui_asset_authority`]) only for a caller that
//! reached no endpoint of this emulator at all. The pre-signed upload
//! address of a user import job's CSV file is a locator of the OBJECT STORE
//! rather than of this endpoint, so it lives beside the file it addresses
//! (`crate::state::user_import_upload`).

/// The path segment under a user pool's level that the classic hosted UI serves
/// its logo image on. Shared by the locator [`hosted_logo_url`] hands out and by
/// the route that serves it (`crate::service`), so the two cannot drift.
pub const HOSTED_LOGO_FILE: &str = "assets/login_logo.png";

/// Where a client fetches the logo image stored for `client_id` of
/// `user_pool_id`: `UICustomizationType.ImageUrl`, "A URL path to the hosted
/// logo image of your UI customization".
///
/// A URL a BROWSER then fetches, so it is rooted at the endpoint of this
/// emulator the request being served reached
/// ([`reached_endpoint_authority`]) — this emulator serves the stored bytes on
/// that same path itself (see `crate::service`), so the locator leads back to
/// where the caller is already talking. A caller that resolves AWS's own
/// hostnames reaches no endpoint of this emulator and is published the
/// authority the POOL's hosted UI is served on
/// ([`UserPool::hosted_ui_asset_authority`]) instead, there being no address of
/// this emulator to hand such a caller
/// ([`UserPool::to_ui_customization_type`] chooses between the two for both
/// locators).
///
/// `asset_host` is taken only when it LOOKS like a `host[:port]`, so no locator
/// is published with an empty or invented authority.
pub fn hosted_logo_url(asset_host: &str, user_pool_id: &str, client_id: &str) -> Option<String> {
    is_host_shaped(asset_host)
        .then(|| format!("https://{asset_host}/{user_pool_id}/{client_id}/{HOSTED_LOGO_FILE}"))
}

/// The path segment under a level's CSS VERSION that the classic hosted UI
/// serves its stored stylesheet on. Shared by the locator [`hosted_css_url`]
/// hands out and by the route that serves it (`crate::service`), so the two
/// cannot drift.
pub const HOSTED_CSS_FILE: &str = "assets/CSS/custom-css.css";

/// Where a client fetches the CSS document stored for `client_id` of
/// `user_pool_id` at version `css_version`: the `CSSUrl` every answer that
/// renders a hosted UI customization reports beside the `CSSVersion` it is
/// published under, a WRITE of the branding and a READ of it alike.
///
/// The stylesheet is published per pool, per app client and per CSS version,
/// rooted at the authority the answered request reached — which is what
/// `asset_host` carries here
/// ([`UserPool::to_ui_customization_type`] hands it the endpoint of this
/// emulator the caller is already talking to, and the authority the pool's
/// hosted UI is served on only for a caller that reached no endpoint of this
/// emulator at all). This
/// emulator serves the document on that same path (see
/// `crate::service`), which is claimed by the PATH alone, so a client that
/// follows the locator reads the stored document there. Every segment is a value
/// read off the STORED record, the version included: it is the one the document
/// being answered is stored under, so the locator an answer publishes locates the
/// very document that answer rendered and a client needs nothing substituted into
/// it.
///
/// `asset_host` is taken only when it LOOKS like a `host[:port]`, so no locator
/// is published with an empty or invented authority, and `css_version` only when
/// it has the form of a version this service mints, so no path segment is
/// published that the route serving it would not resolve.
pub fn hosted_css_url(
    asset_host: &str,
    user_pool_id: &str,
    client_id: &str,
    css_version: &str,
) -> Option<String> {
    if !is_css_version_shaped(css_version) {
        return None;
    }
    is_host_shaped(asset_host).then(|| {
        format!("https://{asset_host}/{user_pool_id}/{client_id}/{css_version}/{HOSTED_CSS_FILE}")
    })
}

/// Whether `candidate` has the form of a `CSSVersionType` value this service
/// mints ([`version_stamp`]): a non-empty run of digits, which is what the CSS
/// locator carries as a path segment.
pub fn is_css_version_shaped(candidate: &str) -> bool {
    !candidate.is_empty()
        && candidate.len() <= 64
        && candidate.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `host` is a non-empty `host[:port]` a locator may be rooted at.
///
/// The workspace's one reading of that question
/// ([`::service_common::data_plane_addressing::is_host_shaped`]), so a locator this service
/// publishes is rooted at every address form this emulator is reached at — an IPv6 literal,
/// which RFC 3986 brackets, included — and the readings of which host a request reached
/// ([`reached_endpoint_authority`]) and of which host a locator may name cannot disagree.
fn is_host_shaped(host: &str) -> bool {
    ::service_common::data_plane_addressing::is_host_shaped(host)
}
