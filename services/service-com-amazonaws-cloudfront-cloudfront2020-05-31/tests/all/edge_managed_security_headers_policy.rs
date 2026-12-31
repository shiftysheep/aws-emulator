// SPDX-License-Identifier: CC0-1.0

//! The headers the AWS-MANAGED security-headers response headers policies put on an answer, at
//! the edge — end to end over HTTP, with Amazon S3 mounted beside CloudFront as the origin.
//!
//! RULE: a cache behaviour attaching one of the managed policies that adds the security
//! headers is answered with the header set AWS publishes for that policy and with nothing
//! beyond it — in particular its `Strict-Transport-Security` states a `max-age` ALONE, no
//! `includeSubDomains` and no `preload`, because the directives the managed policy omits are
//! commitments the account makes in a policy of its own. Recorded behaviour: the model states
//! no values for a policy AWS published.
//!
//! The rows span what the rule generalises over: every managed policy that carries a
//! `SecurityHeadersConfig` — the security-headers policy itself and the two that add the same
//! set beside a CORS configuration — since the published set is one set however a policy
//! reaches it. Each header's value is a LITERAL below rather than the crate's own constant, so
//! a wrong constant cannot make this suite pass.
//!
//! The origin, the bucket and the viewer client are [`crate::edge_origin_response_headers`]'s,
//! reused rather than copied.

use crate::distribution_lifecycle::{awaited_deployment, LEGACY_CACHE_KEY};
use crate::edge_origin_response_headers::{
    create_distribution_over_bucket, create_origin_access_control, view, Emulator, Staged,
};

/// The object every row fetches through the edge.
const OBJECT: Staged = Staged::plain("index.html", "<p>the origin's own bytes</p>");

/// The managed response headers policies that add the published security headers, by the
/// identifier AWS publishes for each (the CloudFront console's managed policy list): the
/// security-headers policy, and the two that add the same set beside a CORS configuration.
const SECURITY_HEADER_POLICIES: &[(&str, &str)] = &[
    ("Managed-SecurityHeadersPolicy", "67f7725c-6f97-4210-82d7-5512b31e9d03"),
    (
        "Managed-CORS-with-preflight-and-SecurityHeadersPolicy",
        "eaab4381-ed33-4a86-88ca-d9558dc6cd63",
    ),
    (
        "Managed-CORS-and-SecurityHeadersPolicy",
        "e61eb60c-9c35-4d20-a928-2b84e02af89c",
    ),
];

/// The headers a response served under one of those policies carries, and the value of each.
///
/// `Strict-Transport-Security` carries the `max-age` of one year and NOTHING else: the
/// directive list is the whole of what the managed policy states.
const PUBLISHED_HEADERS: &[(&str, &str)] = &[
    ("strict-transport-security", "max-age=31536000"),
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "SAMEORIGIN"),
    ("referrer-policy", "strict-origin-when-cross-origin"),
    ("x-xss-protection", "1; mode=block"),
];

/// The directives the managed policy does NOT state, which a viewer that caches the header
/// would otherwise be held to.
const WITHHELD_DIRECTIVES: &[&str] = &["includesubdomains", "preload"];

/// A slug for the row at `index`, naming its bucket, its distribution and its caller
/// reference, so no row is answered out of another's cache entry.
fn slug(index: usize) -> String {
    format!("managed-security-headers-{index}")
}

/// Every managed policy that adds the security headers answers with the published set, the
/// `Strict-Transport-Security` of it stating a `max-age` alone.
#[tokio::test]
async fn a_managed_security_headers_policy_answers_with_the_published_set() {
    let emulator = Emulator::new();
    // Every row's resources are staged first, so the propagation each distribution owes runs
    // on the one clock rather than one row's wait after another's.
    let mut staged = Vec::new();
    for (index, (case, policy)) in SECURITY_HEADER_POLICIES.iter().enumerate() {
        let slug = slug(index);
        emulator.staged_bucket(case, &slug).await;
        emulator.staged_object(case, &slug, &OBJECT).await;
        let control = create_origin_access_control(&emulator.router, case, &slug).await;
        let (id, domain, arn) = create_distribution_over_bucket(
            &emulator.router,
            case,
            &slug,
            &slug,
            &control,
            // The policy under test, beside the cache key the behaviour caches under: a
            // behaviour that attaches no cache policy states the deprecated group.
            &format!(
                "<ResponseHeadersPolicyId>{policy}</ResponseHeadersPolicyId>{LEGACY_CACHE_KEY}"
            ),
        )
        .await;
        emulator.granted_to_cloudfront(case, &slug, &arn).await;
        staged.push((id, domain));
    }

    for ((case, _), (id, domain)) in SECURITY_HEADER_POLICIES.iter().zip(staged) {
        awaited_deployment(&emulator.router, case, &id).await;
        let viewed = view(
            &emulator.router,
            "GET",
            &domain,
            &format!("/{}", OBJECT.key),
            &[],
        )
        .await;
        assert_eq!(
            viewed.status, 200,
            "case {case:?}: expected the origin's object, got {} with {:?}",
            viewed.status, viewed.body
        );
        for (name, value) in PUBLISHED_HEADERS {
            let actual = viewed.header(name);
            assert_eq!(
                actual,
                Some(*value),
                "case {case:?} ({name}): expected {value:?}, got {actual:?} (headers {:?})",
                viewed.headers
            );
        }
        let hsts = viewed
            .header("strict-transport-security")
            .unwrap_or_default()
            .to_ascii_lowercase();
        for directive in WITHHELD_DIRECTIVES {
            assert!(
                !hsts.contains(directive),
                "case {case:?}: the managed policy states no {directive:?}, got {hsts:?}"
            );
        }
    }
}
