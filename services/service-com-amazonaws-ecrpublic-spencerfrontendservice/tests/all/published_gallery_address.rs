// SPDX-License-Identifier: CC0-1.0

//! The gallery ADDRESS this service publishes — for the registry and for every repository
//! in it — driven end to end over the wire.
//!
//! ONE rule is under test, because the model states one kind of value twice:
//! `Registry$registryUri` ("The URI of a public registry. The URI contains a universal
//! prefix and the registry alias") and `Repository$repositoryUri` ("The URI for the
//! repository. You can use this URI for container image `push` and `pull` operations") are both
//! values a client DIALS, so both lead with the ADDRESS THIS EMULATOR ANSWERS THE GALLERY'S
//! REGISTRY API AT — the `host:port` the core reports that socket is dialable at, its port
//! included because the port is half of that address. Never the domain AWS serves its own
//! gallery in, which resolves at AWS's infrastructure rather than anywhere near this process,
//! and never a name minted for the registry over a zone a client's resolver answers nothing
//! under, since a client handed one never reaches the registry at all — nor the
//! `<account>.dkr.ecr.<region>` form, that being the
//! PRIVATE registry's. Then comes the
//! account's primary registry alias (`RegistryAlias$primaryRegistryAlias`, "displayed in both
//! the repository URL and the image URI used in the docker pull commands") — the opaque
//! eight-character identifier the registry was assigned — and, for a repository, its own name.
//! The owning account is reported in `registryId`, and a public registry is one global registry
//! per account, so no Region appears in the value either.
//!
//! The class the rule generalises over is the endpoint a call arrived on, the address this
//! emulator is served at, the repository name and the operation reporting the URI. What is
//! published follows the SERVED address alone: a
//! host of the CALLER's own choosing is a claim, and a value read back by later readers must
//! not move with it. So the rows span the endpoint forms a caller reaches this emulator by —
//! the emulator's own socket, a loopback name with another port, a bracketed IPv6 literal, an
//! endpoint carried only on the request URI, this service's own endpoint host, the gallery AWS
//! serves, a `Host` that is no endpoint at all, a routable address a wildcard bind was reached
//! by, a host name an operator points a client at, a public-registry name a caller wrote over
//! another zone, and no `Host` at all — and the sockets this emulator can be served on, crossed
//! with the repository-name forms the modelled `RepositoryName` pattern admits. No row is the
//! recorded request.
//!
//! The composition AWS documents is preserved throughout: a repository's URI is the
//! registry's URI followed by the repository's name, and the four operations that publish
//! one (`CreateRepository`, `DescribeRepositories` filtered and unfiltered,
//! `DeleteRepository`, `DescribeRegistries`) agree for the same repository, so a consumer
//! checking `repositoryUri == registryUri + "/" + repositoryName` reads a pair that holds.
//!
//! A PAGE of repositories is where the composition is read element by element: every element
//! of `DescribeRepositories$repositories` carries the registry's URI followed by THAT
//! element's own `repositoryName`, so a client that enumerates push targets and then pushes
//! to each one names the repository it meant rather than its neighbour. That is asserted over
//! the page a registry holding several repositories answers with, over each page of a
//! `maxResults` walk, and over what is left after one repository is deleted.
//!
//! What the rule is FOR is the last tests: an image pushed to a repository is pulled back
//! through a container reference composed on the `repositoryUri` the API handed out — the
//! reading of a reference takes the published address, the gallery AWS serves and a
//! public-registry name over an address of this process alike — and the same composition holds
//! over DRAWN endpoints and DRAWN repository names rather than a written list alone.
//!
//! Because what is published is a name rather than a socket, the suite also guards the other
//! half of that: this service never reaches OUTWARD for it. The published value is
//! answered from the repositories this registry holds, in process, and the crate's own sources
//! carry no outbound client, no socket dial, no name resolution and no process spawn — a guard
//! a later change cannot quietly drop, since the test below reads those sources.

use std::net::ToSocketAddrs;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::registry_address;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::{gallery_pull, GALLERY_HOST};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_image_lifecycle::{call_addressed, registry_alias, ARN_PREFIX, REGISTRY_ID};

/// The same rule against what a request CLAIMS about the endpoint it reached — its `Host`
/// field, an absolute-form target and the `X-Forwarded-*` fields a front end writes — and the
/// order a catalogue is reported in. A child module of this suite, because it is the same
/// published address read from the other side; the `#[path]` names its file because this
/// suite's own module path is set by one (see `tests/all.rs`).
#[path = "published_gallery_address/served_endpoint.rs"]
mod served_endpoint;

/// WHICH spelling of this gallery is published — the address its registry API is answered at
/// rather than a registry name composed over that address: a child module of this suite for the
/// same reason `served_endpoint` is one.
#[path = "published_gallery_address/served_socket_address.rs"]
mod served_socket_address;

/// The SHAPE that authority has to have, read off the authority itself rather than compared
/// against a value: a child module of this suite for the same reason `served_endpoint` is one.
#[path = "published_gallery_address/served_authority.rs"]
mod served_authority;

/// The other direction — a container reference a client WROTE on a public-registry authority,
/// which is read as naming this gallery however this registry publishes its own URIs.
#[path = "published_gallery_address/universal_prefix.rs"]
mod universal_prefix;

/// The OTHER address the same registry API answers at: the emulator's own endpoint, where a
/// client that reached this process directly composes a path on this registry's alias. A child
/// module of this suite because it is the same plane the published address serves, read at the
/// other address.
#[path = "published_gallery_address/front_door_registry_api.rs"]
mod front_door_registry_api;

/// The same authority judged the way a CUSTOMER judges it — by resolving the name it was
/// handed and opening a connection to it, on an emulator served on a real socket: a child
/// module of this suite for the same reason `served_endpoint` is one.
#[path = "published_gallery_address/dialled_authority.rs"]
mod dialled_authority;

/// Both legs at once, at EVERY site that publishes such a URI — the create answer, the delete
/// echo, each element of a page, a filtered read and every page of a walk: one authority in the
/// composition AWS documents, dialled where it was announced. A child module of this suite for
/// the same reason `served_endpoint` is one.
#[path = "published_gallery_address/announced_authority_is_served.rs"]
mod announced_authority_is_served;

/// The address this emulator is SERVED at in most of this suite: the base a call that reached
/// it on no usable endpoint of its own is told to come back to. What is published follows it —
/// a separate test serves one emulator per form of that address and asserts so.
const SERVED_URL_BASE: &str = "https://127.0.0.1:9297";

/// The `host[:port]` half of [`SERVED_URL_BASE`]: the bare serving socket every call in this
/// suite is answered at, which is the emulator's own front door and NOT what a published URI
/// leads with ([`PUBLISHED_HOST`], the address the gallery's own registry API is answered at).
const SERVED_ENDPOINT: &str = "127.0.0.1:9297";

/// The HOST every URI published by an emulator whose gallery socket the core bound on the
/// loopback interface leads with: that interface, as the core reports the socket is dialable at
/// it. The socket's PORT follows it, assigned by the core.
///
/// Spelled out rather than composed from the crate, so what is asserted is the value itself and
/// not a recomputation of the implementation's own reading.
const PUBLISHED_HOST: &str = "127.0.0.1";

/// The Region every call in this suite is signed for, and the one Region string a published
/// URI is checked against: a public registry is global, so no Region may appear in one.
const SIGNED_REGION: &str = "us-east-1";

/// One endpoint a caller reaches this emulator on: where the endpoint travels — the `Host`
/// header, the request URI's authority, or neither.
///
/// What is PUBLISHED to such a call is the same authority for every row — the address this
/// emulator serves the gallery's registry API on ([`published_authority`]) — which is this
/// table's own ground: what a caller states about where it dialled is a claim, and the address a
/// registry publishes is not the caller's to choose.
struct Endpoint {
    case: &'static str,
    host: Option<&'static str>,
    uri_authority: Option<&'static str>,
}

/// The endpoints the table drives, spanning the forms a caller reaches this emulator by.
///
/// The endpoint the row states varies over the emulator's own socket, a loopback name on
/// another port, a bracketed IPv6 literal, an endpoint carried only on the request URI, an
/// endpoint AWS serves, one that names another service, one no listener of this process answers
/// at, a value that is no address at all, and no endpoint whatever — and every one of them is
/// published the SAME authority, which is this table's own ground: what a caller states about
/// where it dialled is a claim, and the address a registry publishes is not the caller's to
/// choose.
fn endpoints() -> Vec<Endpoint> {
    vec![
        Endpoint {
            case: "the emulator's own socket",
            host: Some(SERVED_ENDPOINT),
            uri_authority: None,
        },
        Endpoint {
            case: "a loopback name with another port",
            host: Some("localhost:39355"),
            uri_authority: None,
        },
        Endpoint {
            case: "a bracketed IPv6 loopback literal",
            host: Some("[::1]:38001"),
            uri_authority: None,
        },
        Endpoint {
            case: "an endpoint carried only on the request URI",
            host: None,
            uri_authority: Some("127.0.0.1:8443"),
        },
        Endpoint {
            case: "this service's endpoint host, which AWS publishes",
            host: Some("api.ecr-public.us-east-1.amazonaws.com"),
            uri_authority: None,
        },
        Endpoint {
            case: "the gallery AWS serves",
            host: Some(GALLERY_HOST),
            uri_authority: None,
        },
        Endpoint {
            case: "a Host that is no endpoint at all",
            host: Some("elsewhere.example.com/gallery"),
            uri_authority: None,
        },
        Endpoint {
            case: "a routable address a wildcard bind was reached by",
            host: Some("10.1.2.3:5000"),
            uri_authority: None,
        },
        Endpoint {
            case: "a host name an operator points a client at",
            host: Some("emulator.internal:8080"),
            uri_authority: None,
        },
        Endpoint {
            case: "no endpoint on the request at all",
            host: None,
            uri_authority: None,
        },
        Endpoint {
            // The public-registry form written over another zone, which is what a client
            // holding a hand-written reference states: the universal prefix a public registry
            // publishes is the service's own and is not written over a zone a caller named.
            case: "a public-registry name over another zone",
            host: Some("public.ecr.gallery.example.test"),
            uri_authority: None,
        },
    ]
}

/// The repository names the tables create, spanning the forms the modelled `RepositoryName`
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$` (length
/// 2..205) admits — a name at the shortest the bound allows, a flat name, one carrying each
/// separator, and namespaced names of two and three segments. Source: the model, via
/// `smithy_query(query="shape", shape="Repository")`.
const REPOSITORY_NAMES: [&str; 5] = [
    "ab",
    "nginx",
    "team.app_v1-2",
    "project-a/nginx-web-app",
    "org/team/app",
];

/// One emulator: a router carrying only this service over one shared engine, served at
/// [`SERVED_URL_BASE`], with the engine it keeps its registry in handed back — so a pull
/// decided in process reads the very registry the wire calls wrote.
fn emulator_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    emulator_served_at(Some(SERVED_URL_BASE))
}

/// The authority this registry PUBLISHES, read from the store the router was built over: the
/// `host:port` of the socket this emulator serves the gallery's registry API on
/// (`state::gallery_socket`), which the first call that published an address opened.
///
/// Read from the store rather than predicted, because the CORE assigns that socket's port — a
/// client cannot know it either, which is why the API hands the whole authority out. What every
/// row below then asserts is that the value published IS this address, in the composition AWS
/// documents, with the address's own shape checked by [`assert_published_authority`].
fn published_authority(engine: &Arc<engine::InMemoryEngine>, case: &str) -> String {
    state::service_state(&**engine)
        .unwrap_or_else(|| panic!("case {case:?}: the ecr-public store is reachable"))
        .lock()
        .gallery_socket
        .as_ref()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the gallery's own socket to have been opened")
        })
        .authority()
        .to_string()
}

/// One emulator carrying only this service over one shared engine, served at `base` — and the
/// engine it keeps its registry in.
fn emulator_served_at(base: Option<&str>) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not what these cases are about; the credential scope below
    // still routes the request to `ecr-public`.
    router.set_request_authentication(false);
    if let Some(base) = base {
        router.set_url_base(
            ::smithy_server_runtime::EndpointUrl::parse(base).expect("the base URL must parse"),
        );
    }
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// One `awsJson1_1` call that must answer 200, addressed to the endpoint `endpoint`
/// describes.
async fn call_at(
    router: &MultiServiceRouter,
    endpoint: &Endpoint,
    operation: &str,
    body: Value,
) -> Value {
    call_addressed(
        router,
        endpoint.case,
        endpoint.host,
        endpoint.uri_authority,
        operation,
        body,
    )
    .await
}

/// One `awsJson1_1` call that must answer 200 and states no endpoint of its own.
async fn call_unaddressed(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> Value {
    call_addressed(router, case, None, None, operation, body).await
}

/// The string `value` carries, or a panic naming the case and what was read instead.
fn string_at(case: &str, value: &Value, label: &str) -> String {
    value
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {label}, got {value}"))
        .to_string()
}

/// Assert every property the published authority has to carry, so no row can pass on a value a
/// client cannot reach: it is `expected` — the `host:port` of the socket this emulator serves the
/// gallery's registry API on ([`published_authority`]) — it is a bare authority and nothing else
/// (no scheme, no path and no userinfo, because a client writes the value into an image reference
/// and appends the alias-scoped path to it; the port stays, being half of the address it dials),
/// it names a socket of the interface this emulator's listeners are bound on
/// ([`crate::repository_image_lifecycle::assert_published_authority_shape`]), it is an address
/// this emulator answers on ([`registry_address::names_this_emulator`], the reading side of the
/// publishing, so a container reference a client composes on what it was handed resolves to this
/// gallery), and it carries neither the owning account, nor a Region, nor the private registry's
/// `dkr` label, nor a host AWS serves its own endpoints at.
fn assert_published_authority(case: &str, authority: &str, expected: &str) {
    assert_eq!(
        authority, expected,
        "case {case:?}: expected the address this emulator serves the gallery's registry API \
         on, got {authority:?}"
    );
    assert!(
        service_common::data_plane_addressing::is_host_shaped(authority)
            && !authority.contains('/')
            && !authority.contains('@'),
        "case {case:?}: expected a bare authority, got {authority:?}"
    );
    crate::repository_image_lifecycle::assert_published_authority_shape(case, authority);
    assert!(
        registry_address::names_this_emulator(authority),
        "case {case:?}: expected an address this emulator answers on, got {authority:?}"
    );
    assert_ne!(
        authority, GALLERY_HOST,
        "case {case:?}: expected no authority of AWS's own gallery, got {authority:?}"
    );
    assert!(
        !service_common::data_plane_addressing::addresses_an_aws_endpoint(authority),
        "case {case:?}: expected no host AWS serves its own endpoints at, got {authority:?}"
    );
    for forbidden in ["dkr", REGISTRY_ID, SIGNED_REGION] {
        assert!(
            !authority.contains(forbidden),
            "case {case:?}: expected no {forbidden:?} in the published authority, got \
             {authority:?}"
        );
    }
}

/// The authority a published URI names, and the path a client extends on it — with every
/// property of that authority asserted ([`assert_published_authority`]).
fn dialled(case: &str, uri: &str, expected: &str) -> (String, String) {
    let (authority, path) = uri
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: {uri:?} names no path"));
    assert_published_authority(case, authority, expected);
    (authority.to_string(), path.to_string())
}

/// The form of the alias AWS assigns an account's public registry, asserted on the value
/// reported — spelled out here rather than taken from the crate so a reworded alias fails:
/// an OPAQUE identifier of eight characters alternating a lowercase letter and a digit, well
/// inside the modelled `RegistryAliasName` (`^[a-z][a-z0-9]+(?:[._-][a-z0-9]+)*$`, length
/// 2..50 — source: `smithy_query(query="shape", shape="RegistryAliasName")`).
fn assert_alias_form(case: &str, alias: &str) {
    let characters: Vec<char> = alias.chars().collect();
    assert_eq!(
        characters.len(),
        8,
        "case {case:?}: expected an eight-character registry alias, got {alias:?}"
    );
    for (position, character) in characters.iter().enumerate() {
        let (wanted, holds) = if position % 2 == 0 {
            ("a lowercase letter", character.is_ascii_lowercase())
        } else {
            ("a digit", character.is_ascii_digit())
        };
        assert!(
            holds,
            "case {case:?}: expected {wanted} at position {position} of {alias:?}, got \
             {character:?}"
        );
    }
}

/// The registry URI `DescribeRegistries` publishes to `router`, asserted to be the universal
/// prefix `published` names scoped by the registry's PRIMARY alias — the one flagged
/// `RegistryAlias$primaryRegistryAlias` on that very answer, which is the alias a pull URL
/// shows — and to carry neither the owning account nor a Region.
fn published_registry_uri(case: &str, answered: &Value, published: &str) -> String {
    let registry = &answered["registries"][0];
    let uri = string_at(case, &registry["registryUri"], "registryUri");
    let primary = registry["aliases"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected the registry's alias records, got {answered}"))
        .iter()
        .find(|alias| alias["primaryRegistryAlias"] == json!(true))
        .map(|alias| string_at(case, &alias["name"], "aliases[].name"))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected one alias flagged primaryRegistryAlias, got {answered}")
        });
    assert_eq!(
        uri,
        format!("{published}/{primary}"),
        "case {case:?}: expected the published authority scoped by the primary alias, got {uri:?}"
    );
    assert!(
        !uri.contains(REGISTRY_ID),
        "case {case:?}: the owning account is reported in registryId, never in {uri:?}"
    );
    assert!(
        !uri.contains(SIGNED_REGION),
        "case {case:?}: a public registry is global, so no Region belongs in {uri:?}"
    );
    uri
}

/// Whether `authority` passes the test a client applies to the value it was handed, read off the
/// authority itself: it names a socket of the interface this emulator's listeners are bound on,
/// port included, so the client that splits it out of a `repositoryUri` can resolve it and open
/// a connection to the registry API — which is what `Repository$repositoryUri` is for ("you can
/// use this URI for container image `push` and `pull` operations").
///
/// Spelled out here rather than taken from the crate, so a value that stopped naming an address
/// this emulator answers on fails even if the crate's own reading of one changed with it.
fn names_an_address_a_client_reaches(authority: &str) -> bool {
    let host = service_common::data_plane_addressing::host_only(authority).to_ascii_lowercase();
    let resolvable = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<std::net::IpAddr>()
        .map(|address| address.is_loopback())
        .unwrap_or_else(|_| host == "localhost" || host.ends_with(".localhost"));
    resolvable
        && service_common::data_plane_addressing::addressed_port(Some(authority))
            .is_some_and(|port| (1..=i32::from(u16::MAX)).contains(&port))
}

#[tokio::test]
async fn every_published_uri_names_an_address_a_client_can_reach() {
    // RULE: the authority of every URI this registry publishes is the address this emulator
    // ANSWERS the registry API at — `host:port`, with no account id, no `dkr` label and no Region
    // label — so the value the client was handed is the value it resolves and dials.
    // `repositoryUri` then carries the alias and the repository's own name behind it,
    // which is at least one `/`.
    //
    // The rows span what the rule generalises over: the endpoint form a call states it reached
    // this emulator by (every form of `endpoints()`, the gallery AWS serves and a
    // public-registry name over another zone among them), the operation that publishes the
    // value, and the repository-name forms the modelled `RepositoryName` pattern admits —
    // including a namespaced name, whose own `/` a reader must not mistake for the registry's.
    for endpoint in endpoints() {
        let (router, engine) = emulator_with_engine();
        let case = endpoint.case;
        let registries = call_at(&router, &endpoint, "DescribeRegistries", json!({})).await;
        let published_at = published_authority(&engine, case);
        let registry_uri = string_at(
            case,
            &registries["registries"][0]["registryUri"],
            "registries[0].registryUri",
        );

        let mut published: Vec<(String, String)> =
            vec![("DescribeRegistries".to_string(), registry_uri.clone())];
        for name in ["nginx", "project-a/nginx-web-app"] {
            let created = call_at(
                &router,
                &endpoint,
                "CreateRepository",
                json!({"repositoryName": name}),
            )
            .await;
            let named = call_at(
                &router,
                &endpoint,
                "DescribeRepositories",
                json!({"repositoryNames": [name]}),
            )
            .await;
            published.push((
                format!("CreateRepository {name}"),
                string_at(case, &created["repository"]["repositoryUri"], "repositoryUri"),
            ));
            published.push((
                format!("DescribeRepositories {name}"),
                string_at(
                    case,
                    &named["repositories"][0]["repositoryUri"],
                    "repositoryUri",
                ),
            ));
            // The composition a client splits and extends: the registry's URI, then the
            // repository's own name.
            assert_eq!(
                published[published.len() - 2].1,
                format!("{registry_uri}/{name}"),
                "case {case:?}: expected the registry URI followed by {name:?}, got {:?}",
                published[published.len() - 2].1
            );
        }

        for (operation, uri) in published {
            let row = format!("{case}, {operation}");
            let (authority, path) = uri
                .split_once('/')
                .unwrap_or_else(|| panic!("case {row:?}: {uri:?} names no path"));
            assert!(
                names_an_address_a_client_reaches(authority),
                "case {row:?}: expected the authority of {uri:?} to name a socket this emulator \
                 answers on, port included, got {authority:?}"
            );
            // Nothing of the private registry's form and nothing of the registry's identity:
            // the owning account is reported in `registryId` and in the ARN, and a public
            // registry is global.
            for forbidden in ["dkr", REGISTRY_ID, SIGNED_REGION] {
                assert!(
                    !authority.contains(forbidden),
                    "case {row:?}: expected no {forbidden:?} in {authority:?}"
                );
            }
            assert!(
                !service_common::data_plane_addressing::addresses_an_aws_endpoint(authority),
                "case {row:?}: expected no host AWS serves its own endpoints at, got \
                 {authority:?}"
            );
            // The value the whole table is published at, whatever endpoint the call stated: the
            // authority is the service's, not the caller's to choose.
            assert_eq!(
                authority, published_at,
                "case {row:?}: expected the authority this registry is published at, got \
                 {authority:?}"
            );
            // And the authority is an address this emulator answers on, so a client that resolves
            // it reaches this process rather than nothing: every address the platform's own
            // resolver answers the host with is an interface of this machine, and the port the
            // value carries is the one a client then connects to.
            let resolved: Vec<std::net::SocketAddr> = authority
                .to_socket_addrs()
                .unwrap_or_else(|error| {
                    panic!("case {row:?}: expected {authority:?} to resolve, it does not: {error}")
                })
                .collect();
            assert!(
                !resolved.is_empty() && resolved.iter().all(|address| address.ip().is_loopback()),
                "case {row:?}: expected {authority:?} to resolve to the interface this \
                 emulator's listeners are bound on, it resolved to {resolved:?}"
            );
            assert!(
                service_common::data_plane_addressing::addressed_port(Some(authority))
                    .is_some_and(|port| (1..=i32::from(u16::MAX)).contains(&port)),
                "case {row:?}: expected the port the registry API is answered on in \
                 {authority:?}"
            );
            // A repository's path is the alias and the repository's own name; the registry's own
            // is the alias alone.
            let separators = path.matches('/').count();
            let expected_separators = usize::from(operation != "DescribeRegistries");
            assert!(
                separators >= expected_separators,
                "case {row:?}: expected at least {expected_separators} separator(s) in the path \
                 of {uri:?}, got {path:?}"
            );
        }
    }
}

#[tokio::test]
async fn every_published_uri_carries_the_served_address() {
    // RULE: `registryUri` is the address this emulator SERVES the gallery's registry API on — the
    // `host:port` of the socket it opened for that plane — scoped by the registry's
    // alias, and `repositoryUri` is that URI followed by the repository's own name, for every
    // endpoint form a call can state, and on each of the four operations that publish one.
    for endpoint in endpoints() {
        let (router, engine) = emulator_with_engine();
        let case = endpoint.case;
        let registries = call_at(&router, &endpoint, "DescribeRegistries", json!({})).await;
        let published_at = published_authority(&engine, case);
        let registry_uri = published_registry_uri(case, &registries, &published_at);
        dialled(case, &registry_uri, &published_at);

        for name in REPOSITORY_NAMES {
            let case = format!("{case}, repository {name}");
            let expected = format!("{registry_uri}/{name}");

            let created = call_at(
                &router,
                &endpoint,
                "CreateRepository",
                json!({"repositoryName": name}),
            )
            .await;
            let named = call_at(
                &router,
                &endpoint,
                "DescribeRepositories",
                json!({"repositoryNames": [name]}),
            )
            .await;
            let listed = call_at(&router, &endpoint, "DescribeRepositories", json!({})).await;
            let deleted = call_at(
                &router,
                &endpoint,
                "DeleteRepository",
                json!({"repositoryName": name}),
            )
            .await;
            let published = [
                ("CreateRepository", created["repository"].clone()),
                (
                    "DescribeRepositories by name",
                    named["repositories"][0].clone(),
                ),
                (
                    "DescribeRepositories",
                    listed["repositories"]
                        .as_array()
                        .and_then(|page| {
                            page.iter()
                                .find(|repository| repository["repositoryName"] == json!(name))
                                .cloned()
                        })
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: expected it listed, got {listed}")
                        }),
                ),
                ("DeleteRepository", deleted["repository"].clone()),
            ];
            for (operation, repository) in published {
                let uri = string_at(&case, &repository["repositoryUri"], "repositoryUri");
                assert_eq!(
                    uri, expected,
                    "case {case:?}: expected {operation} to publish {expected:?}, got {uri:?}"
                );
                let (_authority, path) = dialled(&case, &uri, &published_at);
                assert_eq!(
                    path,
                    format!("{}/{name}", registry_alias()),
                    "case {case:?}: expected {operation} to publish the alias-scoped \
                     repository path, got {path:?}"
                );
                // A host this emulator answers NOTHING at does not reach the value: such a
                // statement is the caller's own, and the value is read back by later callers.
                for stated in [endpoint.host, endpoint.uri_authority].into_iter().flatten() {
                    if stated == published_at {
                        continue;
                    }
                    assert!(
                        !uri.contains(stated),
                        "case {case:?}: expected {operation} to publish nothing the request \
                         stated ({stated:?}), got {uri:?}"
                    );
                }
            }

            // The ARN and the registry id are LABELS of the stored record, so neither moves
            // with the endpoint the call arrived on.
            let arn = string_at(
                &case,
                &created["repository"]["repositoryArn"],
                "repository.repositoryArn",
            );
            assert_eq!(
                arn,
                format!("{ARN_PREFIX}{name}"),
                "case {case:?}: expected the stored repository ARN, got {arn:?}"
            );
            assert_eq!(
                string_at(
                    &case,
                    &created["repository"]["registryId"],
                    "repository.registryId"
                ),
                REGISTRY_ID,
                "case {case:?}: expected the registry id of this account, got {created}"
            );
        }
    }
}

/// The bases this emulator can be served at, with the HOST a URI published to a call then
/// carries: the sockets the core can bind — the loopback IPv4 socket, another loopback address
/// and port, the IPv6 loopback socket, the zone RFC 6761 reserves for that interface, that
/// interface with no port stated — and a process served on no port at all, which reports the
/// unserved base (`smithy_server_runtime::UNSERVED_URL_BASE`, a host RFC 6761 reserves so that
/// nothing resolves it).
///
/// Every row publishes the same host: the SOCKET this emulator answers the registry API on,
/// which the core binds on its own interface whatever base the control plane is served at. That
/// is the rule this table drives — the value follows the address that API is answered at rather
/// than the endpoint a call arrived on, a name minted for the registry or AWS's own gallery
/// domain.
const SERVED_BASES: [(&str, Option<&str>, &str); 6] = [
    (
        "served on the loopback IPv4 socket the core binds",
        Some(SERVED_URL_BASE),
        PUBLISHED_HOST,
    ),
    (
        "served on another loopback address and port",
        Some("https://127.3.2.1:34427"),
        PUBLISHED_HOST,
    ),
    (
        "served on the loopback IPv6 socket",
        Some("https://[::1]:38001"),
        PUBLISHED_HOST,
    ),
    (
        "served under the zone reserved for that interface",
        Some("https://localhost:39355"),
        PUBLISHED_HOST,
    ),
    (
        "served on the loopback interface with no port stated",
        Some("https://127.0.0.1"),
        PUBLISHED_HOST,
    ),
    ("served on no port at all", None, PUBLISHED_HOST),
];

/// The authority an emulator served on no port at all answers under — the host of the base such
/// a process reports for itself, a host RFC 6761 reserves so that nothing resolves it.
const UNSERVED_AUTHORITY: &str = "emulator.invalid";

#[tokio::test]
async fn the_published_authority_is_the_served_address_of_the_registry_api() {
    // RULE's other side: what is published is the address this process SERVES the gallery's
    // registry API on — never a domain of AWS's own, and never a name over a zone a client's
    // resolver answers nothing under — WHEREVER this emulator's own endpoint is, because the
    // plane has an address of its own.
    // The rows serve one emulator per form of that endpoint, crossed with the repository-name
    // forms the modelled `RepositoryName` pattern admits.
    assert_eq!(
        service_common::data_plane_addressing::url_authority(
            smithy_server_runtime::UNSERVED_URL_BASE
        ),
        UNSERVED_AUTHORITY,
        "expected the host of the base an unserved emulator reports, got {:?}",
        smithy_server_runtime::UNSERVED_URL_BASE
    );
    for (case, base, published_host) in SERVED_BASES {
        let (router, engine) = emulator_served_at(base);
        let registries = call_unaddressed(&router, case, "DescribeRegistries", json!({})).await;
        let published = published_authority(&engine, case);
        assert_eq!(
            service_common::data_plane_addressing::host_only(&published),
            published_host,
            "case {case:?}: expected the host the registry API's own socket is dialable at, got \
             {published:?}"
        );
        let registry_uri = string_at(
            case,
            &registries["registries"][0]["registryUri"],
            "registries[0].registryUri",
        );
        assert_eq!(
            registry_uri,
            format!("{published}/{}", registry_alias()),
            "case {case:?}: expected the serving address scoped by the registry's alias, got \
             {registry_uri:?}"
        );

        for name in REPOSITORY_NAMES {
            let case = format!("{case}, repository {name}");
            let expected = format!("{registry_uri}/{name}");
            let created = call_unaddressed(
                &router,
                &case,
                "CreateRepository",
                json!({"repositoryName": name}),
            )
            .await;
            let deleted = call_unaddressed(
                &router,
                &case,
                "DeleteRepository",
                json!({"repositoryName": name}),
            )
            .await;
            for (operation, repository) in [
                ("CreateRepository", &created["repository"]),
                ("DeleteRepository", &deleted["repository"]),
            ] {
                let uri = string_at(&case, &repository["repositoryUri"], "repositoryUri");
                assert_eq!(
                    uri, expected,
                    "case {case:?}: expected {operation} to publish {expected:?}, got {uri:?}"
                );
                dialled(&case, &uri, &published);
            }
        }
    }
}

/// The claims a caller can make about the endpoint it reached, for the cross below: the socket
/// the emulator of that row is served on is NOT among them — each of these names somewhere else,
/// which is what makes the cross worth driving.
///
/// (case, the `Host` the call states)
const CLAIMED_ENDPOINTS: [(&str, Option<&str>); 4] = [
    ("claiming the gallery AWS serves", Some(GALLERY_HOST)),
    (
        "claiming the public-registry labels over a zone of its own",
        Some("public.ecr.gallery.example.test"),
    ),
    (
        "claiming a loopback socket on a port nothing here bound",
        Some("localhost:42899"),
    ),
    ("claiming no endpoint at all", None),
];

#[tokio::test]
async fn one_served_address_is_published_wherever_served_and_whatever_is_claimed() {
    // RULE, over the CROSS the two tables above drive one half of each: the authority published
    // is the address this emulator is SERVED at, and a claim about the
    // endpoint the caller reached changes none of it. A published value that followed
    // the caller's claim fails here on every served address
    // at once.
    //
    // The rows are the served addresses of `SERVED_BASES` crossed with `CLAIMED_ENDPOINTS`,
    // over two repository-name forms the modelled `RepositoryName` pattern admits — a flat name
    // and a namespaced one, whose own `/` a reader must not mistake for the registry's.
    for (served_case, base, _published) in SERVED_BASES {
        for (claim_case, host) in CLAIMED_ENDPOINTS {
            let (router, engine) = emulator_served_at(base);
            let case = format!("{served_case}, {claim_case}");
            let registries = call_addressed(
                &router,
                &case,
                host,
                None,
                "DescribeRegistries",
                json!({}),
            )
            .await;
            let published = published_authority(&engine, &case);
            let registry_uri = string_at(
                &case,
                &registries["registries"][0]["registryUri"],
                "registries[0].registryUri",
            );
            assert_eq!(
                registry_uri,
                format!("{published}/{}", registry_alias()),
                "case {case:?}: expected the address this emulator serves the gallery's registry \
                 API on, scoped by the registry's alias, got {registry_uri:?}"
            );
            dialled(&case, &registry_uri, &published);

            for name in ["nginx", "project-a/nginx-web-app"] {
                let case = format!("{case}, repository {name}");
                let created = call_addressed(
                    &router,
                    &case,
                    host,
                    None,
                    "CreateRepository",
                    json!({"repositoryName": name}),
                )
                .await;
                let described = call_addressed(
                    &router,
                    &case,
                    host,
                    None,
                    "DescribeRepositories",
                    json!({"repositoryNames": [name]}),
                )
                .await;
                let expected = format!("{registry_uri}/{name}");
                for (operation, repository) in [
                    ("CreateRepository", &created["repository"]),
                    (
                        "DescribeRepositories",
                        &described["repositories"][0],
                    ),
                ] {
                    let uri = string_at(&case, &repository["repositoryUri"], "repositoryUri");
                    assert_eq!(
                        uri, expected,
                        "case {case:?}: expected {operation} to publish {expected:?}, got {uri:?}"
                    );
                    dialled(&case, &uri, &published);
                    // Nothing the request claimed reaches the value, and neither does the port
                    // this emulator is served on.
                    if let Some(host) = host {
                        assert!(
                            !uri.contains(host),
                            "case {case:?}: expected {operation} to publish nothing the request \
                             stated ({host:?}), got {uri:?}"
                        );
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn the_registry_alias_every_published_uri_carries_is_the_identifier_aws_assigns() {
    // RULE's other half: the alias scoping every published URI is the opaque identifier the
    // registry was assigned — reported on `Registry$aliases` as both the primary and the
    // default alias — and the same one in every operation that publishes a URI.
    let (router, engine) = emulator_with_engine();
    let endpoints = endpoints();
    let endpoint = &endpoints[0];
    let described = call_at(&router, endpoint, "DescribeRegistries", json!({})).await;
    let published_at = published_authority(&engine, endpoint.case);
    let registry = &described["registries"][0];
    let reported = string_at(
        endpoint.case,
        &registry["aliases"][0]["name"],
        "aliases[0].name",
    );
    assert_alias_form("the alias the registry reports", &reported);
    assert_eq!(
        reported,
        registry_alias(),
        "expected the alias this account's registry is assigned, got {reported:?}"
    );
    for flag in ["primaryRegistryAlias", "defaultRegistryAlias"] {
        assert_eq!(
            registry["aliases"][0][flag],
            json!(true),
            "expected the assigned alias to be flagged {flag}, got {described}"
        );
    }

    for name in REPOSITORY_NAMES {
        let case = format!("repository {name}");
        let created = call_at(
            &router,
            endpoint,
            "CreateRepository",
            json!({"repositoryName": name}),
        )
        .await;
        let listed = call_at(&router, endpoint, "DescribeRepositories", json!({})).await;
        let deleted = call_at(
            &router,
            endpoint,
            "DeleteRepository",
            json!({"repositoryName": name}),
        )
        .await;
        let published = [
            ("CreateRepository", created["repository"].clone()),
            (
                "DescribeRepositories",
                listed["repositories"]
                    .as_array()
                    .and_then(|page| {
                        page.iter()
                            .find(|repository| repository["repositoryName"] == json!(name))
                            .cloned()
                    })
                    .unwrap_or_else(|| panic!("case {case:?}: expected it listed, got {listed}")),
            ),
            ("DeleteRepository", deleted["repository"].clone()),
        ];
        for (operation, repository) in published {
            let uri = string_at(&case, &repository["repositoryUri"], "repositoryUri");
            let (_authority, path) = dialled(&case, &uri, &published_at);
            let alias = path
                .split_once('/')
                .map(|(alias, _repository)| alias.to_string())
                .unwrap_or_else(|| panic!("case {case:?}: {uri:?} names no repository"));
            assert_alias_form(&format!("{operation} on {case}"), &alias);
            assert_eq!(
                alias, reported,
                "case {case:?}: expected {operation} to scope {uri:?} by the alias the \
                 registry reports, got {alias:?}"
            );
        }
    }
}

/// The page sizes a paginated read of the repositories is driven at.
///
/// `DescribeRepositories$maxResults` is modelled `range 1..1000` (source:
/// `smithy_query(query="operation", operation="DescribeRepositories")`), so the rows span its
/// published lower bound, sizes that split the stored repositories unevenly, the size that is
/// exactly the number held, and the published upper bound, which holds them all in one page.
const PAGE_SIZES: [usize; 5] = [1, 2, 3, REPOSITORY_NAMES.len(), 1000];

/// Every `(repositoryName, repositoryUri)` pair one `DescribeRepositories` page carries, in
/// the order the page carries them — the two members a client has to read TOGETHER, since the
/// URI names the repository the same element names.
fn page_pairs(case: &str, answered: &Value) -> Vec<(String, String)> {
    answered["repositories"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a page of repositories, got {answered}"))
        .iter()
        .map(|repository| {
            (
                string_at(case, &repository["repositoryName"], "repositoryName"),
                string_at(case, &repository["repositoryUri"], "repositoryUri"),
            )
        })
        .collect()
}

#[tokio::test]
async fn every_element_of_a_page_publishes_its_own_repositorys_uri() {
    // RULE element by element: a page of repositories carries, for each element, the
    // registry's URI followed by THAT element's own name — on the whole page, on every page
    // of a `maxResults` walk, and on what is left after a delete.
    let (router, engine) = emulator_with_engine();
    let case = "a registry holding several repositories";
    for name in REPOSITORY_NAMES {
        call_unaddressed(
            &router,
            case,
            "CreateRepository",
            json!({"repositoryName": name}),
        )
        .await;
    }
    // Every call in this test states no endpoint of its own; what is published is the
    // address this emulator serves the gallery's registry API on, whatever it states.
    let published_at = published_authority(&engine, case);
    let registry_uri = format!("{published_at}/{}", registry_alias());

    let whole = call_unaddressed(&router, case, "DescribeRepositories", json!({})).await;
    for (name, uri) in page_pairs(case, &whole) {
        assert_eq!(
            uri,
            format!("{registry_uri}/{name}"),
            "case {case:?}: expected the element named {name:?} to publish its own URI, got \
             {uri:?}"
        );
        dialled(case, &uri, &published_at);
    }

    for page_size in PAGE_SIZES {
        let case = format!("maxResults {page_size}");
        let mut walked: Vec<(String, String)> = Vec::new();
        let mut next_token: Option<String> = None;
        // One request per repository at the smallest page size, plus the request that finds
        // the walk already finished, so a token that fails to advance ends the loop rather
        // than spinning here.
        for _ in 0..=REPOSITORY_NAMES.len() {
            let mut request = json!({"maxResults": page_size});
            if let Some(token) = next_token.as_deref() {
                request["nextToken"] = json!(token);
            }
            let answered =
                call_unaddressed(&router, &case, "DescribeRepositories", request).await;
            walked.extend(page_pairs(&case, &answered));
            next_token = answered["nextToken"].as_str().map(str::to_string);
            if next_token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked.len(),
            REPOSITORY_NAMES.len(),
            "case {case:?}: expected every repository once over the walk, got {walked:?}"
        );
        for (name, uri) in &walked {
            assert_eq!(
                *uri,
                format!("{registry_uri}/{name}"),
                "case {case:?}: expected the element named {name:?} to publish its own URI, \
                 got {uri:?}"
            );
        }
    }

    // What is left after a delete publishes the same composition, and the deleted repository
    // is gone from the page rather than renamed onto a neighbour's URI.
    let removed = REPOSITORY_NAMES[0];
    call_unaddressed(
        &router,
        "after a delete",
        "DeleteRepository",
        json!({"repositoryName": removed}),
    )
    .await;
    let left = call_unaddressed(&router, "after a delete", "DescribeRepositories", json!({})).await;
    let pairs = page_pairs("after a delete", &left);
    assert_eq!(
        pairs.len(),
        REPOSITORY_NAMES.len() - 1,
        "case \"after a delete\": expected the remaining repositories, got {pairs:?}"
    );
    for (name, uri) in pairs {
        assert_ne!(
            name, removed,
            "case \"after a delete\": expected the deleted repository gone, got {uri:?}"
        );
        assert_eq!(
            uri,
            format!("{registry_uri}/{name}"),
            "case \"after a delete\": expected the element named {name:?} to publish its own \
             URI, got {uri:?}"
        );
    }
}

/// The seed the cases below are DRAWN with, named in every assertion they make so a failure
/// is reproducible from its message alone. Thirty-two bytes, which is what the generator's
/// RNG takes.
const DRAWN_SEED: &str = "ecr-public gallery address seed.";

/// How many drawn cases the composition property is driven over: bounded, because each case
/// stands an emulator up and drives several calls through it.
const DRAWN_COMPOSITION_CASES: usize = 16;

/// The hosts a drawn endpoint is built on: the loopback interface in each spelling the core
/// binds, the unspecified address a wildcard bind answers on, a routable literal, the gallery
/// AWS serves, a host AWS publishes an endpoint at, a host whose first label the front door
/// reads as a service, names an operator may point a client at, and the public-registry form a
/// client may hold from an older reference or a hand-written container definition — the fixed
/// labels over another zone once and twice. Not one of them reaches the published value: that
/// is what the property below asserts.
///
/// Every one is URI-safe, because a drawn endpoint travels either on the `Host` field or as the
/// authority of an absolute-form request target.
const DRAWN_HOSTS: &[&str] = &[
    "127.0.0.1",
    "localhost",
    "[::1]",
    "0.0.0.0",
    "10.1.2.3",
    GALLERY_HOST,
    "api.ecr-public.us-east-1.amazonaws.com",
    "ecr.localhost",
    "emulator.internal",
    "gallery.example.test",
    "public.ecr.localhost",
    "public.ecr.public.ecr.localhost",
];

/// The ports a drawn endpoint may carry: the bounds of the port range, the port this suite's
/// emulator is served on, and values either side of it. A drawn endpoint may also carry none,
/// which is how a client that assumes the implicit HTTPS port states one.
const DRAWN_PORTS: &[u16] = &[1, 443, 8443, 9297, 39355, 65535];

/// The characters a drawn repository name is spelled with, and the separators it may carry
/// inside a segment: a sample of the classes the modelled `RepositoryName` pattern
/// `^(?:[a-z0-9]+(?:[._-][a-z0-9]+)*/)*[a-z0-9]+(?:[._-][a-z0-9]+)*$` admits. Source: the
/// model, via `smithy_query(query="shape", shape="Repository")`.
const DRAWN_NAME_CHARACTERS: &[char] = &['a', 'm', 'z', '0', '7', '9'];
const DRAWN_NAME_SEPARATORS: &[char] = &['.', '_', '-'];

/// One drawn case: the endpoint a caller states, where that endpoint travels, and the name it
/// asks a repository for.
#[derive(Debug, Clone)]
struct DrawnCase {
    host: Option<String>,
    uri_authority: Option<String>,
    name: String,
}

impl DrawnCase {
    /// How this case reads in an assertion: the seed it was drawn with and everything the
    /// request states, so the case can be reproduced and told from its neighbours.
    fn described(&self) -> String {
        format!(
            "seed {DRAWN_SEED:?}, Host {:?}, request-URI authority {:?}, repository {:?}",
            self.host, self.uri_authority, self.name
        )
    }
}

/// Repository names the modelled `RepositoryName` pattern admits: one to three `/`-separated
/// namespace segments, each one to three atoms of two to five characters joined by the
/// separators the pattern allows. Every drawn name is therefore at least the two characters
/// the modelled length floor asks for and far inside its 205-character ceiling.
fn drawn_name_strategy() -> impl proptest::strategy::Strategy<Value = String> {
    use proptest::strategy::Strategy;

    let atom = proptest::collection::vec(proptest::sample::select(DRAWN_NAME_CHARACTERS), 2..=5)
        .prop_map(|characters| characters.into_iter().collect::<String>());
    let segment = (
        atom.clone(),
        proptest::collection::vec(
            (proptest::sample::select(DRAWN_NAME_SEPARATORS), atom),
            0..=2,
        ),
    )
        .prop_map(|(head, tail)| {
            let mut segment = head;
            for (separator, atom) in tail {
                segment.push(separator);
                segment.push_str(&atom);
            }
            segment
        });
    proptest::collection::vec(segment, 1..=3).prop_map(|segments| segments.join("/"))
}

/// Cases over [`DRAWN_HOSTS`] crossed with [`DRAWN_PORTS`] (or no port), the two places a
/// request states the endpoint it reached, and [`drawn_name_strategy`].
fn drawn_case_strategy() -> impl proptest::strategy::Strategy<Value = DrawnCase> {
    use proptest::strategy::Strategy;

    (
        proptest::sample::select(DRAWN_HOSTS),
        proptest::option::of(proptest::sample::select(DRAWN_PORTS)),
        proptest::bool::ANY,
        drawn_name_strategy(),
    )
        .prop_map(|(host, port, on_the_request_uri, name)| {
            let endpoint = match port {
                Some(port) => format!("{host}:{port}"),
                None => host.to_string(),
            };
            match on_the_request_uri {
                true => DrawnCase {
                    host: None,
                    uri_authority: Some(endpoint),
                    name,
                },
                false => DrawnCase {
                    host: Some(endpoint),
                    uri_authority: None,
                    name,
                },
            }
        })
}

/// `count` cases from [`drawn_case_strategy`], drawn with [`DRAWN_SEED`]. Nothing is written
/// to disk: failure persistence is off and the drawn cases are values.
fn drawn_cases(count: usize) -> Vec<DrawnCase> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        DRAWN_SEED.len(),
        32,
        "the generator's seed is 32 bytes, got {}",
        DRAWN_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            cases: count as u32,
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, DRAWN_SEED.as_bytes()),
    );
    let strategy = drawn_case_strategy();
    (0..count)
        .map(|case| {
            strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {DRAWN_SEED:?}: case {case} could not be drawn: {error}")
                })
                .current()
        })
        .collect()
}

#[tokio::test]
async fn every_drawn_endpoint_and_repository_name_publishes_the_served_address_composition() {
    // RULE, over DRAWN inputs rather than a written list: whatever endpoint a caller states and
    // whichever name the modelled `RepositoryName` pattern admits, `registryUri` is the address
    // the gallery's registry API is answered at, scoped by the
    // registry's
    // alias, and every `repositoryUri` is that registryUri followed by that repository's own
    // name, on the create, on both read shapes and on the delete. No drawn case is the recorded
    // request.
    for case in drawn_cases(DRAWN_COMPOSITION_CASES) {
        let described = case.described();
        let (router, engine) = emulator_with_engine();
        let host = case.host.as_deref();
        let uri_authority = case.uri_authority.as_deref();
        let registries = call_addressed(
            &router,
            &described,
            host,
            uri_authority,
            "DescribeRegistries",
            json!({}),
        )
        .await;
        let registry_uri = string_at(
            &described,
            &registries["registries"][0]["registryUri"],
            "registries[0].registryUri",
        );
        // The authority is the address this emulator serves the gallery's registry API on,
        // whatever this case stated about the endpoint it reached.
        let answered_at = published_authority(&engine, &described);
        let (_authority, path) = dialled(&described, &registry_uri, &answered_at);
        assert_eq!(
            path,
            registry_alias(),
            "case {described:?}: expected the registry's alias behind the address it is answered \
             at, got {registry_uri:?}"
        );

        let name = case.name.as_str();
        let created = call_addressed(
            &router,
            &described,
            host,
            uri_authority,
            "CreateRepository",
            json!({"repositoryName": name}),
        )
        .await;
        let named = call_addressed(
            &router,
            &described,
            host,
            uri_authority,
            "DescribeRepositories",
            json!({"repositoryNames": [name]}),
        )
        .await;
        let page = call_addressed(
            &router,
            &described,
            host,
            uri_authority,
            "DescribeRepositories",
            json!({}),
        )
        .await;
        let deleted = call_addressed(
            &router,
            &described,
            host,
            uri_authority,
            "DeleteRepository",
            json!({"repositoryName": name}),
        )
        .await;
        let expected = format!("{registry_uri}/{name}");
        for (operation, repository) in [
            ("CreateRepository", created["repository"].clone()),
            (
                "DescribeRepositories by name",
                named["repositories"][0].clone(),
            ),
            ("DescribeRepositories", page["repositories"][0].clone()),
            ("DeleteRepository", deleted["repository"].clone()),
        ] {
            let uri = string_at(&described, &repository["repositoryUri"], "repositoryUri");
            assert_eq!(
                uri, expected,
                "case {described:?}: expected {operation} to publish {expected:?}, got {uri:?}"
            );
            dialled(&described, &uri, &answered_at);
        }
    }
}

/// The constructs that would make this service reach for something outside itself, each with
/// the name a reader can look for: an outbound HTTP client, a socket dial, a name resolution, a
/// datagram socket and a process spawn.
///
/// Spelled out here rather than imported, because the point is that none of them appears in
/// this crate's own sources — see
/// [`what_this_service_publishes_is_answered_in_process_and_reached_for_by_nothing`].
const OUTBOUND_CONSTRUCTS: [(&str, &str); 7] = [
    ("an outbound HTTP client", "reqwest"),
    ("a hyper client", "hyper::client"),
    ("a hyper-util client", "hyper_util::client"),
    ("a TCP dial", "TcpStream"),
    ("a datagram socket", "UdpSocket"),
    ("a name resolution", "to_socket_addrs"),
    ("a process spawn", "Command::new"),
];

/// Every `.rs` file of this crate's `src/`, as `(path, source)`.
fn crate_sources() -> Vec<(String, String)> {
    fn walk(directory: &std::path::Path, out: &mut Vec<(String, String)>) {
        let entries = std::fs::read_dir(directory)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", directory.display()));
        for entry in entries {
            let path = entry
                .unwrap_or_else(|error| panic!("cannot read {}: {error}", directory.display()))
                .path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let source = std::fs::read_to_string(&path)
                    .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
                out.push((path.display().to_string(), source));
            }
        }
    }

    let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    walk(&source_root, &mut out);
    assert!(
        !out.is_empty(),
        "expected this crate's sources under {}, found none",
        source_root.display()
    );
    out
}

#[tokio::test]
async fn what_this_service_publishes_is_answered_in_process_and_reached_for_by_nothing() {
    // The other half of publishing a NAME rather than a socket of this process: the value is
    // resolved HERE, and nothing in this service reaches for it.
    //
    // First half — a reference composed on the published URI is answered out of what this
    // registry holds, with no connection of any kind: the image pushed through the API is the
    // digest the in-process reading resolves, and a repository this registry does not hold is
    // refused by that same reading rather than looked for elsewhere.
    let (router, engine) = emulator_with_engine();
    let case = "a reference composed on what was published";
    let name = "answered/in-process";
    let created = call_unaddressed(
        &router,
        case,
        "CreateRepository",
        json!({"repositoryName": name}),
    )
    .await;
    let published = string_at(
        case,
        &created["repository"]["repositoryUri"],
        "repository.repositoryUri",
    );
    let pushed = call_unaddressed(
        &router,
        case,
        "PutImage",
        json!({
            "repositoryName": name,
            "imageManifest": json!({"schemaVersion": 2, "layers": []}).to_string(),
            "imageTag": "latest",
        }),
    )
    .await;
    let digest = string_at(
        case,
        &pushed["image"]["imageId"]["imageDigest"],
        "image.imageId.imageDigest",
    );
    let reference = format!("{published}:latest");
    let parsed = gallery_pull::parse_gallery_reference(&reference).unwrap_or_else(|| {
        panic!("case {case:?}: expected {reference:?} to name this gallery")
    });
    let served = gallery_pull::serve_pull(&*engine, &parsed);
    assert_eq!(
        served,
        Ok(Some(digest.clone())),
        "case {case:?}: expected {reference:?} to be answered from this registry's own store, \
         got {served:?}"
    );
    let absent = format!("{SERVED_ENDPOINT}/{}/held/nowhere:latest", registry_alias());
    let absent_reference = gallery_pull::parse_gallery_reference(&absent)
        .unwrap_or_else(|| panic!("case {case:?}: expected {absent:?} to name this gallery"));
    assert!(
        gallery_pull::serve_pull(&*engine, &absent_reference).is_err(),
        "case {case:?}: expected {absent:?} to be refused by this registry rather than looked \
         for anywhere else"
    );

    // Second half — this crate's own sources carry none of the constructs that would reach
    // outside the process, so no published address is ever dialled, resolved or handed to a
    // subprocess from here. Asserted over the sources rather than argued in a comment, so a
    // later change that adds one fails this case.
    let sources = crate_sources();
    for (what, construct) in OUTBOUND_CONSTRUCTS {
        let found: Vec<&str> = sources
            .iter()
            .filter(|(_path, source)| source.contains(construct))
            .map(|(path, _source)| path.as_str())
            .collect();
        assert!(
            found.is_empty(),
            "case {what:?}: expected no {construct:?} in this service's sources, found it in \
             {found:?}"
        );
    }
}
