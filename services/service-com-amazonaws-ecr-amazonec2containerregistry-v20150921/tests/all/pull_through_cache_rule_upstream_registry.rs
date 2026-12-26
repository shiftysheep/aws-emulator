// SPDX-License-Identifier: CC0-1.0

//! WHICH registry a pull through cache rule may cache from, end to end over the wire.
//!
//! Every case goes through the router, so it exercises routing, deserialization, the
//! handler, the persisted state and serialization — the same path a client takes.
//!
//! Two rules are held here.
//!
//! * A credential is asked of a rule only for an upstream registry that authenticates its
//!   callers with a credential OF ITS OWN — the Secrets Manager secret holding "the
//!   credentials to authenticate to the upstream registry" (smithy_query
//!   operation=CreatePullThroughCacheRule, member credentialArn, an OPTIONAL member). An
//!   upstream Amazon Web Services authenticates with an identity instead, Amazon ECR among
//!   them, needs none: `customRoleArn` is "the IAM role to be assumed by Amazon ECR to
//!   authenticate to the ECR upstream registry", optional as well, so a rule naming no
//!   credential at all is created, read back and deleted.
//! * A pull through cache rule caches INTO the registry it is created in, so its
//!   `upstreamRegistryUrl` may not address that registry: the same account's registry in
//!   another Region, and any other account's, are upstreams, while this Region's own is
//!   refused — and the refusal is the one ECR words for it, with nothing persisted.

use serde_json::{json, Value};

use crate::wire::{
    at, call_in_region, ok_in_region, registry_host_in, REGION, REGISTRY_ID,
};

/// The wire error code a create aimed at an unsupported upstream registry is refused with.
const UNSUPPORTED_UPSTREAM_REGISTRY: &str = "UnsupportedUpstreamRegistryException";

/// The error code a read of a prefix holding no rule is refused with, which is how a row
/// checks that a refused create persisted nothing.
const RULE_NOT_FOUND: &str = "PullThroughCacheRuleNotFoundException";

/// The sentence ECR refuses a rule whose upstream registry URL addresses the cache registry
/// itself with. Fixed text: it names neither registry.
const UPSTREAM_IS_CACHE_REGISTRY: &str =
    "Upstream registry URL cannot be the same as the cache registry.";

/// One row of the upstream-address table: the Region the rule is created in, the URL its
/// upstream is addressed by, and whether that URL addresses a registry the rule may cache
/// from.
struct Case<'a> {
    name: &'a str,
    /// The Region the create is made against, which is the registry the rule belongs to.
    region: &'a str,
    /// `upstreamRegistry` as the request carries it; `None` leaves the member out, so the
    /// upstream is the one the URL alone resolves to.
    upstream_registry: Option<&'a str>,
    /// `upstreamRegistryUrl`, as the request carries it.
    upstream_registry_url: String,
    /// Whether the create is accepted; a refused row is refused as the cache registry.
    accepted: bool,
}

/// The rows: the same account's registry in this Region and in others, another account's,
/// another partition's, and a registry host that is none of them — each addressed in the
/// spellings a URL may be written in (bare host, upper case, and — for a request that names
/// its upstream registry, since the documented URL syntax is a bare host — with a scheme and
/// a path), since a host names the same registry however it is written.
fn cases() -> Vec<Case<'static>> {
    let own_here = registry_host_in(REGION);
    vec![
        Case {
            name: "this account's registry in another Region is an upstream",
            region: REGION,
            upstream_registry: None,
            upstream_registry_url: registry_host_in("us-east-1"),
            accepted: true,
        },
        Case {
            name: "this account's registry in another partition is an upstream",
            region: REGION,
            upstream_registry: None,
            upstream_registry_url: registry_host_in("cn-north-1"),
            accepted: true,
        },
        Case {
            name: "another account's registry in this very Region is an upstream",
            region: REGION,
            upstream_registry: None,
            upstream_registry_url: format!("123456789012.dkr.ecr.{REGION}.amazonaws.com"),
            accepted: true,
        },
        Case {
            name: "a registry host of no account is no cache registry either",
            region: REGION,
            upstream_registry: None,
            upstream_registry_url: "public.ecr.aws".to_string(),
            accepted: true,
        },
        Case {
            name: "the registry the rule is created in cannot be its own upstream",
            region: REGION,
            upstream_registry: None,
            upstream_registry_url: own_here.clone(),
            accepted: false,
        },
        Case {
            name: "written with a scheme and a path, it is still the cache registry",
            region: REGION,
            upstream_registry: Some("ecr"),
            upstream_registry_url: format!("https://{own_here}/"),
            accepted: false,
        },
        Case {
            name: "written in upper case, it is still the cache registry",
            region: REGION,
            upstream_registry: None,
            upstream_registry_url: own_here.to_ascii_uppercase(),
            accepted: false,
        },
        Case {
            name: "the same URL is an upstream of the registry of another Region",
            region: "us-east-1",
            upstream_registry: None,
            upstream_registry_url: own_here.clone(),
            accepted: true,
        },
        Case {
            name: "that other Region's own registry is the cache registry there",
            region: "us-east-1",
            upstream_registry: None,
            upstream_registry_url: registry_host_in("us-east-1"),
            accepted: false,
        },
    ]
}

/// The create request one row describes, under its own prefix: NO credential member is
/// carried, and `upstreamRegistry` only where the row names one.
fn create_request(prefix: &str, case: &Case<'_>) -> Value {
    let mut request = json!({
        "ecrRepositoryPrefix": prefix,
        "upstreamRegistryUrl": case.upstream_registry_url,
    });
    if let Some(registry) = case.upstream_registry {
        request["upstreamRegistry"] = json!(registry);
    }
    request
}

/// A rule whose upstream is an Amazon ECR registry other than the cache registry is created
/// with no credential at all, reports its own members, reads back through
/// `DescribePullThroughCacheRules` and is echoed by `DeletePullThroughCacheRule`; one whose
/// upstream IS the cache registry is refused, with nothing persisted.
#[tokio::test]
async fn a_rule_caches_from_a_registry_other_than_the_one_it_is_created_in() {
    let router = crate::wire::emulator();

    for (index, case) in cases().iter().enumerate() {
        // Each row under its own prefix, so no row reads or blocks another's rule.
        let prefix = format!("upstream-cache-{index}");
        let request = create_request(&prefix, case);

        if !case.accepted {
            let answer =
                call_in_region(&router, case.region, "CreatePullThroughCacheRule", &request).await;
            assert_eq!(
                answer.status, 400,
                "case {:?}: expected HTTP 400 from CreatePullThroughCacheRule, got {} with {:?}",
                case.name, answer.status, answer.body
            );
            assert_eq!(
                answer.error_code(),
                UNSUPPORTED_UPSTREAM_REGISTRY,
                "case {:?}: expected {UNSUPPORTED_UPSTREAM_REGISTRY}, got {:?}",
                case.name,
                answer.body
            );
            assert_eq!(
                answer.message(),
                UPSTREAM_IS_CACHE_REGISTRY,
                "case {:?}: expected the cache-registry wording, got {:?}",
                case.name,
                answer.body
            );
            // Nothing was persisted: the prefix holds no rule.
            let read = call_in_region(
                &router,
                case.region,
                "DescribePullThroughCacheRules",
                &json!({"ecrRepositoryPrefixes": [prefix.clone()]}),
            )
            .await;
            assert_eq!(
                read.error_code(),
                RULE_NOT_FOUND,
                "case {:?}: a refused create persists nothing, got {} with {:?}",
                case.name,
                read.status,
                read.body
            );
            continue;
        }

        let created = ok_in_region(
            &router,
            case.name,
            case.region,
            "CreatePullThroughCacheRule",
            &request,
        )
        .await;
        assert_members(case.name, "CreatePullThroughCacheRule", &created, &prefix, case);

        // The round trip: the rule the create stored is the rule the registry reports.
        let described = ok_in_region(
            &router,
            case.name,
            case.region,
            "DescribePullThroughCacheRules",
            &json!({"ecrRepositoryPrefixes": [prefix.clone()]}),
        )
        .await;
        let reported = at(&described, "/pullThroughCacheRules/0");
        assert_members(
            case.name,
            "DescribePullThroughCacheRules",
            &reported,
            &prefix,
            case,
        );
        assert_eq!(
            at(&reported, "/createdAt"),
            at(&created, "/createdAt"),
            "case {:?}: the reported rule was created when the create said, got {reported:?}",
            case.name
        );

        // The delete echoes the rule it removed, and the prefix is free afterwards.
        let deleted = ok_in_region(
            &router,
            case.name,
            case.region,
            "DeletePullThroughCacheRule",
            &json!({"ecrRepositoryPrefix": prefix.clone()}),
        )
        .await;
        assert_members(case.name, "DeletePullThroughCacheRule", &deleted, &prefix, case);
        assert_eq!(
            at(&deleted, "/createdAt"),
            at(&created, "/createdAt"),
            "case {:?}: the deleted rule is the one the create made, got {deleted:?}",
            case.name
        );
        let gone = call_in_region(
            &router,
            case.region,
            "DescribePullThroughCacheRules",
            &json!({"ecrRepositoryPrefixes": [prefix.clone()]}),
        )
        .await;
        assert_eq!(
            gone.error_code(),
            RULE_NOT_FOUND,
            "case {:?}: the deleted rule is gone, got {} with {:?}",
            case.name,
            gone.status,
            gone.body
        );
    }
}

/// The members every answer about the rule carries: the prefix the caller asked for, the
/// registry the rule belongs to, the upstream URL the request named and the instant the rule
/// was created — and no credential member, since the request carried none.
fn assert_members(case: &str, operation: &str, body: &Value, prefix: &str, row: &Case<'_>) {
    for (pointer, expected) in [
        ("/ecrRepositoryPrefix", json!(prefix)),
        ("/registryId", json!(REGISTRY_ID)),
        ("/upstreamRegistryUrl", json!(row.upstream_registry_url)),
    ] {
        assert_eq!(
            at(body, pointer),
            expected,
            "case {case:?}: {operation} must report {pointer} as {expected}, got {body:?}"
        );
    }
    assert!(
        at(body, "/createdAt").is_number(),
        "case {case:?}: {operation} must report when the rule was created, got {body:?}"
    );
    for absent in ["/credentialArn", "/customRoleArn", "/upstreamRoleArn"] {
        assert_eq!(
            at(body, absent),
            Value::Null,
            "case {case:?}: {operation} reports no credential the request never carried, \
             got {body:?}"
        );
    }
}
