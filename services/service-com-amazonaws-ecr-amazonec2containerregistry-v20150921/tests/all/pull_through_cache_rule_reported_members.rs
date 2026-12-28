// SPDX-License-Identifier: CC0-1.0

//! Which members an answer about a pull through cache rule carries, end to end over the wire.
//!
//! Every case goes through the router, so it exercises routing, deserialization, the handler,
//! the persisted state and serialization — the same path a client takes.
//!
//! RULE: an answer about a pull through cache rule reports the members the record holds and
//! invents nothing for the ones it does not, so `DescribePullThroughCacheRules` answers a rule
//! exactly as the create of that rule answered it. Two members of
//! `com.amazonaws.ecr#PullThroughCacheRule` are optional and observable by their absence
//! (smithy_query shape=PullThroughCacheRule): `upstreamRegistry` is carried by no answer about
//! a rule, whether or not the create named one, and `updatedAt` — "the date and time, in
//! JavaScript date format, when the pull through cache rule was last updated" — states that an
//! update happened, so it is absent until `UpdatePullThroughCacheRule` has set it (which
//! `pull_through_cache_rule_update_instant.rs` covers).

use serde_json::{json, Value};

use crate::wire::{at, carries, emulator_with_engine, ok, seed_credential_secret};

/// A Secrets Manager secret ARN in the namespace `CredentialArn`'s modelled pattern states
/// (smithy_query shape=PullThroughCacheRule, member credentialArn:
/// `^arn:aws(-\w+)*:secretsmanager:[a-zA-Z0-9-:]+:secret:ecr\-pullthroughcache\/[a-zA-Z0-9\/_+=.@-]+$`).
const SECRET: &str =
    "arn:aws:secretsmanager:eu-west-1:000000000000:secret:ecr-pullthroughcache/upstream-AbCdEf";

/// A second secret, so a row whose upstream authenticates its callers has one to be reached
/// with beside the first.
const OTHER_SECRET: &str =
    "arn:aws:secretsmanager:eu-west-1:000000000000:secret:ecr-pullthroughcache/other-ZyXwVu";

/// An IAM role ARN for `customRoleArn`, which the model constrains only by length.
const ROLE: &str = "arn:aws:iam::000000000000:role/ecr-pull-through-cache";

/// The two members this suite asserts no answer about a never-updated rule carries.
const WITHHELD_MEMBERS: [&str; 2] = ["upstreamRegistry", "updatedAt"];

/// One row of the table: a rule to create, described by the request that creates it.
struct Case<'a> {
    name: &'a str,
    prefix: &'a str,
    /// `upstreamRegistry` as the request carries it; `None` leaves the member out. Rows cover
    /// both, because the rule holds whether or not the create named a registry.
    upstream_registry: Option<&'a str>,
    upstream_registry_url: &'a str,
    /// `upstreamRepositoryPrefix` as the request carries it; `None` leaves the member out.
    upstream_repository_prefix: Option<&'a str>,
    credential_arn: Option<&'a str>,
    custom_role_arn: Option<&'a str>,
}

/// The rows span what the rule generalises over: the upstream registry named by the request or
/// left to be read off the URL, one upstream per shape of `upstreamRegistryUrl` the member
/// documents (a fixed host, a caller-labelled host, an Amazon ECR registry host, and a registry
/// the documentation gives no URL for), an upstream prefix present or absent, each credential
/// member present or absent, and a prefix written with the trailing slash the prefix doc allows
/// — including registries the issue never cited.
fn cases() -> Vec<Case<'static>> {
    vec![
        Case {
            name: "ecr-public, every optional member omitted",
            prefix: "ecr-public-cache",
            upstream_registry: None,
            upstream_registry_url: "public.ecr.aws",
            upstream_repository_prefix: None,
            credential_arn: None,
            custom_role_arn: None,
        },
        Case {
            name: "ecr-public with the upstream root prefix written out",
            prefix: "ecr-public-root-cache",
            upstream_registry: Some("ecr-public"),
            upstream_registry_url: "public.ecr.aws",
            upstream_repository_prefix: Some("ROOT"),
            credential_arn: None,
            custom_role_arn: None,
        },
        Case {
            name: "quay named, with the trailing slash the prefix doc allows",
            prefix: "quay-cache/",
            upstream_registry: Some("quay"),
            upstream_registry_url: "quay.io",
            upstream_repository_prefix: None,
            credential_arn: Some(SECRET),
            custom_role_arn: None,
        },
        Case {
            name: "docker-hub resolved from registry-1.docker.io, upstream prefix carried",
            prefix: "docker-hub-cache",
            upstream_registry: None,
            upstream_registry_url: "registry-1.docker.io",
            upstream_repository_prefix: Some("library"),
            credential_arn: Some(SECRET),
            custom_role_arn: None,
        },
        Case {
            name: "github-container-registry resolved from ghcr.io, both credentials carried",
            prefix: "ghcr-cache",
            upstream_registry: None,
            upstream_registry_url: "ghcr.io",
            upstream_repository_prefix: None,
            credential_arn: Some(OTHER_SECRET),
            custom_role_arn: Some(ROLE),
        },
        Case {
            name: "azure-container-registry, a caller-labelled upstream host",
            prefix: "azure-cache",
            upstream_registry: None,
            upstream_registry_url: "contoso.azurecr.io",
            upstream_repository_prefix: Some("team"),
            credential_arn: Some(SECRET),
            custom_role_arn: None,
        },
        Case {
            name: "an Amazon ECR upstream reached through a role",
            prefix: "ecr-cache",
            upstream_registry: None,
            upstream_registry_url: "000000000000.dkr.ecr.us-east-2.amazonaws.com",
            upstream_repository_prefix: None,
            credential_arn: None,
            custom_role_arn: Some(ROLE),
        },
        Case {
            name: "chainguard, a registry the documentation gives no URL for",
            prefix: "chainguard-cache",
            upstream_registry: Some("chainguard"),
            upstream_registry_url: "cgr.dev",
            upstream_repository_prefix: None,
            credential_arn: Some(OTHER_SECRET),
            custom_role_arn: None,
        },
    ]
}

/// The `CreatePullThroughCacheRule` request one row describes.
fn create_request(case: &Case<'_>) -> Value {
    let mut request = json!({
        "ecrRepositoryPrefix": case.prefix,
        "upstreamRegistryUrl": case.upstream_registry_url,
    });
    let members = [
        ("upstreamRegistry", case.upstream_registry),
        ("upstreamRepositoryPrefix", case.upstream_repository_prefix),
        ("credentialArn", case.credential_arn),
        ("customRoleArn", case.custom_role_arn),
    ];
    for (member, value) in members {
        if let Some(value) = value {
            request[member] = json!(value);
        }
    }
    request
}

/// The one rule the registry holds for `prefix`, as `DescribePullThroughCacheRules` reports it.
async fn described(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    prefix: &str,
) -> Value {
    let body = ok(
        router,
        case,
        "DescribePullThroughCacheRules",
        &json!({"ecrRepositoryPrefixes": [prefix]}),
    )
    .await;
    at(&body, "/pullThroughCacheRules/0")
}

/// Whether `answer` carries `member` AS A KEY — what a client branching on a member's presence
/// sees, which an absent member and an empty one are not the same answer to.

#[tokio::test]
async fn a_described_rule_is_the_rule_the_create_answered() {
    let (router, engine) = emulator_with_engine();
    for secret in [SECRET, OTHER_SECRET] {
        seed_credential_secret(&engine, secret, false);
    }

    for case in cases() {
        let created = ok(
            &router,
            case.name,
            "CreatePullThroughCacheRule",
            &create_request(&case),
        )
        .await;
        for member in WITHHELD_MEMBERS {
            assert!(
                !carries(&created, member),
                "case {:?}: the create of a rule carries no {member}, got {created:?}",
                case.name
            );
        }

        let rule = described(&router, case.name, case.prefix).await;
        for member in WITHHELD_MEMBERS {
            assert!(
                !carries(&rule, member),
                "case {:?}: the described rule carries no {member}, got {rule:?}",
                case.name
            );
        }

        // Field for field the rule as created: the record is one, so the two answers report the
        // same members with the same values.
        let created_members = created.as_object().expect("the create answers a structure");
        let rule_members = rule.as_object().expect("a described rule is a structure");
        let created_keys: ::std::collections::BTreeSet<&String> = created_members.keys().collect();
        let rule_keys: ::std::collections::BTreeSet<&String> = rule_members.keys().collect();
        assert_eq!(
            rule_keys, created_keys,
            "case {:?}: the described rule carries the members the create answered, got \
             {rule:?} against {created:?}",
            case.name
        );
        for (member, value) in created_members {
            assert_eq!(
                &rule[member], value,
                "case {:?}: the described {member} is the one the create answered, got {:?}",
                case.name, rule[member]
            );
        }
    }
}
