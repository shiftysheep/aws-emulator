// SPDX-License-Identifier: CC0-1.0

//! The HEADER NAMES a published CACHE policy lists, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The rule under test: a policy Amazon Web Services published is AWS's OWN configuration
//! document, which every read of it serves back as it stands — so each header name it lists
//! carries the SPELLING the published catalogue states for that policy, never one this service
//! normalised. The spellings are not uniform across the catalogue: the Amplify family states its
//! cache-key headers in the canonical casing of an HTTP field name (`Authorization`,
//! `CloudFront-Viewer-Country`, `Host`, `Accept`, `RSC`, `X-Amplify-Dpl`), while the older
//! entries state them in the normalised lower case (`origin`,
//! `access-control-request-headers`) — which is exactly why no read may rewrite either one.
//!
//! The rows differ along what the rule generalises over: the casing the entry publishes
//! (canonical and normalised), the length of the list (one name, a few, six), the Amplify
//! generation that states it (the original and the revised `-V2` form) and the reader the list is
//! read back through (the listing of the whole catalogue and the single-policy read). The
//! spelled-out table below covers entries the issue that prompted this suite did not cite. The
//! published ORIGIN REQUEST policies, whose every entry states its headers in the normalised
//! form, are [`crate::published_policy_header_names_are_normalised`]'s.
//!
//! Source of the table: the CloudFront Developer Guide's list of managed cache policies ("Using
//! the managed cache policies") and the catalogue a recorded `GetCachePolicy` answers with, which
//! state each policy's name and the headers it names; the model carries no list of them
//! (`smithy_query(query="shape",shape="CachePolicyType")` admits only the two type values).
//!
//! The wire harness is the one [`crate::distribution_lifecycle`] builds.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::MANAGED_CACHE_POLICIES;
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, Answer, Node, API_VERSION};

/// A `GET` of `path` under this service's API version, with `query` appended verbatim.
///
/// `pub(crate)`: the two published catalogues that name headers are read the same way, so the
/// origin-request suite beside this one calls it rather than copying it.
pub(crate) async fn get_listing(router: &MultiServiceRouter, path: &str, query: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/{path}{query}"),
        None,
        None,
    )
    .await
}

/// Every header name an answer carries, wherever it sits in the document: the `Name` entries
/// of every `HeadersConfig` the answer serialises, in document order.
pub(crate) fn header_names(answer: &Answer) -> Vec<String> {
    let mut found = Vec::new();
    collect_header_names(answer.root(), &mut found);
    found
}

/// Walk `node`, pushing the `Name` entries of every `HeadersConfig` beneath it onto `found`.
fn collect_header_names(node: &Node, found: &mut Vec<String>) {
    if node.name() == "HeadersConfig" {
        if let Some(items) = node.at("Headers/Items") {
            found.extend(
                items
                    .children_named("Name")
                    .into_iter()
                    .map(|name| name.text().to_string()),
            );
        }
        return;
    }
    for child in &node.children {
        collect_header_names(child, found);
    }
}

/// Whether `name` is a well-formed HTTP field name: a non-empty run of the token characters a
/// field name is written with, which is the only constraint one carries — the model constrains
/// none (`smithy_query(query="shape",shape="CachePolicyHeadersConfig")`).
pub(crate) fn is_field_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c))
}

/// One spelled-out row: the published policy's name and the headers it names, in the order and
/// the SPELLING the catalogue states them in. Source: the Developer Guide's managed cache policy
/// list and the recorded catalogue (see the module docs). `Managed-Amplify-StaticContent`,
/// `Managed-Amplify-ImageOptimization`, `Managed-Elemental-MediaPackage` and
/// `Managed-UseOriginCacheControlHeaders` are entries the issue behind this suite did not cite.
const PUBLISHED_HEADER_LISTS: &[(&str, &[&str])] = &[
    // The Amplify family, in the canonical casing of an HTTP field name.
    (
        "Managed-Amplify",
        &["Authorization", "CloudFront-Viewer-Country", "Host"],
    ),
    (
        "Managed-Amplify-Default",
        &[
            "Accept",
            "Authorization",
            "CloudFront-Viewer-Country",
            "Host",
        ],
    ),
    (
        "Managed-Amplify-Default-V2",
        &[
            "Accept",
            "Authorization",
            "CloudFront-Viewer-Country",
            "Host",
            "RSC",
            "X-Amplify-Dpl",
        ],
    ),
    (
        "Managed-Amplify-ImageOptimization",
        &["Accept", "Authorization", "Host"],
    ),
    ("Managed-Amplify-StaticContent", &["Authorization", "Host"]),
    (
        "Managed-Amplify-StaticContent-V2",
        &[
            "Authorization",
            "CloudFront-Viewer-Country",
            "Host",
            "RSC",
            "X-Amplify-Dpl",
        ],
    ),
    // The older entries, in the normalised lower case.
    ("Managed-Elemental-MediaPackage", &["origin"]),
    (
        "Managed-UseOriginCacheControlHeaders",
        &[
            "origin",
            "access-control-request-headers",
            "access-control-request-method",
        ],
    ),
];

/// Every header name the published cache-policy catalogue states is a well-formed HTTP field
/// name, whichever casing its own entry publishes it in.
#[tokio::test]
async fn every_published_cache_policy_names_its_headers_as_field_names() {
    for managed in MANAGED_CACHE_POLICIES {
        for header in managed.headers {
            assert!(
                is_field_name(header),
                "case {}: expected a well-formed HTTP field name, got {header:?}",
                managed.name
            );
        }
    }
}

/// The listing that serves the published cache-policy catalogue reports every header name in the
/// spelling that entry publishes, over the wire — never a recased one.
#[tokio::test]
async fn the_published_cache_policy_listing_reports_the_catalogue_spellings() {
    let router = emulator();
    let published: Vec<String> = MANAGED_CACHE_POLICIES
        .iter()
        .flat_map(|managed| managed.headers.iter().map(|header| (*header).to_string()))
        .collect();

    let listed = get_listing(&router, "cache-policy", "?Type=managed").await;
    assert_eq!(
        listed.status, 200,
        "case the published cache policies: expected HTTP 200 from the listing, got {} with {}",
        listed.status, listed.raw
    );
    let names = header_names(&listed);
    assert!(
        !names.is_empty(),
        "case the published cache policies: expected the catalogue to name headers, got {}",
        listed.raw
    );
    assert_eq!(
        names, published,
        "case the published cache policies: expected the catalogue's own spellings {published:?}, \
         got {names:?} in {}",
        listed.raw
    );
}

/// Each spelled-out published policy is served with exactly the headers the published catalogue
/// states for it, in the catalogue's order and spelling, through the single-policy read.
#[tokio::test]
async fn a_published_cache_policy_is_served_with_the_headers_the_catalogue_states() {
    let router = emulator();

    for (name, headers) in PUBLISHED_HEADER_LISTS {
        // The entry is located by NAME, so the row states what the catalogue publishes
        // rather than restating an identifier the crate already holds.
        let id = MANAGED_CACHE_POLICIES
            .iter()
            .find(|managed| managed.name == *name)
            .map(|managed| managed.id)
            .unwrap_or_else(|| panic!("case {name}: the published catalogue holds no such entry"));

        let read = get_listing(&router, &format!("cache-policy/{id}"), "").await;
        assert_eq!(
            read.status, 200,
            "case {name}: expected HTTP 200 from the read of {id}, got {} with {}",
            read.status, read.raw
        );
        let served = header_names(&read);
        let published: Vec<String> = headers.iter().map(|header| (*header).to_string()).collect();
        assert_eq!(
            served, published,
            "case {name}: expected the published header list {published:?}, got {served:?} in {}",
            read.raw
        );
    }
}
