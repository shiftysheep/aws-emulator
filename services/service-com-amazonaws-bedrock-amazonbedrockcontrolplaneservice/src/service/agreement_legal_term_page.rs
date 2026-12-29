// SPDX-License-Identifier: CC0-1.0

//! The ROUTE that answers at the address an agreement offer publishes for its LEGAL TERM.
//!
//! `LegalTerm$url` is an address a client dereferences — a client that shows or archives the
//! contract before calling `CreateFoundationModelAgreement` fetches it — so this emulator
//! publishes it on its own endpoint ([`crate::state::legal_term_document_path`]); this module
//! is the other half of that address: the claim that says a fetch of it is this service's to
//! answer, and the answer itself.
//!
//! The fetch carries no credential and names no modelled operation: the document is opened by
//! whatever browser, probe or test holds the address, exactly as AWS serves the contract off
//! the marketplace's own document host. So the claim is on the PATH this service itself
//! minted, and the answer is a web page rather than a modelled API envelope. That path is a
//! CAPABILITY rather than a shape: it carries the authenticator this process minted for the
//! document ([`crate::state::addresses_legal_term_document`] verifies it before anything is
//! served), so an address a caller assembled out of this plane's layout is claimed by nobody
//! and answered by nothing. Nothing account-specific is behind it either — the contract is
//! published for the KIND of offer, and every caller that can list the offers is handed its
//! address.

use aws_smithy_runtime_api::http::{Response as RtResponse, StatusCode};
use smithy_server_runtime::http;

/// Whether `parts` addresses the legal-term document, for a request that resolved no routing
/// key of its own: a `GET` (or the `HEAD` that asks only what is there) of exactly the path
/// [`crate::state::legal_term_document_path`] mints, authenticator and all.
pub fn claimed(parts: &http::request::Parts) -> bool {
    if parts.method != http::Method::GET && parts.method != http::Method::HEAD {
        return false;
    }
    crate::state::addresses_legal_term_document(&parts.uri.to_string())
}

/// The document a fetch of `req` serves, or `None` when `req` addresses no document of this
/// service — which leaves the request to the answer it would otherwise get.
///
/// The authenticator the address carries is verified first
/// ([`crate::state::addresses_legal_term_document`]), so only an address this service published,
/// for this document, inside the window the capability still answers in is answered at all;
/// everything else leaves this seam as it found it ([`tests`] drives that at this seam).
///
/// A READ of published data: the document restates the term every offer of this control plane
/// is made on, so fetching it changes nothing a later caller sees.
pub fn answer(req: &aws_smithy_runtime_api::http::Request) -> Option<RtResponse> {
    let body_wanted = match req.method() {
        "GET" => true,
        "HEAD" => false,
        _ => return None,
    };
    if !crate::state::addresses_legal_term_document(req.uri()) {
        return None;
    }
    let document = crate::state::legal_term_document().into_bytes();
    let length = document.len();
    let body = if body_wanted { document } else { Vec::new() };
    let mut response = RtResponse::new(
        StatusCode::try_from(200).ok()?,
        ::aws_smithy_types::body::SdkBody::from(body),
    );
    let headers = response.headers_mut();
    headers.insert(
        "content-type",
        crate::state::LEGAL_TERM_DOCUMENT_MEDIA_TYPE.to_string(),
    );
    // The size of the document itself, which is what a `HEAD` of it reports with no body.
    headers.insert("content-length", length.to_string());
    // Served from this emulator's own origin, so the type it announces is the only type it
    // may be treated as.
    headers.insert("x-content-type-options", "nosniff");
    Some(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_types::body::SdkBody;

    /// One fetch of `path` by `method`, as a client holding an address sends one: no
    /// credential, no target header, no modelled operation named.
    fn fetch(method: &str, path: &str) -> aws_smithy_runtime_api::http::Request {
        let mut req = aws_smithy_runtime_api::http::Request::new(SdkBody::empty());
        req.set_uri(path.to_string()).expect("the test URI is valid");
        req.set_method(method).expect("the test method is valid");
        req
    }

    /// The segments of the published path: the reserved namespace, this plane, the
    /// authenticator and the document's own name.
    fn published_segments(path: &str) -> (String, String, String, String) {
        let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        let at = |index: usize| segments.get(index).copied().unwrap_or_default().to_string();
        (at(0), at(1), at(2), at(3))
    }

    /// RULE: this seam answers the document ONLY at an address this process published for it.
    /// The capability the path carries is verified before anything is served, so an address
    /// assembled out of this plane's layout, one carrying an authenticator this process did not
    /// mint, one naming a path below the document and one of another plane are each answered by
    /// NOTHING — and so is a method a document fetch is not made with, whatever the path.
    ///
    /// The rows that need this process's own secret to mint — an authenticator minted for
    /// another document, and one minted in a window the capability no longer answers in — are
    /// driven where that secret is reachable
    /// (`crate::state::agreement_legal_term`'s own unit tests), over the same one verification
    /// this seam calls.
    #[test]
    fn only_the_published_address_is_answered_with_the_document() {
        let published = crate::state::legal_term_document_path();
        let (namespace, plane, minted, file) = published_segments(&published);
        let forged = minted.replacen(['0', 'a'], "1", 1);
        // (case, the method, the path the fetch carries, whether the document is served)
        let rows: &[(&str, &str, String, bool)] = &[
            ("the published address", "GET", published.clone(), true),
            ("the published address, asked what is there", "HEAD", published.clone(), true),
            (
                "the published address in absolute form",
                "GET",
                format!("https://127.0.0.1:9297{published}"),
                true,
            ),
            (
                "an authenticator this process did not mint",
                "GET",
                format!("/{namespace}/{plane}/{forged}/{file}"),
                false,
            ),
            (
                "no authenticator at all",
                "GET",
                format!("/{namespace}/{plane}/{file}"),
                false,
            ),
            (
                "the document's own name where the authenticator belongs",
                "GET",
                format!("/{namespace}/{plane}/{file}/{file}"),
                false,
            ),
            ("a path below the document", "GET", format!("{published}/appendix"), false),
            (
                "the published authenticator on another plane",
                "GET",
                format!("/{namespace}/another-plane/{minted}/{file}"),
                false,
            ),
            (
                "the published address outside the reserved namespace",
                "GET",
                format!("/{plane}/{minted}/{file}"),
                false,
            ),
            ("a modelled control-plane route", "GET", "/foundation-models".to_string(), false),
            ("the published address, written to", "PUT", published.clone(), false),
            ("the published address, posted to", "POST", published, false),
        ];
        for (case, method, path, served) in rows {
            let answered = answer(&fetch(method, path));
            assert_eq!(
                answered.is_some(),
                *served,
                "case {case:?}: expected the document to be served: {served:?}, got {:?}",
                answered.map(|response| response.status().as_u16())
            );
        }
    }
}
