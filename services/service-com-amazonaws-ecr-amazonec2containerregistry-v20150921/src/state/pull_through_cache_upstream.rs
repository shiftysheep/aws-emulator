// SPDX-License-Identifier: CC0-1.0

//! WHICH registry a pull through cache rule's `upstreamRegistryUrl` addresses, as against the
//! CACHE registry the rule would be created in.
//!
//! A pull through cache rule caches images from an upstream registry INTO this registry, so
//! the two have to be different registries: a rule whose upstream is the cache registry itself
//! would answer every pull through it from the very repositories that pull is supposed to
//! populate. The question is asked of the URL — the member that addresses the upstream — and
//! of nothing else, which is why a rule naming any `upstreamRegistry` is judged the same way.
//!
//! What a registry host NAMES is the reading this service already states
//! (`super::ecr_registry_host_parts`, held to the `<accountId>.dkr.ecr.<region>.<dnsSuffix>`
//! layout the `upstreamRegistryUrl` documentation gives for Amazon ECR), and the host a URL
//! addresses is `super::pull_through_cache_credentials`'s, the one reading of an
//! `upstreamRegistryUrl`'s authority — so the registry a rule points at is resolved exactly
//! once in this crate however the URL was written.

use super::*;

/// The wording ECR refuses a pull through cache rule whose `upstreamRegistryUrl` addresses the
/// cache registry itself with. The sentence has no variable part: it states the relation
/// between the two registries rather than naming either.
pub const UPSTREAM_IS_CACHE_REGISTRY_MESSAGE: &str =
    "Upstream registry URL cannot be the same as the cache registry.";

/// Whether `upstream_url` addresses the cache registry a rule created through `region`'s
/// endpoint belongs to: this account's registry in that Region.
///
/// A registry is identified by the account that owns it and the Region it serves
/// ([`ecr_registry_host_parts`] reads both off an Amazon ECR registry host), so the same
/// account's registry in ANOTHER Region is a different registry and a legitimate upstream,
/// while this Region's is the cache registry itself. Every other host addresses a registry
/// that is not this one at all.
pub fn upstream_is_cache_registry(upstream_url: &str, region: &str) -> bool {
    let host = pull_through_cache_credentials::upstream_registry_host(upstream_url)
        .to_ascii_lowercase();
    ecr_registry_host_parts(&host).is_some_and(|(account, upstream_region)| {
        account == registry_id() && upstream_region.eq_ignore_ascii_case(region)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rule's upstream is the cache registry only when the URL addresses THIS account's
    /// registry in the Region the rule is being created in: the same account in another
    /// Region, another account anywhere, and every host that is no Amazon ECR registry host
    /// address some other registry.
    #[test]
    fn only_this_regions_own_registry_is_the_cache_registry() {
        let own = registry_id();
        // Each case: the Region the rule is created in, the URL its upstream names, and
        // whether that URL addresses the cache registry itself.
        let cases: [(&str, String, bool); 10] = [
            ("us-west-2", registry_host(own, "us-west-2"), true),
            // The scheme and a trailing path are part of the URL, not of the host.
            (
                "us-west-2",
                format!("https://{}/", registry_host(own, "us-west-2")),
                true,
            ),
            // Host names are case-insensitive, so the same registry written in any case is
            // still the cache registry.
            (
                "us-west-2",
                registry_host(own, "us-west-2").to_ascii_uppercase(),
                true,
            ),
            // The Region the rule is created in is what the rule's registry is; the same
            // account's registry in any other Region is a different registry.
            ("us-west-2", registry_host(own, "us-east-1"), false),
            ("us-east-1", registry_host(own, "us-west-2"), false),
            // Another partition's Region of this account, under that partition's own suffix.
            ("us-west-2", registry_host(own, "cn-north-1"), false),
            // Another account's registry in this very Region.
            (
                "us-west-2",
                registry_host("123456789012", "us-west-2"),
                false,
            ),
            // Hosts that are no registry host at all: two of the upstreams the
            // `upstreamRegistryUrl` documentation lists, and an empty URL.
            ("us-west-2", "public.ecr.aws".to_string(), false),
            ("us-west-2", "registry-1.docker.io".to_string(), false),
            ("us-west-2", String::new(), false),
        ];

        for (region, url, expected) in cases {
            let actual = upstream_is_cache_registry(&url, region);
            assert_eq!(
                actual, expected,
                "case region {region:?} url {url:?}: expected \
                 upstream_is_cache_registry {expected}, got {actual}"
            );
        }
    }
}
