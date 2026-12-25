// SPDX-License-Identifier: CC0-1.0

//! WHICH of the two spellings of this gallery is published: the ADDRESS its registry API is
//! answered at, never a registry NAME composed over that address.
//!
//! The rule under test: `Repository$repositoryUri` is "The URI for the repository. You can use
//! this URI for container image `push` and `pull` operations" and `Registry$registryUri` is the
//! registry-wide prefix it is built on (`smithy_query(query="shape", shape="Registry,Repository")`),
//! so the authority a client splits out of either is DIALLED — it resolves the authority and
//! opens a connection to it. What is published is therefore the `host:port` the CORE reports the
//! socket serving that API is dialable at, BYTE FOR BYTE: nothing is prefixed to it and nothing
//! is dropped from it. A name minted for the registry over that address — the labels a
//! public-registry authority carries, written over the zone the serving address is announced in
//! — reads like the production gallery and is an address nothing in the emulated environment
//! hands a client back: a resolver that answers the reserved loopback name itself answers
//! nothing beneath it, so such a value fails a client before any connection is attempted while
//! the control plane reports the repository as created.
//!
//! The rows span what the rule generalises over: the base this emulator's own API is served at
//! (each loopback spelling the core binds, another loopback address and port, and a process
//! served on no port at all), the operation publishing the URI (`DescribeRegistries`,
//! `CreateRepository`, `DescribeRepositories` and the `DeleteRepository` echo) and the
//! repository-name forms the modelled `RepositoryName` pattern admits. Each row reads the
//! socket's own address out of the store and asserts both halves at once: the published value IS
//! that address, and it is NOT the name those labels would make over it.
//!
//! What a client then reaches by dialling the value is the sibling `dialled_authority` suite's
//! question, asserted there over a real connection to this emulator's own socket; this suite
//! asserts the two things a client needs before that connection is possible at all — that the
//! value RESOLVES, and that every address it resolves to is the interface this emulator's
//! listeners are bound on.

use std::net::ToSocketAddrs;
use std::sync::Arc;

use serde_json::json;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::registry_address;

use super::served_authority::string_at;
use super::{call_unaddressed, emulator_served_at};
use crate::repository_image_lifecycle::registry_alias;

/// The bases this emulator's own API is served at, spanning the sockets the core can bind and a
/// process served on no port at all (`smithy_server_runtime::UNSERVED_URL_BASE`). The gallery's
/// registry API has a socket of its OWN whichever of them the control plane answers at, which is
/// why every row publishes that socket's address rather than the base named here.
const SERVED_BASES: [(&str, Option<&str>); 5] = [
    ("served on the loopback IPv4 socket the core binds", Some("https://127.0.0.1:9297")),
    ("served on another loopback address and port", Some("https://127.3.2.1:34427")),
    ("served on the loopback IPv6 socket", Some("https://[::1]:38001")),
    ("served under the zone reserved for that interface", Some("https://localhost:39355")),
    ("served on no port at all", None),
];

/// The repository names each row creates: the shortest the modelled `RepositoryName` length
/// bound allows, a flat name, one carrying the separators the pattern admits, and a namespaced
/// name whose own `/` a reader must not mistake for the registry's. Source: the model, via
/// `smithy_query(query="shape", shape="Repository")`.
const REPOSITORY_NAMES: [&str; 4] = ["ab", "nginx", "team.app_v1-2", "project-a/nginx-web-app"];

/// The `host:port` the core reports the gallery's registry socket is dialable at, read out of
/// the store the router was built over — the value this suite holds every published URI to.
///
/// Read from the store rather than predicted, because the CORE assigns that socket's port.
fn served_socket_address(engine: &Arc<engine::InMemoryEngine>, case: &str) -> String {
    state::service_state(&**engine)
        .unwrap_or_else(|| panic!("case {case:?}: the ecr-public store is reachable"))
        .lock()
        .gallery_socket
        .as_ref()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the gallery's own socket to have been opened")
        })
        .address()
        .to_string()
}

/// Assert `authority` is the address `served_at` names and not a registry name composed over it,
/// and that a client dialling it opens a connection.
fn assert_is_the_served_socket(case: &str, authority: &str, served_at: &str) {
    assert_eq!(
        authority, served_at,
        "case {case:?}: expected the address the registry API is answered at, got {authority:?}"
    );
    // The regression this suite guards: the labels a public-registry authority carries, written
    // over the zone the serving address is announced in, make a name NOTHING hands a client back
    // to this socket. Whatever that name is for this row, it is not what is published.
    let minted = registry_address::gallery_host_in_zone(
        &service_common::data_plane_addressing::announced_zone_of_authority(
            service_common::data_plane_addressing::host_only(served_at),
        ),
    );
    assert!(
        !service_common::data_plane_addressing::host_only(authority)
            .eq_ignore_ascii_case(&minted),
        "case {case:?}: expected the served address rather than the registry name {minted:?} \
         composed over it, got {authority:?}"
    );
    // Both halves of an address a client dials: a host of the interface this emulator's
    // listeners are bound on, and the port the core assigned that socket.
    assert!(
        service_common::data_plane_addressing::authority_names_a_bound_socket(authority),
        "case {case:?}: expected a socket this emulator answers on, port included, got \
         {authority:?}"
    );
    let resolved: Vec<std::net::SocketAddr> = authority
        .to_socket_addrs()
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected {authority:?} to resolve, it does not: {error}")
        })
        .collect();
    assert!(
        !resolved.is_empty() && resolved.iter().all(|address| address.ip().is_loopback()),
        "case {case:?}: expected {authority:?} to resolve to the interface this emulator's \
         listeners are bound on, it resolved to {resolved:?}"
    );
}

#[tokio::test]
async fn every_published_uri_leads_with_the_socket_the_registry_api_is_served_on() {
    // RULE: the authority of every URI this registry publishes is the `host:port` the core
    // reports the gallery's registry socket is dialable at — not a registry name composed over
    // that address — for every base this emulator's own API is served at, on each operation that
    // publishes one, and for every repository-name form the model admits.
    for (case, base) in SERVED_BASES {
        let (router, engine) = emulator_served_at(base);
        let registries = call_unaddressed(&router, case, "DescribeRegistries", json!({})).await;
        let served_at = served_socket_address(&engine, case);
        let registry_uri = string_at(case, &registries, &["registries", "0", "registryUri"]);
        let (authority, path) = registry_uri
            .split_once('/')
            .unwrap_or_else(|| panic!("case {case:?}: {registry_uri:?} names no path"));
        assert_is_the_served_socket(case, authority, &served_at);
        assert_eq!(
            path,
            registry_alias(),
            "case {case:?}: expected the registry's own alias behind its address, got {path:?}"
        );

        for name in REPOSITORY_NAMES {
            let row = format!("{case}, repository {name}");
            let created = call_unaddressed(
                &router,
                &row,
                "CreateRepository",
                json!({"repositoryName": name}),
            )
            .await;
            let described = call_unaddressed(
                &router,
                &row,
                "DescribeRepositories",
                json!({"repositoryNames": [name]}),
            )
            .await;
            let deleted = call_unaddressed(
                &router,
                &row,
                "DeleteRepository",
                json!({"repositoryName": name}),
            )
            .await;
            for (operation, uri) in [
                (
                    "CreateRepository",
                    string_at(&row, &created, &["repository", "repositoryUri"]),
                ),
                (
                    "DescribeRepositories",
                    string_at(&row, &described, &["repositories", "0", "repositoryUri"]),
                ),
                (
                    "DeleteRepository",
                    string_at(&row, &deleted, &["repository", "repositoryUri"]),
                ),
            ] {
                let row = format!("{row}, {operation}");
                let (authority, path) = uri
                    .split_once('/')
                    .unwrap_or_else(|| panic!("case {row:?}: {uri:?} names no path"));
                assert_is_the_served_socket(&row, authority, &served_at);
                // The composition AWS documents, over the one authority: the registry's URI,
                // then the repository's own name.
                assert_eq!(
                    path,
                    format!("{}/{name}", registry_alias()),
                    "case {row:?}: expected the alias-scoped repository path, got {path:?}"
                );
                assert_eq!(
                    uri,
                    format!("{registry_uri}/{name}"),
                    "case {row:?}: expected the registry URI followed by {name:?}, got {uri:?}"
                );
            }
        }
    }
}
