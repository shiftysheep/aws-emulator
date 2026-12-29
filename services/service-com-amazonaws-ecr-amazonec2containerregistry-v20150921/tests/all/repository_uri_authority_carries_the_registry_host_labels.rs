// SPDX-License-Identifier: CC0-1.0

//! The REGISTRY HOST LABELS the authority of a published `Repository$repositoryUri` carries, for
//! every repository of this registry — the one a client created and the one minted under a pull
//! through cache rule's prefix alike.
//!
//! The rule under test: **the authority a repository is published at carries the registry host
//! layout AWS publishes for the registry HOLDING it — the owning account's registry id, the fixed
//! labels `dkr` and `ecr`, then that registry's Region — over a zone this emulator answers that
//! registry at and that registry's own serving port, with no scheme, no path and nothing between
//! that authority and the repository's own name.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations", and the registry URL format the model writes down is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com` (`AuthorizationData$proxyEndpoint`). A
//! consumer splits the value on the first `/` and then does TWO things with the authority: it
//! READS it — the labels ahead of the zone say which account's and which Region's registry holds
//! the repository, which is what a client authenticating with an ECR authorization token, or
//! naming the reference in a task definition another service has to resolve as ECR, depends on —
//! and it DIALS it. So the labels are AWS's, and the zone and port under them are an address this
//! emulator answers that registry's registry API at, never the zone AWS serves its own registries
//! in (which resolves at genuine Amazon ECR, taking the next push out of the emulated environment
//! with the credential its `docker login` was issued with).
//!
//! What this suite adds to its siblings: `crate::repository_uri_registry_dns_labels` reads the
//! labels off the operations that report a repository and
//! `crate::pull_through_cache_repository_uri` follows a reference composed PAST the name a client
//! was handed. This one is the ORIGIN table — it asserts the same labels for a repository the
//! client named itself and for one whose own name is `<cachePrefix>/<upstream path>`, which is the
//! case where the registry has to travel ahead of a multi-segment path, and it closes each row by
//! opening a connection to the value and being served that registry's own version check.
//!
//! The rows differ along what the rule generalises over: how the repository came to exist (named
//! by the client, or named under a cache rule's prefix), the Region — and so the partition — whose
//! registry holds it, and the repository-name forms `RepositoryName`'s pattern admits.
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::json;

use crate::wire::{
    at, dialled_repository_reference, emulator_with_engine, ok_in_region, registry_connect_and_get,
    registry_region_served_at, REGISTRY_ID,
};

/// The two fixed labels the registry URL format writes between the account id and the Region,
/// spelled out here rather than imported so a label the implementation spells differently fails
/// these rows.
///
/// Source: `AuthorizationData$proxyEndpoint`, "The Amazon ECR registry URL format is
/// `https://aws_account_id.dkr.ecr.region.amazonaws.com`".
const FIXED_LABELS: [&str; 2] = ["dkr", "ecr"];

/// The DNS suffixes AWS publishes its own endpoints under, read from the list this crate's suites
/// state once (`crate::published_registry_address::AWS_ENDPOINT_DNS_SUFFIXES`, itself written on
/// `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`), so this suite cannot drift
/// from its siblings when the tree gains a suffix.
use crate::published_registry_address::AWS_ENDPOINT_DNS_SUFFIXES;

/// The upstream a cache rule mirrors, and the `UpstreamRegistry` that URL belongs to
/// (`smithy_query(query="operation", operation="CreatePullThroughCacheRule")`).
const UPSTREAM: (&str, &str) = ("ecr-public", "public.ecr.aws");

/// One repository this registry holds: how it came to exist, the Region holding it, the cache
/// prefix it was created under (none for a repository the client named itself) and its own name.
struct Held {
    case: &'static str,
    region: &'static str,
    /// `ecrRepositoryPrefix` of the cache rule the repository's name falls under, or `None` for a
    /// repository the client named itself.
    prefix: Option<&'static str>,
    /// `repositoryName` as created — for a cached one, `<prefix>/<upstream path>`.
    name: &'static str,
}

/// The repositories the rows span: the shortest name `RepositoryName`'s `@length(min: 2)` admits,
/// a plain name, a namespaced one, one carrying each separator its pattern allows, and two
/// minted under a cache rule's prefix whose own names are multi-segment paths.
const HELD: [Held; 6] = [
    Held {
        case: "the shortest name the model admits",
        region: "us-east-1",
        prefix: None,
        name: "ab",
    },
    Held {
        case: "a namespaced name in another partition",
        region: "cn-north-1",
        prefix: None,
        name: "team/app",
    },
    Held {
        case: "a name carrying every separator the pattern allows",
        region: "ap-southeast-2",
        prefix: None,
        name: "a.b_c--d",
    },
    Held {
        case: "the cache prefix itself",
        region: "us-west-2",
        prefix: Some("mirror"),
        name: "mirror",
    },
    Held {
        case: "a three-level upstream path under a cache prefix",
        region: "eu-central-1",
        prefix: Some("docker-hub"),
        name: "docker-hub/docker/library/busybox",
    },
    Held {
        case: "a cache prefix of its own namespace, in an isolated partition",
        region: "us-iso-east-1",
        prefix: Some("upstream/docker"),
        name: "upstream/docker/library/redis",
    },
];

/// RULE: every repository of this registry — created by the client or minted under a pull through
/// cache rule's prefix — is published at the holding registry's own documented host over an
/// address this emulator answers it at, followed by exactly the repository's own name.
#[tokio::test]
async fn every_published_repository_uri_names_the_registry_holding_it_and_is_dialled_at_it() {
    for row in HELD {
        let (router, engine) = emulator_with_engine();
        let case = format!("{} ({}), in {}", row.case, row.name, row.region);

        if let Some(prefix) = row.prefix {
            ok_in_region(
                &router,
                &case,
                row.region,
                "CreatePullThroughCacheRule",
                &json!({
                    "ecrRepositoryPrefix": prefix,
                    "upstreamRegistry": UPSTREAM.0,
                    "upstreamRegistryUrl": UPSTREAM.1,
                }),
            )
            .await;
        }
        let created = ok_in_region(
            &router,
            &case,
            row.region,
            "CreateRepository",
            &json!({"repositoryName": row.name}),
        )
        .await;
        let uri = at(&created, "/repository/repositoryUri")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a repositoryUri, got {created}"))
            .to_string();

        // Read the way a container client reads it: the authority ahead of the first `/`, and then
        // the WHOLE of the path, which is exactly the repository's own name.
        let (authority, path) = dialled_repository_reference(&case, &uri);
        assert_eq!(
            path, row.name,
            "case {case:?}: expected the repository's own name as the whole path of {uri:?}, got \
             {path:?}"
        );

        // The LABELS, composed here from the registry URL format rather than read through this
        // service's own reader, so a value spelling them differently fails this row.
        let host = ::service_common::data_plane_addressing::host_only(&authority).to_string();
        let labels = format!(
            "{REGISTRY_ID}.{}.{}.{}.",
            FIXED_LABELS[0], FIXED_LABELS[1], row.region
        );
        assert!(
            host.starts_with(&labels),
            "case {case:?}: expected the registry host layout {labels:?} of the registry holding \
             {:?} ahead of the path in {uri:?}, got {host:?}",
            row.name
        );
        for suffix in AWS_ENDPOINT_DNS_SUFFIXES {
            assert!(
                !host.ends_with(suffix),
                "case {case:?}: expected those labels over a zone this emulator answers in rather \
                 than one AWS serves, got {host:?}"
            );
        }

        // The ADDRESS: those labels stand over a zone that resolves to the interface this emulator
        // binds its listeners on, and the authority carries the port serving that registry.
        assert!(
            ::service_common::data_plane_addressing::names_the_loopback_interface(&host),
            "case {case:?}: expected a zone that resolves to the interface this emulator binds its \
             listeners on in {uri:?}, got {host:?}"
        );
        let port = ::service_common::data_plane_addressing::addressed_port(Some(&authority));
        assert!(
            port.is_some_and(|port| (1..=i32::from(u16::MAX)).contains(&port)),
            "case {case:?}: expected the port serving this registry in {uri:?}, got {port:?}"
        );

        // WHICH registry the authority addresses is the one holding the repository.
        let served = registry_region_served_at(&engine, &authority);
        assert_eq!(
            served.as_deref(),
            Some(row.region),
            "case {case:?}: expected {authority:?} to address the registry holding {:?}, got \
             {served:?}",
            row.name
        );

        // The read-back publishes the very same value, so a client that discovered the push target
        // through a read holds what the create handed out.
        let described = ok_in_region(
            &router,
            &case,
            row.region,
            "DescribeRepositories",
            &json!({"repositoryNames": [row.name]}),
        )
        .await;
        let read = at(&described, "/repositories/0/repositoryUri")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a repositoryUri, got {described}"))
            .to_string();
        assert_eq!(
            read, uri,
            "case {case:?}: expected the read to publish the create's own value, got {read:?}"
        );

        // And a client holding nothing but the published value opens a connection to it and is
        // answered this registry's own version check — the first call every registry client makes.
        let issued =
            ok_in_region(&router, &case, row.region, "GetAuthorizationToken", &json!({})).await;
        let token = at(&issued, "/authorizationData/0/authorizationToken")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected an authorizationToken, got {issued}"))
            .to_string();
        let (status, body) =
            registry_connect_and_get(&engine, &case, &authority, "/v2/", &token, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registry API to answer a connection opened to the \
             published {authority:?}, got HTTP {status} with {body:?}"
        );
    }
}
