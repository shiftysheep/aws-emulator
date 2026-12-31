// SPDX-License-Identifier: CC0-1.0

//! A domain's DATA PORTAL address, over the whole class of endpoints this emulator can be
//! served at.
//!
//! RULE: every response that reports a domain's data portal URL (`CreateDomain`'s and
//! `GetDomain`'s `portalUrl`, and each `ListDomains` summary's) names the domain in the HOST —
//! the domain's own id, this service's label and the Region, the layout a DataZone data portal
//! is addressed under — over the zone and port THIS emulator answers on, never a zone AWS
//! publishes its own endpoints in and never a path on the API endpoint; and a fetch of that
//! address is served here, from the stored domain.
//!
//! The rows span what the rule generalises over: the FORM of the address the emulator answers
//! on (a loopback literal with a port, a name with another port, a bracketed IPv6 literal, and
//! the base of an emulator served on no port at all) and the domains whose portal is published
//! (several per emulator, one of them named with characters a document has to escape).
//!
//! The same page is reachable at the plane PATH on this emulator's own endpoint, which is how a
//! client configured with nothing but that endpoint opens a portal it read; that half is
//! pinned here too.
//!
//! The address is served like every other request to this emulator: the router authenticates
//! the caller before the route reads a stored domain, which the last test here pins.

use super::harness::Emulator;
use serde_json::{json, Value};

/// The endpoints this emulator can be served at, each with the `zone[:port]` a portal host is
/// published over there: its own name for a name it is served under, the zone RFC 6761 reserves
/// for the loopback interface for an address literal of that interface (which names no zone a
/// label can sit in front of), and the port the request was dialled on.
///
/// The last row is the base of an emulator embedded in another process
/// (`smithy_server_runtime::UNSERVED_URL_BASE`), which is served on no port at all.
const EMULATOR_ENDPOINTS: [(&str, &str); 4] = [
    ("https://127.0.0.1:9297", "localhost:9297"),
    ("https://localhost:39355", "localhost:39355"),
    ("https://[::1]:8443", "localhost:8443"),
    (smithy_server_runtime::UNSERVED_URL_BASE, "emulator.invalid"),
];

/// The Region every call of this suite is signed for, which is the Region a portal host carries
/// — the label after this service's own.
const REGION: &str = "us-west-2";

/// The DNS zones AWS publishes its own endpoints in: a published portal address must name none
/// of them, because this emulator answers at none of them.
const FOREIGN_HOST_MARKERS: [&str; 3] = [".on.aws", ".amazonaws.com", ".api.aws"];

/// The domains each emulator in this suite publishes a portal for. The third name carries the
/// characters a markup document has to escape, which the portal page is checked against.
fn domain_bodies() -> Vec<(&'static str, Value)> {
    vec![
        ("a plain name", json!({ "name": "Sales" })),
        (
            "a described domain",
            json!({ "name": "analytics-engineering", "description": "the analytics catalog" }),
        ),
        (
            "a name carrying markup characters",
            json!({ "name": "Sales & <Marketing>" }),
        ),
    ]
}

/// The address a domain's portal is published at, spelled out here rather than taken from the
/// service: the domain's own id, this service's label and the Region as the host's leading
/// labels, over the `zone[:port]` this emulator answers on, and no path at all.
fn published_portal_url(zone_and_port: &str, domain_id: &str) -> String {
    format!("https://{domain_id}.datazone.{REGION}.{zone_and_port}")
}

/// The address the same portal is reachable at on this emulator's own endpoint, for a client
/// that resolves nothing but the endpoint it is configured with: the reserved namespace segment
/// every emulator-served plane is addressed under, the segment naming this service's portal
/// plane, and the domain's own id.
fn local_portal_url(base: &str, domain_id: &str) -> String {
    format!("{base}/_aws/datazone-portal/{domain_id}")
}

/// Create the suite's domains on `dz` and answer `(case, id, name, portalUrl)` for each,
/// asserting as it goes that the create reported the address this emulator publishes.
async fn created_domains(
    dz: &Emulator,
    base: &str,
    zone_and_port: &str,
) -> Vec<(&'static str, String, String, String)> {
    let mut created = Vec::new();
    for (case, body) in domain_bodies() {
        let answer = dz.create_domain(body.clone()).await;
        assert_eq!(
            answer.status, 201,
            "case {base:?}/{case:?}: expected 201 from CreateDomain, got {} {:?}",
            answer.status, answer.body
        );
        let id = answer.s("id");
        let name = body
            .get("name")
            .and_then(Value::as_str)
            .expect("the request names the domain")
            .to_string();
        let expected = published_portal_url(zone_and_port, &id);
        assert_eq!(
            answer.s("portalUrl"),
            expected,
            "case {base:?}/{case:?}: expected CreateDomain to report the portal at the host \
             naming the domain over the address this emulator answers on ({expected:?}), got \
             {:?}",
            answer.s("portalUrl")
        );
        created.push((case, id, name, expected));
    }
    created
}

/// RULE: `CreateDomain`, `GetDomain` and every `ListDomains` summary report one and the same
/// portal address for a domain — the domain's own host over the address this emulator answers
/// on, with no host of AWS's own in it and no path on the API endpoint.
#[tokio::test]
async fn every_reported_portal_url_names_the_domains_own_portal_host() {
    for (base, zone_and_port) in EMULATOR_ENDPOINTS {
        let dz = Emulator::served_at(base);
        let created = created_domains(&dz, base, zone_and_port).await;

        for (case, id, _name, expected) in &created {
            for marker in FOREIGN_HOST_MARKERS {
                assert!(
                    !expected.contains(marker),
                    "case {base:?}/{case:?}: a published portal URL must name no AWS host, \
                     got {expected:?}"
                );
            }
            // The domain is recovered from the HOST, which is what a client that parses the
            // portal address reads it off: the labels in front of the zone, and no path.
            let authority = expected
                .strip_prefix("https://")
                .unwrap_or(expected.as_str());
            assert!(
                authority.starts_with(&format!("{id}.datazone.{REGION}."))
                    && !authority.contains('/'),
                "case {base:?}/{case:?}: expected the portal host to lead with the domain, this \
                 service and the Region and to carry no path, got {expected:?}"
            );
            let got = dz.call("GET", &format!("/v2/domains/{id}"), None).await;
            assert_eq!(
                got.status, 200,
                "case {base:?}/{case:?}: expected 200 from GetDomain, got {} {:?}",
                got.status, got.body
            );
            assert_eq!(
                got.s("portalUrl"),
                *expected,
                "case {base:?}/{case:?}: expected GetDomain to report the same portal URL \
                 ({expected:?}), got {:?}",
                got.s("portalUrl")
            );
        }

        let listed = dz.call("GET", "/v2/domains", None).await;
        assert_eq!(
            listed.status, 200,
            "case {base:?}: expected 200 from ListDomains, got {} {:?}",
            listed.status, listed.body
        );
        let items = listed
            .body
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            items.len(),
            created.len(),
            "case {base:?}: expected every created domain to be listed, got {:?}",
            listed.body
        );
        for (case, id, _name, expected) in &created {
            let summary = items
                .iter()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(id.as_str()))
                .unwrap_or_else(|| {
                    panic!("case {base:?}/{case:?}: {id} is missing from {items:?}")
                });
            let reported = summary.get("portalUrl").and_then(Value::as_str);
            assert_eq!(
                reported,
                Some(expected.as_str()),
                "case {base:?}/{case:?}: expected the listed summary to carry the same portal \
                 URL ({expected:?}), got {reported:?}"
            );
        }
    }
}

/// RULE: the published portal address is served BY this emulator, from the stored domain: a
/// fetch of it answers that domain's portal page, and a portal address of a domain this
/// emulator does not hold answers that there is none. The plane path on this emulator's own
/// endpoint reaches the very same page.
#[tokio::test]
async fn a_published_portal_url_is_served_by_this_emulator() {
    for (base, zone_and_port) in EMULATOR_ENDPOINTS {
        let dz = Emulator::served_at(base);
        for (case, id, name, url) in created_domains(&dz, base, zone_and_port).await {
            for address in [url.clone(), local_portal_url(base, &id)] {
                let page = dz.fetch("GET", &address).await;
                assert_eq!(
                    page.status, 200,
                    "case {base:?}/{case:?}: expected the portal address {address:?} to be \
                     served here, got {} {:?}",
                    page.status, page.body
                );
                assert!(
                    page.content_type.starts_with("text/html"),
                    "case {base:?}/{case:?}: expected a portal page at {address:?}, got content \
                     type {:?}",
                    page.content_type
                );
                assert!(
                    page.body.contains(&id),
                    "case {base:?}/{case:?}: expected the page at {address:?} to name the domain \
                     {id:?}, got {:?}",
                    page.body
                );
                // Every stored string reaches the document escaped, so a name carrying markup
                // characters cannot open or close an element of the page it is written into.
                let escaped = name
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                assert!(
                    page.body.contains(&escaped),
                    "case {base:?}/{case:?}: expected the page at {address:?} to name the domain \
                     {escaped:?}, got {:?}",
                    page.body
                );
                if escaped != name {
                    assert!(
                        !page.body.contains(&name),
                        "case {base:?}/{case:?}: expected {name:?} to be escaped in the page at \
                         {address:?}, got {:?}",
                        page.body
                    );
                }

                // What a client asks when it wants only to know the portal is there.
                let head = dz.fetch("HEAD", &address).await;
                assert_eq!(
                    head.status, 200,
                    "case {base:?}/{case:?}: expected a HEAD of {address:?} to answer 200, got {}",
                    head.status
                );
                assert!(
                    head.body.is_empty(),
                    "case {base:?}/{case:?}: expected a HEAD to carry no body, got {:?}",
                    head.body
                );
            }

            // A portal address of this shape that names no domain of this emulator: the page
            // says there is none, rather than reporting a portal nothing stands behind.
            let absent = published_portal_url(zone_and_port, &format!("{id}-nosuchdomain"));
            let missing = dz.fetch("GET", &absent).await;
            assert_eq!(
                missing.status, 404,
                "case {base:?}/{case:?}: expected no portal at {absent:?}, got {} {:?}",
                missing.status, missing.body
            );
            assert!(
                missing.content_type.starts_with("text/html"),
                "case {base:?}/{case:?}: expected the portal route itself to answer for \
                 {absent:?}, got content type {:?}",
                missing.content_type
            );
        }
    }
}

/// RULE: the page is rendered from the domain's own record, so it reports the status that
/// record currently carries and stops being served once the domain is gone.
#[tokio::test]
async fn the_portal_page_follows_the_stored_domain() {
    let (base, zone_and_port) = EMULATOR_ENDPOINTS[0];
    let dz = Emulator::served_at(base);
    let created = dz.create_domain(json!({ "name": "Sales" })).await;
    assert_eq!(
        created.status, 201,
        "creating the domain: expected 201, got {} {:?}",
        created.status, created.body
    );
    let id = created.s("id");
    let url = published_portal_url(zone_and_port, &id);

    // The clock owes this domain its transition to AVAILABLE. Wait for the CONDITION, not for
    // a span: the page reports whatever the record says at the instant it is fetched.
    let settled = poll_until(&dz, &url, "AVAILABLE").await;
    assert!(
        settled,
        "expected the portal page at {url:?} to report the domain's settled status"
    );

    let deleted = dz.call("DELETE", &format!("/v2/domains/{id}"), None).await;
    assert_eq!(
        deleted.status, 202,
        "deleting the domain: expected 202, got {} {:?}",
        deleted.status, deleted.body
    );
    // Once the deletion the call started has completed, the domain is gone — and so is its
    // portal, because the page is the stored record and nothing else.
    let gone = poll_until_status(&dz, &url, 404).await;
    assert!(
        gone,
        "expected the portal at {url:?} to stop being served once the domain is deleted"
    );
}

/// How long a poll of a clock-owed transition keeps looking: generous, so a loaded or slow
/// host still reaches the condition, and the test never asserts on how long it took.
const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);
/// How long one poll waits before looking again.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(20);

/// Whether the portal page at `url` comes to contain `wanted` before the deadline.
async fn poll_until(dz: &Emulator, url: &str, wanted: &str) -> bool {
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        if dz.fetch("GET", url).await.body.contains(wanted) {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether a fetch of `url` comes to answer `wanted` before the deadline.
async fn poll_until_status(dz: &Emulator, url: &str, wanted: u16) -> bool {
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        if dz.fetch("GET", url).await.status == wanted {
            return true;
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One router serving DataZone alone, with request authentication as `authenticated` says.
///
/// Built here rather than through [`Emulator`], which never registers an authenticator: what
/// the test below is about is the authentication step itself.
fn router_with_authentication(authenticated: bool) -> smithy_server_runtime::MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = smithy_server_runtime::MultiServiceRouter::new();
    router.register_service(service_com_amazonaws_datazone_datazone::EmulatedService::new(
        engine,
    ));
    router.set_request_authentication(authenticated);
    router
}

/// Fetch `url` from `router` the way a client holding a published address does: the address
/// as published, carrying no credential and no target header, and answer the status.
async fn status_of_anonymous_fetch(
    router: &smithy_server_runtime::MultiServiceRouter,
    url: &str,
) -> u16 {
    let parsed: http::Uri = url.parse().expect("a published URL parses as a URI");
    let authority = parsed
        .authority()
        .map(|authority| authority.as_str().to_string())
        .unwrap_or_default();
    let target = parsed
        .path_and_query()
        .map(|path| path.as_str().to_string())
        .unwrap_or_else(|| "/".to_string());
    let request = http::Request::builder()
        .method("GET")
        .uri(target)
        .header("host", authority)
        .body(bytes::Bytes::new())
        .expect("a valid request");
    router.dispatch(request).await.status().as_u16()
}

/// RULE: a portal address is a request to this emulator like any other, so with request
/// authentication ON a caller that presents no credential is REFUSED there — the page is read
/// only for a caller the emulator verified — while the same address answers from the store
/// when authentication is off.
///
/// The rows differ along whether authentication is on, so the refusal is attributable to the
/// missing credential rather than to the address, and along which of the two addresses that
/// reach a portal is fetched.
#[tokio::test]
async fn a_portal_address_is_refused_to_a_caller_that_presents_no_credential() {
    // (case, authentication, the status an anonymous fetch answers)
    let rows: [(&str, bool, u16); 2] = [
        ("request authentication on", true, 403),
        ("request authentication off", false, 404),
    ];
    let addresses = [
        published_portal_url(
            EMULATOR_ENDPOINTS[3].1,
            "dzd_portalauth00001",
        ),
        local_portal_url(smithy_server_runtime::UNSERVED_URL_BASE, "dzd_portalauth00001"),
    ];

    for (case, authenticated, expected) in rows {
        for url in &addresses {
            let router = router_with_authentication(authenticated);
            let status = status_of_anonymous_fetch(&router, url).await;
            assert_eq!(
                status, expected,
                "case {case:?}: expected an anonymous fetch of {url:?} to answer {expected}, got \
                 {status}"
            );
        }
    }
}
