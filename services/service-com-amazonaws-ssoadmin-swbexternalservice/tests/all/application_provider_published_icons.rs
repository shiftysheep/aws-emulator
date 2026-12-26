// SPDX-License-Identifier: CC0-1.0

//! The application-provider catalog's PUBLISHED icons, end to end over the `awsJson1_1`
//! wire: `ListApplicationProviders` and `DescribeApplicationProvider` report where a portal
//! fetches an entry's icon, and this emulator serves the image there.
//!
//! The rules under test:
//!
//! 1. EVERY entry of the published catalog reports a `DisplayData$IconUrl`, and it is an
//!    absolute address on the endpoint THIS emulator is published on, at the path of that
//!    entry's OWN asset (`/app-<asset id>/icons/default.png`) — a PLAIN address, carrying no
//!    query string, hence no signature and no validity window, and byte-identical on every
//!    read of one entry. The member's modelled bounds hold
//!    (`smithy_query(query="shape", shape="DisplayData")` — `DisplayName` 1..100, `IconUrl`
//!    1..768 matching `^(http|https)://.*$`, `Description` 1..128), and both provider reads
//!    address the same asset for one entry.
//! 2. The address FOLLOWS the endpoint this emulator is published on — never a fixed host of
//!    somebody else's, and never an authority read off the request that asked (the `Host` a
//!    client dialled, the Region it signed for), which a cached or forwarded catalog would
//!    otherwise carry to a client that never sent it.
//! 3. Following that address serves THAT entry's icon: a PNG image, the same bytes on every
//!    fetch, a different image per entry — and an address naming an asset no entry of the
//!    catalog publishes, or a path this emulator never handed out, is served no image at all.
//! 4. The catalog is published in its OWN order, and the enumeration reports it in that
//!    order: the entry at a given position is the same entry on every call, and the
//!    discover-then-inspect flow — enumerate, then describe the ARN the enumeration
//!    reported — comes back with THAT entry, member for member, through the one projection
//!    both reads share.
//!
//! The tables span what the rules generalise over: every entry of the catalogue (read from
//! the crate so the test tracks it rather than restating it), entries whose asset id a
//! recorded address names and entries it does not, both id forms (`catalog/<Name>` and a
//! service slug), the endpoint this emulator is published on (the default one and two
//! published ones), the positions a client picks an entry by (the head of the catalogue and the
//! last entry of a page), and entries the recorded cases cite (`custom`, `catalog/Statuspage`,
//! `glue`, `athena`) beside entries they do not (`catalog/Buildkite`, `catalog/Zoom`).
//!
//! Every call goes through `MultiServiceRouter::dispatch`, so the modelled constraints and
//! the `X-Amz-Target` routing are exercised rather than bypassed. The harness is the one
//! `ssoadmin_permission_sets.rs` owns.

use serde_json::{json, Value};
use service_com_amazonaws_ssoadmin_swbexternalservice::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::ssoadmin_permission_sets::{call, router, router_over, TEST_REGION};

/// The members a listed entry and a described provider must agree on: one catalog, two
/// projections.
const PROVIDER_MEMBERS: &[&str] = &[
    "ApplicationProviderArn",
    "FederationProtocol",
    "DisplayData",
    "ResourceServerConfig",
];

/// The endpoint an emulator that is served on no port is reached at, which is the base the
/// harness's own router publishes (`smithy_server_runtime::UNSERVED_URL_BASE`).
const DEFAULT_BASE: &str = smithy_server_runtime::UNSERVED_URL_BASE;

/// The endpoints this suite publishes the emulator on beside the default one: a host and port
/// no part of this service knows about, so an address that merely looked right by coincidence
/// cannot pass.
const PUBLISHED_BASES: [&str; 2] = ["https://sso.emulator.test:9443", "https://127.0.0.1:18443"];

/// The first eight bytes of every PNG file (the PNG signature, RFC 2083 section 3.1), which is
/// what the `.png` address serves.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// The media type an icon is served under.
const PNG_MEDIA_TYPE: &str = "image/png";

/// The query fields a SigV4 query-signed address carries, NONE of which a published catalog
/// address may: each would give the address a validity window and make it differ per read,
/// where a catalog's icon address is a static asset reference a client caches and compares.
const SIGNING_FIELDS: [&str; 6] = [
    "X-Amz-Algorithm",
    "X-Amz-Credential",
    "X-Amz-Date",
    "X-Amz-Expires",
    "X-Amz-SignedHeaders",
    "X-Amz-Signature",
];

/// The HEAD of the published catalog: the ARN id of each entry, in the order IAM Identity
/// Center publishes them, with the asset id the RECORDED catalog publishes that entry's portal
/// icon under where a recorded address names one and `None` where none does.
///
/// SOURCE: recorded behavior — the model carries no catalog at all
/// (`smithy_query(query="shape",shape="ApplicationProviderArn")` is a pattern and
/// `ApplicationProvider` only the per-entry structure), so the membership, the order and
/// each entry's asset id are the service's own published data; these are the entries the
/// recorded `ListApplicationProviders` page reports first. Every entry publishes an icon, so
/// an entry no recorded address names is published under the asset this emulator derives from
/// the entry's own id.
const PUBLISHED_HEAD: &[(&str, Option<&str>)] = &[
    ("catalog/Statuspage", Some("d77638588eff9057")),
    ("catalog/DuoNetworkGateway", Some("d26e3c96d66ddb5c")),
    ("catalog/DruvaInSync", Some("8a46821382494630")),
    ("glue", Some("f6f06139684c6ff5")),
    ("catalog/AdobeConnect", Some("8169e7e8bc808e26")),
    ("catalog/CMNTY", Some("f30329fdb4bfce81")),
    ("catalog/Dmarcian", Some("e033e0abe6cf11d2")),
    ("catalog/Buildkite", None),
    ("athena", Some("ef2b73498322a6ec")),
    ("catalog/Jamf", Some("6609afc77952eb2a")),
    ("codewhisperer", Some("2c5d6d7f36b1cdfa")),
    ("catalog/Accredible", Some("4ab34e9999a1985f")),
    ("catalog/AdobeSign", Some("f0f566e3d73bee15")),
    ("catalog/Panorama9", None),
    ("transfer-webapp", None),
];

/// The access scopes the published catalog reports on an entry's resource server:
/// `(provider id, scope name, DetailedTitle, LongDescription)`.
///
/// SOURCE: recorded behavior — a scope's consent text is published per scope (the model
/// gives `ResourceServerScopeDetails` only the two 1..128 members:
/// `smithy_query(query="shape",shape="ResourceServerScopeDetails")`), and these are the
/// texts the recorded catalog reports for these scopes.
const PUBLISHED_SCOPES: &[(&str, &str, &str, &str)] = &[
    (
        "athena",
        "athena:workgroup:read_write",
        "Details on make workgroup related request to Amazon Athena",
        "Read/Write action to the Amazon Athena WorkGroup",
    ),
    (
        "glue",
        "glue:read_write",
        "Permission to propagate trusted user-identity to Glue",
        "Enable trusted-identity propagation support in Glue",
    ),
    (
        "codewhisperer",
        "codewhisperer:analysis",
        "Details on analysis",
        "Enable security scans with suggestions to help remediate issues.",
    ),
    (
        "codewhisperer",
        "codewhisperer:transformations",
        "Details on code transformations",
        "Enable automated language upgrade tasks.",
    ),
    (
        "codewhisperer",
        "codewhisperer:completions",
        "Details on completions",
        "Enable inline code suggestions based on existing code and comments.",
    ),
    (
        "codewhisperer",
        "codewhisperer:taskassist",
        "Details on feature development",
        "Enable generation of plan and code to implement new functionality across the user's \
         workspace.",
    ),
    (
        "codewhisperer",
        "codewhisperer:conversations",
        "Details on conversations",
        "Enable users to ask software development questions, request explanations for their \
         code, etc. via chat.",
    ),
];

/// The ARN of the built-in provider `id` in the partition the emulator serves.
fn provider_arn(id: &str) -> String {
    format!("arn:aws:sso::aws:applicationProvider/{id}")
}

/// The PATH this emulator serves the icon of `asset_id` at, stated from the published form's
/// own fixed parts and the entry's asset — so the expectation is that form and not the crate's
/// builder compared against itself.
pub(crate) fn published_icon_path(asset_id: &str) -> String {
    format!("/app-{asset_id}/icons/default.png")
}

/// The origin of an absolute URL (`scheme://host[:port]`) and the rest of it.
fn split_origin(url: &str) -> (String, String) {
    let after_scheme = url.find("://").map_or(0, |at| at + 3);
    let rest_at = url[after_scheme..]
        .find('/')
        .map_or(url.len(), |at| after_scheme + at);
    (url[..rest_at].to_string(), url[rest_at..].to_string())
}

/// Assert that `url` is the address this emulator published on `base` for the icon of
/// `asset_id`: the asset's own path on that endpoint, PLAIN — no query string, so no signature
/// and no validity window — and inside the member's modelled bounds.
pub(crate) fn assert_published_icon_address_on(
    case: &str,
    url: &str,
    asset_id: &str,
    base: &str,
) {
    let (origin, rest) = split_origin(url);
    assert_eq!(
        origin, base,
        "case {case:?}: an icon address must name the endpoint this emulator is published on \
         ({base}), got {url:?}"
    );
    let expected_path = published_icon_path(asset_id);
    assert_eq!(
        rest, expected_path,
        "case {case:?}: expected the path of asset {asset_id:?} ({expected_path}), got {url:?}"
    );
    assert!(
        !url.contains('?'),
        "case {case:?}: a published catalog address carries no query string, got {url:?}"
    );
    for field in SIGNING_FIELDS {
        assert!(
            !url.contains(field),
            "case {case:?}: a published catalog address is not signed and does not expire \
             ({field}), got {url:?}"
        );
    }
    assert!(
        (1..=768).contains(&url.chars().count()) && url.starts_with("https://"),
        "case {case:?}: an IconUrl is 1..768 characters matching ^(http|https)://.*$, got \
         {url:?}"
    );
}

/// [`assert_published_icon_address_on`] for the default endpoint, which every suite that drives
/// the shared harness reads the catalog through.
pub(crate) fn assert_published_icon_address(case: &str, url: &str, asset_id: &str) {
    assert_published_icon_address_on(case, url, asset_id, DEFAULT_BASE);
}

/// The same assertion over the address the entry `provider` published.
pub(crate) fn assert_entry_icon_address(
    case: &str,
    url: &str,
    provider: &state::BuiltInApplicationProvider,
) {
    assert_published_icon_address(case, url, &provider.icon_asset_id());
}

/// A router that publishes `base` as the endpoint this emulator is reached on, so a row can
/// assert that the address of an artifact of this emulator's own follows that endpoint rather
/// than naming a fixed host.
fn router_published_at(base: &str) -> MultiServiceRouter {
    let mut router = router_over(std::sync::Arc::new(engine::InMemoryEngine::new()));
    router.set_url_base(
        smithy_server_runtime::EndpointUrl::parse(base)
            .unwrap_or_else(|| panic!("{base:?} must be usable as an emulator base URL")),
    );
    router
}

/// One answer to a [`fetch`] of an address a provider read handed out.
struct Fetched {
    status: u16,
    content_type: Option<String>,
    body: Vec<u8>,
}

/// Follow an ABSOLUTE URL a provider read handed out, the way a client follows one: a `GET` of
/// the address itself with no body, signed for this service as every other request to this
/// emulator's endpoint is — the published address carries no authentication of its own, so the
/// fetch of it presents the caller's credential like any other call.
async fn fetch(router: &MultiServiceRouter, url: &str) -> Fetched {
    let request = http::Request::builder()
        .method("GET")
        .uri(url)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{TEST_REGION}/sso/aws4_request, \
                 SignedHeaders=host;x-amz-date, Signature=0"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a test fetch builds");
    let response = router.dispatch(request).await;
    Fetched {
        status: response.status().as_u16(),
        content_type: response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string),
        body: response.body().to_vec(),
    }
}

/// Fetch `url` and require an icon: HTTP 200, the PNG media type and PNG bytes. Hands back the
/// exact bytes served.
async fn fetched_icon(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<u8> {
    let served = fetch(router, url).await;
    assert_eq!(
        served.status, 200,
        "case {case:?}: following {url:?} must serve the icon, got HTTP {} with {:?}",
        served.status,
        String::from_utf8_lossy(&served.body)
    );
    assert_eq!(
        served.content_type.as_deref(),
        Some(PNG_MEDIA_TYPE),
        "case {case:?}: the icon must be served as {PNG_MEDIA_TYPE}, got {:?}",
        served.content_type
    );
    assert_eq!(
        served.body.get(..PNG_SIGNATURE.len()),
        Some(&PNG_SIGNATURE[..]),
        "case {case:?}: the served icon must be PNG bytes, got {:?}",
        served.body.get(..PNG_SIGNATURE.len())
    );
    served.body
}

/// One `DescribeApplicationProvider` addressed at `host` and signed for `region`: the read a
/// client that reaches this emulator at another authority, in another Region, makes.
///
/// `Host` and the credential scope's Region are exactly the parts of a request an address
/// composed from them would carry, so these are the rows that show the published icon address
/// follows the emulator's published endpoint and not the request.
async fn describe_addressed_at(
    router: &MultiServiceRouter,
    host: &str,
    region: &str,
    arn: &str,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            "SWBExternalService.DescribeApplicationProvider",
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{region}/sso/aws4_request, \
                 SignedHeaders=host;x-amz-date, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            json!({ "ApplicationProviderArn": arn }).to_string(),
        ))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {host:?} in {region:?}: DescribeApplicationProvider expected 200, got {status} \
         {body}"
    );
    body
}

/// One `DescribeApplicationProvider` call: `(status, body)`.
async fn describe(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "DescribeApplicationProvider",
        &json!({"ApplicationProviderArn": arn}),
    )
    .await
}

/// One page of `ListApplicationProviders`, `MaxResults` entries at a time when one is
/// named.
async fn list_page(router: &MultiServiceRouter, max_results: Option<i64>) -> Vec<Value> {
    let mut request = json!({});
    if let Some(size) = max_results {
        request["MaxResults"] = json!(size);
    }
    let (status, body) = call(router, "ListApplicationProviders", &request).await;
    assert_eq!(
        status, 200,
        "case {max_results:?}: ListApplicationProviders expected 200, got {status} {body}"
    );
    body["ApplicationProviders"]
        .as_array()
        .unwrap_or_else(|| panic!("case {max_results:?}: no ApplicationProviders in {body}"))
        .clone()
}

/// Every entry of the catalog, by paging the enumeration to its end.
async fn list_all(router: &MultiServiceRouter) -> Vec<Value> {
    let mut entries: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut request = json!({});
        if let Some(token) = next_token.as_deref() {
            request["NextToken"] = json!(token);
        }
        let (status, body) = call(router, "ListApplicationProviders", &request).await;
        assert_eq!(
            status, 200,
            "ListApplicationProviders expected 200, got {status} {body}"
        );
        entries.extend(
            body["ApplicationProviders"]
                .as_array()
                .unwrap_or_else(|| panic!("no ApplicationProviders in {body}"))
                .iter()
                .cloned(),
        );
        assert!(
            entries.len() <= state::BUILT_IN_APPLICATION_PROVIDERS.len(),
            "paging must not report more than the catalog, got {} entries",
            entries.len()
        );
        match body["NextToken"].as_str() {
            Some(token) => next_token = Some(token.to_string()),
            None => break,
        }
    }
    entries
}

/// RULE 1 — over EVERY entry of the catalog, on both reads: `IconUrl` is the address this
/// emulator serves the icon of the entry's own asset at, inside the member's modelled bounds.
#[tokio::test]
async fn every_entry_reports_the_icon_of_its_own_asset() {
    let router = router();
    let listed = list_all(&router).await;
    let mut recorded_asset_ids = 0usize;
    let mut derived_asset_ids = 0usize;

    for provider in state::BUILT_IN_APPLICATION_PROVIDERS {
        let case = provider.id;
        let arn = provider_arn(case);
        let entry = listed
            .iter()
            .find(|entry| entry["ApplicationProviderArn"].as_str() == Some(arn.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: the enumeration must list {arn}"));
        let (status, described) = describe(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeApplicationProvider expected 200, got {status} {described}"
        );

        match provider.recorded_icon_asset_id {
            Some(_) => recorded_asset_ids += 1,
            None => derived_asset_ids += 1,
        }
        for (read, display_data) in [
            ("listed", &entry["DisplayData"]),
            ("described", &described["DisplayData"]),
        ] {
            let case = format!("{case} {read}");
            let icon_url = display_data["IconUrl"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: expected a reported IconUrl, got {display_data}")
            });
            assert_entry_icon_address(&case, icon_url, provider);
            // Whatever the icon, the rest of the display data is the record's own.
            assert_eq!(
                display_data["DisplayName"].as_str(),
                Some(provider.display_name),
                "case {case:?}: expected DisplayName {:?}, got {display_data}",
                provider.display_name
            );
            assert_eq!(
                display_data["Description"].as_str(),
                Some(provider.description().as_str()),
                "case {case:?}: expected Description {:?}, got {display_data}",
                provider.description()
            );
        }
    }

    // The table really did span both kinds of entry.
    for (case, covered) in [
        ("a recorded asset id", recorded_asset_ids),
        ("a derived asset id", derived_asset_ids),
    ] {
        assert!(
            covered > 0,
            "case {case:?}: the catalog must hold at least one such entry for the rule to be \
             observable, got {covered}"
        );
    }
}

/// RULE 1 — a published icon address is a STATIC asset reference: it carries no query string at
/// all (so no signing parameter and no validity window), and two reads of one entry report the
/// byte-identical value, whichever read reports it.
///
/// The rows differ along what the rule generalises over: the endpoint the emulator is published
/// on, which entry is read (both id forms, a recorded and a derived asset id), which operation
/// reports it (the enumeration, the describe's flat member, the describe's whole-provider
/// structure) and how many times it is read. A client that kept the value from the first read
/// is then shown to still reach the icon with it.
#[tokio::test]
async fn a_published_icon_address_is_plain_and_identical_across_reads() {
    for base in [DEFAULT_BASE, PUBLISHED_BASES[0], PUBLISHED_BASES[1]] {
        let router = router_published_at(base);
        for id in ["custom", "catalog/Statuspage", "glue", "catalog/Buildkite"] {
            let arn = provider_arn(id);
            let mut reported: Vec<(String, String)> = Vec::new();

            for read in ["first read", "second read", "third read"] {
                let listed = list_all(&router).await;
                let entry = listed
                    .iter()
                    .find(|entry| entry["ApplicationProviderArn"].as_str() == Some(arn.as_str()))
                    .unwrap_or_else(|| panic!("case {id:?}: the enumeration must list {arn}"))
                    .clone();
                let (status, described) = describe(&router, &arn).await;
                assert_eq!(
                    status, 200,
                    "case {id:?} {read}: DescribeApplicationProvider expected 200, got {status} \
                     {described}"
                );
                for (projection, display_data) in [
                    ("listed", &entry["DisplayData"]),
                    ("described", &described["DisplayData"]),
                    (
                        "the whole-provider structure",
                        &described["ApplicationProvider"]["DisplayData"],
                    ),
                ] {
                    let case = format!("{id} at {base}, {read}, {projection}");
                    let icon_url = display_data["IconUrl"].as_str().unwrap_or_else(|| {
                        panic!("case {case:?}: expected a reported IconUrl, got {display_data}")
                    });
                    assert!(
                        !icon_url.contains('?'),
                        "case {case:?}: a published icon address carries no query string, got \
                         {icon_url:?}"
                    );
                    for field in SIGNING_FIELDS {
                        assert!(
                            !icon_url.contains(field),
                            "case {case:?}: a published icon address is not signed and does not \
                             expire ({field}), got {icon_url:?}"
                        );
                    }
                    reported.push((case, icon_url.to_string()));
                }
            }

            let (first_case, first) = reported
                .first()
                .unwrap_or_else(|| panic!("case {id:?}: expected a reported address"))
                .clone();
            for (case, url) in &reported {
                assert_eq!(
                    url, &first,
                    "case {case:?}: every read of one entry must report the identical address \
                     (as of {first_case:?}, {first:?}), got {url:?}"
                );
            }
            // The value a client kept from the first read still reaches the entry's icon after
            // every later read: nothing about it expires or is re-issued.
            let image = fetched_icon(&router, &first_case, &first).await;
            assert!(
                !image.is_empty(),
                "case {first_case:?}: the kept address must still serve the entry's icon"
            );
        }
    }
}

/// RULE 2 — the published address FOLLOWS the endpoint this emulator is published on, and
/// carries nothing of the request that read the entry.
///
/// The rows differ along the endpoint the emulator is published on (the default one and two
/// published ones, so the address follows the endpoint rather than a fixed name) and, on the
/// default one, along the parts of a request an address composed from it would carry: the
/// `Host` a client reaches this emulator at — a loopback listener on a port, a forwarding front
/// end, the service's own regional endpoint — and the Region the caller signs for. The entries
/// span both id forms and entries with a recorded and with a derived asset id.
#[tokio::test]
async fn a_published_icon_address_follows_the_published_endpoint() {
    for base in [DEFAULT_BASE, PUBLISHED_BASES[0], PUBLISHED_BASES[1]] {
        let router = router_published_at(base);
        for id in ["custom", "catalog/Statuspage", "glue", "catalog/Zoom"] {
            let arn = provider_arn(id);
            let record = state::built_in_application_provider(&arn)
                .unwrap_or_else(|| panic!("case {id:?}: the catalog must hold {id}"));
            let (status, described) = describe(&router, &arn).await;
            assert_eq!(
                status, 200,
                "case {id:?} at {base}: DescribeApplicationProvider expected 200, got {status} \
                 {described}"
            );
            let case = format!("{id} published at {base}");
            let icon_url = described["DisplayData"]["IconUrl"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a reported IconUrl, got {described}")
                });
            assert_published_icon_address_on(&case, icon_url, &record.icon_asset_id(), base);
        }
    }

    // On one endpoint, read by clients that dialled different authorities in different
    // Regions: the address is the published endpoint's, so it carries neither.
    let router = router();
    for id in ["custom", "catalog/Statuspage", "glue", "catalog/Zoom"] {
        let arn = provider_arn(id);
        let record = state::built_in_application_provider(&arn)
            .unwrap_or_else(|| panic!("case {id:?}: the catalog must hold {id}"));
        let mut reported: Vec<String> = Vec::new();

        for (host, region) in [
            ("127.0.0.1:9297", TEST_REGION),
            ("emulator.invalid:42583", TEST_REGION),
            ("sso.eu-west-1.amazonaws.com", "eu-west-1"),
        ] {
            let described = describe_addressed_at(&router, host, region, &arn).await;
            let case = format!("{id} read at {host} in {region}");
            let icon_url = described["DisplayData"]["IconUrl"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a reported IconUrl, got {described}")
                });
            assert_entry_icon_address(&case, icon_url, record);
            assert!(
                !icon_url.contains(host),
                "case {case:?}: the published address must carry no authority of the request, \
                 got {icon_url:?}"
            );
            reported.push(icon_url.to_string());
        }

        assert!(
            reported.windows(2).all(|pair| pair[0] == pair[1]),
            "case {id:?}: every read of one entry must address the identical icon, got \
             {reported:?}"
        );
    }
}

/// RULE 3 — the asset segment is the only part of an icon address that differs between two
/// entries, an entry whose asset id a recorded address names is published under THAT id, and
/// two reads address the identical icons.
///
/// The rows are every entry of the catalogue, over the addresses the enumeration reports.
#[tokio::test]
async fn an_icon_address_differs_between_entries_in_its_asset_segment_alone() {
    let router = router();
    let listed = list_all(&router).await;
    let mut asset_ids: Vec<String> = Vec::new();

    for entry in &listed {
        let arn = entry["ApplicationProviderArn"].as_str().unwrap_or_default();
        let record = state::built_in_application_provider(arn)
            .unwrap_or_else(|| panic!("case {arn:?}: the catalog must hold {arn}"));
        let asset_id = record.icon_asset_id();
        let icon_url = entry["DisplayData"]["IconUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("case {arn:?}: expected a reported IconUrl, got {entry}"));
        assert_published_icon_address(arn, icon_url, &asset_id);
        assert!(
            icon_url.contains(&asset_id),
            "case {arn:?}: an entry must be published under its own asset, got {icon_url:?}"
        );
        // An entry whose asset a recorded address names is published under THAT asset.
        if let Some(recorded) = record.recorded_icon_asset_id {
            assert_eq!(
                asset_id, recorded,
                "case {arn:?}: expected the recorded asset id {recorded:?}, got {asset_id:?}"
            );
        }
        assert!(
            !asset_ids.contains(&asset_id),
            "case {arn:?}: every entry must be published under an asset of its own, got \
             {asset_id:?} twice"
        );
        asset_ids.push(asset_id);
    }

    assert!(
        asset_ids.len() > 1,
        "the catalogue must report more than one icon address for this rule to be observable, \
         got {}",
        asset_ids.len()
    );
    // Two reads report the identical entries, address included: every member of a catalog read
    // is the catalogue's own data, not something a read invents or signs per call.
    let again = list_all(&router).await;
    assert_eq!(
        json!(listed),
        json!(again),
        "two reads of the catalogue must report the identical entries"
    );
}

/// RULE 3 — following the address a read handed out serves THAT entry's icon, the same bytes
/// on every fetch and an image of its own per entry.
///
/// The rows span both id forms, an Amazon Web Services managed provider, the custom provider
/// and pre-integrated catalog applications, and entries with a recorded and with a derived
/// asset id, on the default endpoint and on a published one.
#[tokio::test]
async fn following_an_entrys_icon_address_serves_that_entrys_icon() {
    for base in [DEFAULT_BASE, PUBLISHED_BASES[0]] {
        let router = router_published_at(base);
        let mut images: Vec<Vec<u8>> = Vec::new();

        for id in [
            "custom",
            "catalog/Statuspage",
            "glue",
            "athena",
            "catalog/AdobeSign",
            "transfer-webapp",
            "catalog/Zoom",
        ] {
            let arn = provider_arn(id);
            let (status, described) = describe(&router, &arn).await;
            assert_eq!(
                status, 200,
                "case {id:?}: DescribeApplicationProvider expected 200, got {status} {described}"
            );
            let url = described["DisplayData"]["IconUrl"]
                .as_str()
                .unwrap_or_else(|| panic!("case {id:?}: expected a reported IconUrl, got {described}"))
                .to_string();
            let case = format!("{id} published at {base}");

            let image = fetched_icon(&router, &case, &url).await;
            let again = fetched_icon(&router, &format!("{case} again"), &url).await;
            assert_eq!(
                image, again,
                "case {case:?}: the same icon address must serve the same image"
            );
            assert!(
                !images.contains(&image),
                "case {case:?}: every entry must be served an image of its own"
            );
            images.push(image);
        }
    }
}

/// RULE 3 — an address naming an asset no entry of the catalog publishes, and a path this
/// emulator never handed out, are served no image.
///
/// The rows differ along how a fetch can miss: a published address whose asset segment is
/// another (one no entry carries), the same path under the catalog-collection root this
/// emulator does not publish, and a path whose collection or file segment is not the one the
/// catalog publishes.
#[tokio::test]
async fn an_address_this_catalog_did_not_publish_serves_no_icon() {
    let router = router();
    let arn = provider_arn("catalog/Statuspage");
    let (status, described) = describe(&router, &arn).await;
    assert_eq!(
        status, 200,
        "DescribeApplicationProvider expected 200, got {status} {described}"
    );
    let published = described["DisplayData"]["IconUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a reported IconUrl, got {described}"))
        .to_string();
    let asset_id = state::built_in_application_provider(&arn)
        .expect("the catalog must hold the entry")
        .icon_asset_id();

    // The address as handed out is served the icon: the rows below differ from it in one thing
    // each.
    let served = fetched_icon(&router, "the published address", &published).await;
    assert!(!served.is_empty(), "the icon served must carry bytes");

    let unknown_asset = published.replace(&asset_id, "0000000000000000");
    let other_collection = published.replace("/icons/", "/images/");
    let other_file = published.replace("default.png", "icon.png");
    let under_a_root = published.replace("/app-", "/applicationProviders/app-");
    for (case, url) in [
        ("an asset no entry publishes", unknown_asset),
        ("another collection under the asset", other_collection),
        ("another file under the asset", other_file),
        ("the asset under a root segment this catalog does not publish", under_a_root),
    ] {
        let answer = fetch(&router, &url).await;
        assert_ne!(
            answer.status, 200,
            "case {case:?}: {url:?} is not an address this catalog published, so nothing may be \
             served for it, got HTTP {} with {:?}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
    }
}

/// RULE 1 + RULE 3 — the entries the recorded cases cite and entries they do not, described
/// one by one: each comes back with its own address, and a second describe of the same entry
/// addresses the same icon.
///
/// The rows span both id forms, an Amazon Web Services managed provider, the custom provider
/// and pre-integrated catalog applications, and entries with a recorded and with a derived
/// asset id.
#[tokio::test]
async fn a_described_entry_reports_its_own_icon_address() {
    let router = router();
    let mut addresses: Vec<String> = Vec::new();
    let mut recorded = 0usize;
    let mut derived = 0usize;

    for id in [
        "custom",
        "catalog/Statuspage",
        "glue",
        "athena",
        "catalog/AdobeConnect",
        "catalog/Zoom",
    ] {
        let arn = provider_arn(id);
        let record = state::built_in_application_provider(&arn)
            .unwrap_or_else(|| panic!("case {id:?}: the catalog must hold {id}"));
        match record.recorded_icon_asset_id {
            Some(_) => recorded += 1,
            None => derived += 1,
        }

        let mut reported: Vec<String> = Vec::new();
        for read in ["first read", "second read"] {
            let (status, described) = describe(&router, &arn).await;
            assert_eq!(
                status, 200,
                "case {id:?} {read}: DescribeApplicationProvider expected 200, got {status} \
                 {described}"
            );
            for display_data in [
                &described["DisplayData"],
                &described["ApplicationProvider"]["DisplayData"],
            ] {
                let case = format!("{id} {read}");
                let icon_url = display_data["IconUrl"].as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: expected a reported IconUrl, got {display_data}")
                });
                assert_entry_icon_address(&case, icon_url, record);
                reported.push(icon_url.to_string());
            }
        }
        // Every projection of every read addressed ONE icon for this entry.
        assert!(
            reported.windows(2).all(|pair| pair[0] == pair[1]),
            "case {id:?}: every read must address the same icon for one entry, got {reported:?}"
        );
        let expected = reported
            .first()
            .unwrap_or_else(|| panic!("case {id:?}: expected a reported address"))
            .clone();

        assert!(
            !addresses.contains(&expected),
            "case {id:?}: each entry must report an address of its own, got {expected:?} twice"
        );
        addresses.push(expected);
    }

    for (case, covered) in [("a recorded asset id", recorded), ("a derived asset id", derived)] {
        assert!(
            covered > 0,
            "case {case:?}: the rows must cover at least one such entry, got {covered}"
        );
    }
}

/// RULE 4 — the enumeration reports the catalog in the catalog's own published order, and
/// describing the ARN a position reported comes back with THAT entry: the
/// discover-then-inspect flow. The rows are the positions a client picks an entry by.
#[tokio::test]
async fn a_listed_position_round_trips_through_describe() {
    let router = router();
    let catalog = state::BUILT_IN_APPLICATION_PROVIDERS;
    assert!(
        catalog.len() > 3,
        "the catalog must hold more than three entries for the position rows to differ"
    );

    // A page of the first entries, and a page of one: the position a client reads an entry
    // from must name the same entry whatever the page size.
    let head = list_page(&router, Some(6)).await;
    let single = list_page(&router, Some(1)).await;
    assert_eq!(
        single.first(),
        head.first(),
        "the first entry of the catalog is the same entry whatever the page size, got {:?} \
         vs {:?}",
        single.first(),
        head.first()
    );

    for (index, entry) in head.iter().enumerate() {
        let expected = &catalog[index];
        let arn = provider_arn(expected.id);
        assert_eq!(
            entry["ApplicationProviderArn"].as_str(),
            Some(arn.as_str()),
            "case {index}: the enumeration reports the catalog's own order, so position \
             {index} is {arn}, got {entry}"
        );

        let (status, described) = describe(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {index}: DescribeApplicationProvider expected 200, got {status} {described}"
        );
        for member in PROVIDER_MEMBERS {
            assert_eq!(
                entry[*member], described[*member],
                "case {index}: member {member} of the listed entry must be the described \
                 one, got {:?} vs {:?}",
                entry[*member],
                described[*member]
            );
        }
        assert_eq!(
            described["FederationProtocol"].as_str(),
            Some(expected.federation_protocol),
            "case {index}: expected the record's FederationProtocol {:?}, got {described}",
            expected.federation_protocol
        );
    }

    // Reading the catalog twice reports the identical order: the order is data, not
    // something a read imposes.
    let again = list_page(&router, Some(6)).await;
    assert_eq!(
        json!(head),
        json!(again),
        "two reads of the catalog must report the identical entries in the identical order"
    );
}

/// RULE 1 + RULE 4 over the PUBLISHED HEAD of the catalog: the enumeration reports those
/// entries first, in the published order, each under its own icon address — the recorded asset
/// id where a recorded address names one — and the describe of the same ARN addresses the
/// identical icon.
///
/// The rows are [`PUBLISHED_HEAD`] — entries of both id forms, with a recorded and with a
/// derived asset id, including entries no recorded case of this fix cites
/// (`catalog/Statuspage`, `glue`, `catalog/Buildkite`) — plus the custom provider, which the
/// head does not hold and whose asset a recorded address names.
#[tokio::test]
async fn the_published_head_of_the_catalog_is_served_in_its_published_order() {
    let router = router();
    let listed = list_page(&router, Some(PUBLISHED_HEAD.len() as i64)).await;
    assert_eq!(
        listed.len(),
        PUBLISHED_HEAD.len(),
        "a page of {} must report that many entries, got {}",
        PUBLISHED_HEAD.len(),
        listed.len()
    );

    for (index, (id, recorded_asset_id)) in PUBLISHED_HEAD.iter().enumerate() {
        let case = format!("position {index} ({id})");
        let arn = provider_arn(id);
        assert_eq!(
            listed[index]["ApplicationProviderArn"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected the published entry {arn}, got {}",
            listed[index]
        );
        let record = state::built_in_application_provider(&arn)
            .unwrap_or_else(|| panic!("case {case:?}: the catalog must hold {arn}"));
        assert_eq!(
            record.recorded_icon_asset_id, *recorded_asset_id,
            "case {case:?}: expected the recorded asset id {recorded_asset_id:?}, got {:?}",
            record.recorded_icon_asset_id
        );
        let expected_asset = match recorded_asset_id {
            // Where a recorded address names the entry's asset, the entry is published under
            // THAT asset.
            Some(asset_id) => (*asset_id).to_string(),
            None => record.icon_asset_id(),
        };
        for (read, display_data) in [
            ("listed", &listed[index]["DisplayData"]),
            ("described", &describe(&router, &arn).await.1["DisplayData"]),
        ] {
            let case = format!("{case} {read}");
            let icon_url = display_data["IconUrl"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: expected a reported IconUrl, got {display_data}")
            });
            assert_published_icon_address(&case, icon_url, &expected_asset);
        }
    }

    // The custom provider is not in the head and its asset a recorded address names: the rule
    // is the record's, not the position's.
    let arn = provider_arn("custom");
    let (status, described) = describe(&router, &arn).await;
    assert_eq!(status, 200, "custom: expected 200, got {status} {described}");
    let custom = state::built_in_application_provider(&arn)
        .expect("the catalog must hold the custom provider");
    assert_eq!(
        custom.recorded_icon_asset_id,
        Some("efbe0dd582ec4f87"),
        "custom: expected its recorded asset id, got {:?}",
        custom.recorded_icon_asset_id
    );
    assert_entry_icon_address(
        "custom",
        described["DisplayData"]["IconUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("custom: expected a reported IconUrl, got {described}")),
        custom,
    );
    assert_eq!(
        described["ApplicationProvider"]["DisplayData"]["IconUrl"],
        described["DisplayData"]["IconUrl"],
        "custom: the whole-provider structure must report the same address, got {described}"
    );
}

/// RULE — an entry's `ResourceServerConfig` reports the access scopes the catalog publishes
/// for it, each under the consent text the published catalog carries for that scope, on both
/// reads.
///
/// The rows are [`PUBLISHED_SCOPES`]: the Athena WorkGroup scope, whose published text is its
/// own, the Glue propagation scope — an entry this fix's recorded cases do not cite — whose text
/// is the trusted identity propagation sentence, and every access scope of the Kiro provider's
/// resource server, each with its own published consent text.
#[tokio::test]
async fn a_published_access_scope_is_reported_with_its_published_consent_text() {
    let router = router();
    let listed = list_page(&router, Some(PUBLISHED_HEAD.len() as i64)).await;

    for (id, scope_name, detailed_title, long_description) in PUBLISHED_SCOPES {
        let arn = provider_arn(id);
        let entry = listed
            .iter()
            .find(|entry| entry["ApplicationProviderArn"].as_str() == Some(arn.as_str()))
            .unwrap_or_else(|| panic!("case {id:?}: the head of the catalog must list {arn}"));
        let (status, described) = describe(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {id:?}: DescribeApplicationProvider expected 200, got {status} {described}"
        );

        let case = format!("{id} {scope_name}");
        for (read, config) in [
            ("listed", &entry["ResourceServerConfig"]),
            ("described", &described["ResourceServerConfig"]),
        ] {
            let details = &config["Scopes"][scope_name];
            for (member, expected) in [
                ("DetailedTitle", detailed_title),
                ("LongDescription", long_description),
            ] {
                assert_eq!(
                    details[member].as_str(),
                    Some(*expected),
                    "case {case:?} {read}: expected the scope's published {member} \
                     {expected:?}, got {config}"
                );
                assert!(
                    (1..=128).contains(&expected.chars().count()),
                    "case {case:?}: {member} is 1..128 characters, got {expected:?}"
                );
            }
        }
    }
}
