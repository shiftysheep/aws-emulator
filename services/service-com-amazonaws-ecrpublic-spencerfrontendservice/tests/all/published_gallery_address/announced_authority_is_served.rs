// SPDX-License-Identifier: CC0-1.0

//! EVERY site that publishes a gallery URI announces one authority, and that authority is
//! answered by the listener this emulator serves the registry API on.
//!
//! The rule under test: `Registry$registryUri` is "The URI of a public registry. The URI contains
//! a universal prefix and the registry alias" and `Repository$repositoryUri` is "The URI for the
//! repository. You can use this URI for container image `push` and `pull` operations"
//! (`smithy_query(query="shape", shape="Registry,Repository")`), so what either member leads with
//! is DIALLED: a client splits the authority off before the first `/`, resolves it, opens a
//! connection to it and speaks the registry API there. The authority is therefore an address this
//! emulator ANSWERS that API at — it resolves to the interface this emulator's listeners are
//! bound on and the socket behind it answers the `/v2/` handshake — and it is the SAME address at
//! every site that publishes one, so `repositoryUri == registryUri + "/" + repositoryName` holds
//! across the operations a client mixes freely.
//!
//! The sibling suites assert the VALUE each site publishes and dial the registry's own URI. This
//! one asserts the two legs TOGETHER — the composition and a live connection to what was
//! announced — at every response-shaping site that publishes such a URI, because the authority is
//! composed per response rather than stored: the `CreateRepository` answer, the
//! `DeleteRepository` echo, each element of an unfiltered `DescribeRepositories` page, a read
//! filtered by one `repositoryName`, and every element of every page of a `maxResults` walk. A
//! page is where a per-element composer would show: each element carries its OWN repository name
//! behind the one authority.
//!
//! What a client does with the value is the last leg: the authority announced is dialled, the
//! `401` challenge it answers is read, a token is fetched anonymously from the realm that
//! challenge names — which is what makes a public repository publicly pullable — and the
//! alias-scoped path each published URI carries is asked of the registry API at that address. A
//! repository this registry holds answers its own tag listing there; the one whose deletion was
//! echoed answers `NAME_UNKNOWN` at the very same address, so the echoed authority is served and
//! the record behind it is gone.

use serde_json::{json, Value};

use super::dialled_authority::{challenge, dial, field, path_of, resolved};
use super::served_authority::{published_authority, string_at};
use super::{call_unaddressed, emulator_served_at};
use crate::repository_image_lifecycle::{registry_alias, REGISTRY_ID};

/// The base this emulator's own control plane is served at while the rows below are driven. What
/// is published follows the socket the core bound for the gallery's registry API rather than this
/// base, which is the sibling suites' subject; one base is enough here.
const SERVED_BASE: &str = "https://127.0.0.1:9297";

/// The repositories every site below publishes a URI for, spanning the forms the modelled
/// `RepositoryName` pattern admits: the shortest its length bound allows, a flat name, and a
/// namespaced name whose own `/` a reader must not mistake for the registry's. Source: the model,
/// via `smithy_query(query="shape", shape="Repository")`.
const REPOSITORY_NAMES: [&str; 3] = ["ab", "nginx", "project-a/nginx-web-app"];

/// How many repositories one page of the walk carries — fewer than the registry holds, so the
/// listing pages. Well inside the modelled `DescribeRepositoriesRequest$maxResults` range
/// (1..1000; source: `smithy_query(query="operation", operation="DescribeRepositories")`).
const PAGE_SIZE: u64 = 2;

/// The Region every call in this suite is signed for, and a string no published authority may
/// carry: a public registry is one global registry, so no Region belongs in one.
const SIGNED_REGION: &str = "us-east-1";

/// The label the PRIVATE registry's authority carries (`<account>.dkr.ecr.<region>`) and a public
/// one never does.
const PRIVATE_REGISTRY_LABEL: &str = "dkr";

/// One URI a response published, and which response shaped it.
struct Announced {
    /// The site that published it — the operation, and where in its answer the value sat.
    site: String,
    /// The value as published.
    uri: String,
    /// The repository the URI names, as the request spelled it.
    repository: String,
}

/// Assert the composition AWS documents over the authority `registry_uri` leads with, and report
/// the authority the value announces.
///
/// The authority is read off the value itself rather than recomputed: a published URI is
/// `<authority>/<alias>/<name>`, so the value has to BE the registry's URI followed by the
/// repository's own name, and the authority has to be the registry's — one composer, not one per
/// response.
fn announced_authority(announced: &Announced, registry_uri: &str) -> String {
    let site = &announced.site;
    let uri = &announced.uri;
    let registry_authority = registry_uri.split('/').next().unwrap_or_default();
    let (authority, path) = uri
        .split_once('/')
        .unwrap_or_else(|| panic!("case {site:?}: {uri:?} names no path"));
    assert_eq!(
        authority, registry_authority,
        "case {site:?}: expected the one authority this registry publishes, got {authority:?} in \
         {uri:?}"
    );
    assert_eq!(
        path,
        format!("{}/{}", registry_alias(), announced.repository),
        "case {site:?}: expected the alias-scoped path of this element's own repository, got \
         {path:?}"
    );
    assert_eq!(
        *uri,
        format!("{registry_uri}/{}", announced.repository),
        "case {site:?}: expected the registry URI followed by {:?}, got {uri:?}",
        announced.repository
    );
    // A public registry is one GLOBAL registry addressed by its alias, so the authority carries
    // nothing of the account, the Region or the private registry's own form.
    for forbidden in [PRIVATE_REGISTRY_LABEL, REGISTRY_ID, SIGNED_REGION] {
        assert!(
            !authority.contains(forbidden),
            "case {site:?}: expected no {forbidden:?} in the published authority, got \
             {authority:?}"
        );
    }
    authority.to_string()
}

/// The repositories `DescribeRepositories` answered with, as a published URI each.
fn elements(site: &str, answered: &Value) -> Vec<Announced> {
    answered["repositories"]
        .as_array()
        .unwrap_or_else(|| panic!("case {site:?}: expected a repository list, got {answered}"))
        .iter()
        .map(|element| Announced {
            site: format!(
                "{site}, element {}",
                string_at(site, element, &["repositoryName"])
            ),
            uri: string_at(site, element, &["repositoryUri"]),
            repository: string_at(site, element, &["repositoryName"]),
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_site_that_publishes_a_uri_announces_the_served_registry_address() {
    // RULE: every site that publishes a gallery URI announces the SAME authority — the address
    // this emulator answers the gallery's registry API at, which resolves to the interface its
    // listeners are bound on and answers the registry API when dialled — with the registry's
    // alias and, for a repository, that repository's own name behind it.
    //
    // The rows span the sites a URI is shaped at: the create answer, the delete echo, an
    // unfiltered page, a read filtered by name, and every page of a `maxResults` walk, each over
    // the repository-name forms the model admits.
    let case = "the gallery's registry API on the socket the core bound for it";
    let (router, engine) = emulator_served_at(Some(SERVED_BASE));
    let alias = registry_alias();

    // What the registry publishes for ITSELF: the authority every repository's URI is built on.
    let registries = call_unaddressed(&router, case, "DescribeRegistries", json!({})).await;
    let registry_uri = string_at(case, &registries, &["registries", "0", "registryUri"]);
    let published = published_authority(&engine, case);
    assert_eq!(
        registry_uri,
        format!("{published}/{alias}"),
        "case {case:?}: expected the served address scoped by the registry's own alias, got \
         {registry_uri:?}"
    );

    let mut announced: Vec<Announced> = Vec::new();
    for name in REPOSITORY_NAMES {
        let created =
            call_unaddressed(&router, case, "CreateRepository", json!({"repositoryName": name}))
                .await;
        announced.push(Announced {
            site: format!("CreateRepository {name}"),
            uri: string_at(case, &created, &["repository", "repositoryUri"]),
            repository: name.to_string(),
        });
        let described = call_unaddressed(
            &router,
            case,
            "DescribeRepositories",
            json!({"repositoryNames": [name]}),
        )
        .await;
        announced.extend(elements(&format!("DescribeRepositories filtered by {name}"), &described));
    }

    // The unfiltered page: every element of it, which is where a per-element composer would show.
    let page = call_unaddressed(&router, case, "DescribeRepositories", json!({})).await;
    let listed = elements("DescribeRepositories unfiltered", &page);
    assert_eq!(
        listed.len(),
        REPOSITORY_NAMES.len(),
        "case {case:?}: expected every repository on the unfiltered page, got {page}"
    );
    announced.extend(listed);

    // Every page of a walk, not only the first.
    let mut next_token: Option<String> = None;
    let mut pages = 0_usize;
    loop {
        pages += 1;
        let mut request = json!({"maxResults": PAGE_SIZE});
        if let Some(token) = next_token.as_deref() {
            request["nextToken"] = json!(token);
        }
        let answered = call_unaddressed(&router, case, "DescribeRepositories", request).await;
        announced.extend(elements(&format!("DescribeRepositories page {pages}"), &answered));
        next_token = answered["nextToken"].as_str().map(str::to_string);
        if next_token.is_none() {
            break;
        }
        assert!(
            pages <= REPOSITORY_NAMES.len(),
            "case {case:?}: expected the walk to end within one page per repository, it reported \
             {pages} pages"
        );
    }
    assert!(
        pages > 1,
        "case {case:?}: expected a page size under the repository count to page, got {pages} page(s)"
    );

    // One authority at every site, in the composition AWS documents.
    for value in &announced {
        let authority = announced_authority(value, &registry_uri);
        assert_eq!(
            authority, published,
            "case {:?}: expected the address this emulator serves the registry API on, got \
             {authority:?}",
            value.site
        );
    }

    // The reachability leg, in the same test: the authority announced is resolved and dialled, and
    // what answers there is this gallery's registry API.
    let authority = registry_uri.split('/').next().unwrap_or_default().to_string();
    let port = resolved(case, &authority);
    let (status, head, _body) = dial(case, &authority, port, "GET", "/v2/", &[]);
    assert_eq!(
        status, 401,
        "case {case:?}: expected the announced authority to answer the version check, got \
         {status} with {head:?}"
    );
    let (realm, service) = challenge(case, &head);
    assert_eq!(
        service,
        service_common::data_plane_addressing::host_only(&authority),
        "case {case:?}: expected the challenge to name this gallery's own host, got {service:?}"
    );

    // The token exchange a client makes next, anonymously and with the service and scope the
    // challenge named, which is what makes a public repository publicly pullable.
    let scope = format!("repository:{alias}/{}:pull", REPOSITORY_NAMES[0]);
    let realm_path = path_of(case, &realm, &authority);
    let (status, head, body) = dial(
        case,
        &authority,
        port,
        "GET",
        &format!("{realm_path}?service={service}&scope={scope}"),
        &[],
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected the realm the challenge named to answer a token, got {status} \
         with {head:?}"
    );
    let token: Value = serde_json::from_slice(&body).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: expected a token document ({error}), got {:?}",
            String::from_utf8_lossy(&body)
        )
    });
    let bearer = format!("Bearer {}", string_at(case, &token, &["token"]));
    let authorized: [(&str, &str); 1] = [("authorization", bearer.as_str())];

    // The path every published URI carries, asked of the registry API at the announced address:
    // the repository the control plane says this registry holds answers its own tag listing.
    for name in REPOSITORY_NAMES {
        let row = format!("{case}, repository {name}");
        let (status, head, body) = dial(
            &row,
            &authority,
            port,
            "GET",
            &format!("/v2/{alias}/{name}/tags/list"),
            &authorized,
        );
        assert_eq!(
            status, 200,
            "case {row:?}: expected the repository the published URI names to answer at the \
             announced address, got {status} with {head:?}"
        );
        let listing: Value = serde_json::from_slice(&body).unwrap_or_else(|error| {
            panic!(
                "case {row:?}: expected a tag listing ({error}), got {:?}",
                String::from_utf8_lossy(&body)
            )
        });
        assert_eq!(
            listing["name"].as_str(),
            Some(format!("{alias}/{name}").as_str()),
            "case {row:?}: expected the listing to name the repository the URI does, got {listing}"
        );
    }

    // The DELETE echo: the record of what was removed carries the same authority, and that
    // authority is still served — by a registry that no longer holds the repository.
    let removed = REPOSITORY_NAMES[0];
    let deleted = call_unaddressed(
        &router,
        case,
        "DeleteRepository",
        json!({"repositoryName": removed}),
    )
    .await;
    let echoed = Announced {
        site: format!("DeleteRepository {removed}"),
        uri: string_at(case, &deleted, &["repository", "repositoryUri"]),
        repository: removed.to_string(),
    };
    let echoed_authority = announced_authority(&echoed, &registry_uri);
    assert_eq!(
        echoed_authority, authority,
        "case {:?}: expected the echo to carry the authority the create published, got \
         {echoed_authority:?}",
        echoed.site
    );
    let (status, head, body) = dial(
        case,
        &authority,
        port,
        "GET",
        &format!("/v2/{alias}/{removed}/tags/list"),
        &authorized,
    );
    assert_eq!(
        status, 404,
        "case {case:?}: expected the deleted repository to be gone at the announced address, got \
         {status} with {head:?}"
    );
    let refusal = String::from_utf8_lossy(&body).to_string();
    assert!(
        refusal.contains("NAME_UNKNOWN"),
        "case {case:?}: expected the registry API's own refusal for a repository it does not \
         hold, got {refusal:?}"
    );
    assert!(
        field(&head, "content-type").is_some_and(|value| value.contains("json")),
        "case {case:?}: expected a registry error document beside that refusal, got {head:?}"
    );
}
