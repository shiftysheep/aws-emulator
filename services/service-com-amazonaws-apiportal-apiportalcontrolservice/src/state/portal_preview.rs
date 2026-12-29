// SPDX-License-Identifier: CC0-1.0

//! A portal's PREVIEW: the address this emulator publishes for it, the route that answers
//! there, and the page a fetch of that address renders.
//!
//! `CreatePortalPreview` "starts building a preview of the portal's current content. Use
//! GetPortal to check the preview status and get the preview URL"
//! (`smithy_query(query="doc", shape="CreatePortalPreview")`), and a finished build reports
//! `Preview$previewUrl`, "the URL to view the preview". That URL is one the caller FOLLOWS,
//! so it has to lead back to this emulator: AWS serves a portal on a host of its own, which
//! this process neither owns nor answers on, and a caller that followed such an address
//! would leave the emulator altogether.
//!
//! So the address is the endpoint the reader is already talking to
//! (`::smithy_server_runtime::OperationContext::endpoint`, "the base URL a later request
//! addresses") plus the path this module lays out, under the reserved namespace every
//! emulator-served plane is addressed in
//! (`::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`), with the PORTAL's
//! own id as the segment that says which preview it is — and `crate::service` SERVES exactly
//! that path from the stored portal.
//!
//! One function mints the URL ([`portal_preview_url`]) and one reads the path back
//! ([`portal_preview_route`]), so what a response advertises and what this service answers
//! cannot drift apart.

use super::Portal;

/// The segment that names this service's portal-preview plane, behind the reserved
/// namespace segment: `/_aws/apiportal-portal-preview/{portalId}`.
///
/// Shared by the URL a portal's preview reports and by the route that serves it, so the
/// address this service publishes is the address it answers on.
pub const PORTAL_PREVIEW_PLANE: &str = "apiportal-portal-preview";

/// The request path the preview of `portal_id` is served at.
///
/// The namespace segment and the split into segments are
/// `::service_common::data_plane_addressing`'s, so this plane is addressed the way every
/// other emulator-served plane is. A `PortalId` is admitted only by `^[a-z0-9]+$` (the model
/// enforces it at the request boundary), so every character it can carry is already a path
/// character and the id needs no escaping.
#[must_use]
pub fn portal_preview_path(portal_id: &str) -> String {
    format!(
        "/{}/{PORTAL_PREVIEW_PLANE}/{portal_id}",
        ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE
    )
}

/// Where a client reaches the preview of `portal_id`: the endpoint THIS emulator is served
/// at (`endpoint_base`) followed by that preview's own path.
///
/// The host is never one of AWS's own names — a URL a caller is told to follow has to lead
/// back to where that caller is already talking — and the per-portal part is the portal's
/// own id, so each portal has a preview address of its own.
#[must_use]
pub fn portal_preview_url(endpoint_base: &str, portal_id: &str) -> String {
    format!(
        "{}{}",
        endpoint_base.trim_end_matches('/'),
        portal_preview_path(portal_id)
    )
}

/// The portal whose preview a request `uri` addresses, for a path of the form
/// [`portal_preview_path`] mints, and `None` for every other path.
///
/// The inverse of the minting above, read through the shared addressing module, so a URL
/// this service published resolves back to the portal behind it. A trailing `/` is the same
/// address (that is how a browser normalises a bare path), and nothing below the portal's
/// own segment is this route: the preview is one page, not a path space.
#[must_use]
pub fn portal_preview_route(uri: &str) -> Option<&str> {
    use ::service_common::data_plane_addressing::{first_segment, EMULATOR_PATH_NAMESPACE};
    // The PATH of the request target, whether it arrived in origin form (`/a/b?q`) or in
    // absolute form (`https://host/a/b?q`), read through the tree's one reading of that
    // split (`service_common::request_path`).
    let path = ::service_common::request_path(uri);
    let (namespace, rest) = first_segment(path)?;
    if namespace != EMULATOR_PATH_NAMESPACE {
        return None;
    }
    let (plane, rest) = first_segment(rest)?;
    if plane != PORTAL_PREVIEW_PLANE {
        return None;
    }
    let (portal_id, below) = first_segment(rest)?;
    (!portal_id.is_empty() && below == "/").then_some(portal_id)
}

/// The media type a portal preview is served as: a web page, served from this emulator's
/// own origin.
pub const PORTAL_PREVIEW_MEDIA_TYPE: &str = "text/html; charset=utf-8";

/// The page a fetch of a portal's preview address renders: the portal's content as the
/// store holds it right now — its display name, its description, and the products it
/// includes documentation for.
///
/// Every value comes from the stored record, so the preview a caller opens cannot disagree
/// with what `GetPortal` reports about the same portal. The display name, the description
/// and the colours are caller-supplied strings, so they are written into the document
/// through the HTML escaping of the `html-escape` crate rather than inlined.
#[must_use]
pub fn portal_preview_page(portal: &Portal) -> String {
    let content = &portal.portal_content;
    let colors = &content.theme.custom_colors;
    let products = portal
        .included_product_arns
        .iter()
        .map(|arn| format!("<li>{}</li>\n", escaped(arn)))
        .collect::<String>();
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <title>{name}</title>\n</head>\n\
         <body style=\"background-color:{background};color:{text}\">\n\
         <h1 style=\"background-color:{header}\">{name}</h1>\n\
         <p>{description}</p>\n<dl>\n<dt>Portal</dt><dd>{id}</dd>\n</dl>\n\
         <h2>Products</h2>\n<ul>\n{products}</ul>\n</body>\n</html>\n",
        name = escaped(&content.display_name),
        description = escaped(content.description.as_deref().unwrap_or_default()),
        id = escaped(&portal.portal_id),
        background = escaped(&colors.background_color),
        text = escaped(&colors.text_color),
        header = escaped(&colors.header_color),
    )
}

/// The page a fetch of a preview address this emulator holds no portal for renders: a
/// portal that was never created, or one that has since been deleted.
#[must_use]
pub fn portal_preview_not_found_page() -> String {
    "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
     <title>API Portal preview</title>\n</head>\n<body>\n\
     <h1>No such portal preview</h1>\n</body>\n</html>\n"
        .to_string()
}

/// The page a fetch of the preview of a portal whose build has NOT finished renders: the
/// build this emulator reports as `PREVIEW_IN_PROGRESS`, which has no page to show yet.
#[must_use]
pub fn portal_preview_not_ready_page() -> String {
    "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
     <title>API Portal preview</title>\n</head>\n<body>\n\
     <h1>This portal preview is still being built</h1>\n</body>\n</html>\n"
        .to_string()
}

/// `value` as text inside an HTML element: the `html-escape` crate's own escaping, so no
/// stored string can open or close an element of the page it is written into.
fn escaped(value: &str) -> String {
    ::html_escape::encode_safe(value).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the address a portal's preview is published at is the endpoint the reader is
    /// talking to plus the portal's own path, and that path reads back as exactly the
    /// portal it names — so what a response advertises is what this service answers.
    ///
    /// The rows span the bases an emulator reports and the ids a portal carries, and then
    /// the paths that are NO preview route: another plane, another namespace, no portal
    /// segment at all, and a path BELOW the preview's own.
    #[test]
    fn a_published_preview_address_reads_back_as_the_portal_it_names() {
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback endpoint", "https://127.0.0.1:9297", "pt00000001"),
            (
                "an endpoint with a trailing slash",
                "https://127.0.0.1:9297/",
                "pt0000000a",
            ),
            (
                "an emulator served under a name",
                "https://emulator.example.test:39355",
                "pt0000ffff",
            ),
        ];
        for (case, endpoint_base, portal_id) in rows {
            let url = portal_preview_url(endpoint_base, portal_id);
            assert_eq!(
                url,
                format!(
                    "{}{}",
                    endpoint_base.trim_end_matches('/'),
                    portal_preview_path(portal_id)
                ),
                "case {case:?}: the preview URL must be this emulator's endpoint plus the \
                 preview path, got {url:?}"
            );
            assert_eq!(
                portal_preview_route(&url),
                Some(*portal_id),
                "case {case:?}: {url:?} must read back as the portal it names"
            );
            assert_eq!(
                portal_preview_route(&portal_preview_path(portal_id)),
                Some(*portal_id),
                "case {case:?}: the origin-form path must read back as the portal it names"
            );
        }

        let namespace = ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE;
        for (case, path) in [
            ("another plane", format!("/{namespace}/another-plane/pt00000001")),
            ("another namespace", "/portals/pt00000001".to_string()),
            ("no portal segment", format!("/{namespace}/{PORTAL_PREVIEW_PLANE}")),
            (
                "a path below the preview",
                format!("/{namespace}/{PORTAL_PREVIEW_PLANE}/pt00000001/assets/logo.png"),
            ),
        ] {            assert_eq!(
                portal_preview_route(&path),
                None,
                "case {case:?}: {path:?} must address no portal preview"
            );
        }
    }
}
