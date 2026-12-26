// SPDX-License-Identifier: CC0-1.0

//! The addresses the extension CATALOG publishes: the ARN of a published extension, and the
//! address its documentation is published at.
//!
//! Two rules, both about a resource the SERVICE publishes rather than one an account owns:
//!
//! * an extension's ARN names a partition-wide, service-published resource — the `Extension`
//!   resource is annotated `noRegion`, so the Region field is empty, and the account field
//!   carries the published-resource token rather than this emulator's account id, which is
//!   the one other value the modelled `Arn` pattern admits there;
//! * a release's documentation link is published CONTENT, read out of the catalog record in
//!   the production the modelled `Url` states, and so is the same for every caller whatever
//!   endpoint its request reached this emulator on.
//!
//! The rows span the whole catalog and, for the documentation link, the endpoint forms a
//! client is configured with: an address literal with a port, a name with a port, and a host
//! of AWS's own.

use serde_json::Value;

use crate::harness::{call, call_reaching, emulator, ACCOUNT, REGION};

/// The ARN fields of a published extension, as the model's `Arn` pattern lays them out:
/// `arn:<partition>:<vendor>:<region>:<account>:<resource>`.
struct ArnFields<'a> {
    partition: &'a str,
    vendor: &'a str,
    region: &'a str,
    account: &'a str,
    resource: &'a str,
}

/// `arn`'s six fields, or `None` for a value that is not an ARN at all.
fn arn_fields(arn: &str) -> Option<ArnFields<'_>> {
    let mut fields = arn.splitn(6, ':');
    let ("arn", Some(partition), Some(vendor), Some(region), Some(account), Some(resource)) = (
        fields.next()?,
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return None;
    };
    Some(ArnFields {
        partition,
        vendor,
        region,
        account,
        resource,
    })
}

/// Every item one `ListExtensions` page reports.
async fn catalog(router: &::smithy_server_runtime::MultiServiceRouter) -> Vec<Value> {
    let (status, listed) = call(router, "GET", "/extensions", None).await;
    assert_eq!(status, 200, "list extensions: unexpected answer {listed}");
    let items = listed["items"].as_array().cloned().unwrap_or_default();
    assert!(
        items.len() > 1,
        "the seeded catalog must publish more than one extension, got {listed}"
    );
    items
}

/// RULE: every extension the catalog publishes carries an ARN of the service-published,
/// partition-wide kind — no Region, the published-resource account token, and the
/// `extensions/{extensionIdentifier}` resource the `Extension` resource's own ARN template
/// states — and never this emulator's account id.
///
/// Asserted field by field for every item, so a value that merely contains the right text
/// cannot pass, and against the ARN of each extension rather than the one the issue cited.
#[tokio::test]
async fn a_published_extension_arn_names_no_region_and_no_account() {
    let router = emulator();
    for item in catalog(&router).await {
        let id = item["id"].as_str().unwrap_or_default();
        let arn = item["arn"].as_str().unwrap_or_default();
        let fields =
            arn_fields(arn).unwrap_or_else(|| panic!("case {id:?}: not an ARN: {arn:?}"));
        assert_eq!(
            fields.partition, "aws",
            "case {id:?}: the partition every ARN of this emulator names, got {arn:?}"
        );
        assert_eq!(
            fields.vendor, "cloudextensions",
            "case {id:?}: the service's own ARN namespace, got {arn:?}"
        );
        assert_eq!(
            fields.region, "",
            "case {id:?}: the Extension resource is annotated noRegion, got {arn:?}"
        );
        assert_eq!(
            fields.account, "aws",
            "case {id:?}: a service-published catalog resource belongs to no account, got \
             {arn:?}"
        );
        assert_ne!(
            fields.account, ACCOUNT,
            "case {id:?}: a published extension is not owned by the caller's account, got \
             {arn:?}"
        );
        assert_eq!(
            fields.resource,
            format!("extensions/{id}"),
            "case {id:?}: the resource's own ARN template, got {arn:?}"
        );
    }
}

/// The production the model states for every `documentationLink`, copied from the `Url`
/// shape the member targets (`smithy_query(query="shape", shape="Url")`): an https URL on a
/// DNS host, with no port and no address literal.
const URL_PATTERN: &str =
    r"^https://([a-zA-Z0-9]([a-zA-Z0-9-]*[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}(/[a-zA-Z0-9._~-]+)*/?$";

/// The documentation link each item of a catalog listing reports, by extension id.
type CatalogLinks = Vec<(String, Option<String>)>;

/// The documentation link of every item one `ListExtensions` page reports, by extension id,
/// for a request that reached this emulator at `host`.
async fn documentation_links(host: &str) -> CatalogLinks {
    let router = emulator();
    let (status, listed) = call_reaching(&router, REGION, host, "GET", "/extensions", None).await;
    assert_eq!(
        status, 200,
        "host {host:?}: list the catalog, got {status} {listed}"
    );
    listed["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            (
                item["id"].as_str().unwrap_or_default().to_string(),
                item["documentationLink"].as_str().map(str::to_string),
            )
        })
        .collect()
}

/// One endpoint a client reached this emulator at.
struct ReachedCase {
    case: &'static str,
    /// The `Host` the client states, which is the endpoint it was configured with.
    host: &'static str,
}

/// RULE: a release's documentation link is PUBLISHED CONTENT held in the catalog record —
/// the address its publisher serves the document at, in the production the modelled `Url`
/// states — so the catalog reports the same link whichever endpoint the request reached this
/// emulator on, and never an address composed from that endpoint.
///
/// The rows span the endpoint forms a client is configured with — an address literal with a
/// port, a name with a port, and a host of AWS's own — and the assertion is twofold: every
/// reported link satisfies the modelled production (which admits neither a port nor an
/// address literal), and the whole catalog's links are byte-identical across the rows.
#[tokio::test]
async fn a_published_documentation_link_is_catalog_data_and_not_the_reached_endpoint() {
    let url = ::regex::Regex::new(URL_PATTERN).expect("the modelled Url production compiles");
    let mut across_endpoints: Vec<(&str, CatalogLinks)> = Vec::new();
    for ReachedCase { case, host } in [
        ReachedCase {
            case: "an address literal with a port",
            host: "127.0.0.1:9297",
        },
        ReachedCase {
            case: "a loopback name with a port",
            host: "localhost:44043",
        },
        ReachedCase {
            case: "a host of AWS's own",
            host: "cloudextensions.us-west-2.amazonaws.com",
        },
    ] {
        let links = documentation_links(host).await;
        let published: Vec<&(String, Option<String>)> = links
            .iter()
            .filter(|(_, link)| link.is_some())
            .collect();
        assert!(
            !published.is_empty(),
            "case {case:?}: the catalog publishes a documentation link, got {links:?}"
        );
        for (id, link) in &published {
            let link = link.as_deref().unwrap_or_default();
            assert!(
                url.is_match(link),
                "case {case:?}: {id:?}: a documentation link is a published https URL on a DNS \
                 host, as the modelled Url states, got {link:?}"
            );
            assert!(
                !link.contains(host),
                "case {case:?}: {id:?}: the link is catalog data, not the endpoint the request \
                 reached, got {link:?}"
            );
        }
        across_endpoints.push((case, links));
    }
    let (first_case, first) = across_endpoints
        .first()
        .cloned()
        .expect("the rows are not empty");
    for (case, links) in &across_endpoints {
        assert_eq!(
            links, &first,
            "case {case:?}: the published links are the same as for case {first_case:?}, got \
             {links:?}"
        );
    }
}

/// RULE: the member is reported only for a release the catalog publishes documentation
/// for — the catalog holds a release that publishes none, and that one reports no link
/// rather than an invented one.
#[tokio::test]
async fn a_release_that_publishes_no_documentation_reports_no_link() {
    let router = emulator();
    let items = catalog(&router).await;
    let without: Vec<&str> = items
        .iter()
        .filter(|item| item.get("documentationLink").is_none())
        .filter_map(|item| item["id"].as_str())
        .collect();
    assert_eq!(
        without.len(),
        1,
        "exactly one seeded release publishes no documentation, got {items:?}"
    );
}
