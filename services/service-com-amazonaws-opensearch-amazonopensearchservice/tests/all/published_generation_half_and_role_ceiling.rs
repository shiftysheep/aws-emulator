// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the MEMBERSHIP of the published instance-type catalog — which
//! processor halves of a hardware generation the service publishes — and for the SIZES each
//! family publishes the dedicated-coordinator role on.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness comes from [`super::domain_lifecycle`] and the per-operation calls and
//! readers from the suites that own them ([`super::instance_type_catalog`],
//! [`super::instance_type_limits`], [`super::family_processor_and_role::published_roles`]);
//! this suite adds no second copy of them.
//!
//! The rules under test:
//!
//! * a hardware generation the service offers is published WHOLE — where it offers a
//!   generation as more than one family, every half of it is a published family, with the
//!   sizes and roles its own entry states, offered from the release its own processor needs.
//!   The compute-optimized half of the Graviton3 generation is the case here, beside the
//!   general-purpose and memory-optimized halves the catalog already published;
//! * the dedicated-coordinator role is published per instance TYPE, and the ceiling a family
//!   publishes it up to is the FAMILY's: a family whose recorded entry carries the role on
//!   its largest size publishes it there, while a family whose recorded entry carries the two
//!   other hot-tier roles alone on the same size does not — so the ceiling is read off the
//!   service's own listings per family, exactly as the role set itself is;
//! * and both reads project ONE table: a family the listing publishes is a value the
//!   accepted-value set of the refusal of a type outside the catalog enumerates, and the
//!   roles the listing reports for a type are the roles the limit catalog publishes a block
//!   under.

use std::collections::BTreeSet;

use super::domain_lifecycle::Emulator;
use super::exploratory_order::listed;
use super::family_processor_and_role::published_roles;
use super::instance_type_catalog::{instance_types, whole_listing};
use super::instance_type_limits::{describe_limits, limits_by_role};

/// The published sizes of the compute-optimized half of the Graviton3 generation, smallest
/// first — the half the recorded listing of a current release carries mid-page, beside the
/// general-purpose (`m7g`) and memory-optimized (`r7g`, `r7gd`) halves of the same
/// generation. Source of the ladder: the sizes the compute service offers that family in,
/// from the `large` size the compute-optimized line is published from up, the way every
/// other family's ladder in `crate::state::INSTANCE_TYPE_CATALOG` is stated.
const GRAVITON_COMPUTE_LADDER: [&str; 7] = [
    "c7g.large.search",
    "c7g.xlarge.search",
    "c7g.2xlarge.search",
    "c7g.4xlarge.search",
    "c7g.8xlarge.search",
    "c7g.12xlarge.search",
    "c7g.16xlarge.search",
];

/// The other halves of that same generation, which the catalog published before it: the
/// general-purpose one and both halves of the memory-optimized one.
const THE_GENERATIONS_OTHER_HALVES: [&str; 3] = [
    "m7g.2xlarge.search",
    "r7g.2xlarge.search",
    "r7gd.2xlarge.search",
];

/// The release the Graviton families are offered from — an engine built for that processor
/// is what they need — and the release before it, which publishes none of them.
const GRAVITON_FROM: &str = "Elasticsearch_7.9";

/// The release before it.
const BEFORE_GRAVITON: &str = "Elasticsearch_7.8";

/// Releases that offer the whole Graviton line: the last Elasticsearch release and a current
/// OpenSearch one, so no rule below rests on one release or one engine line.
const OFFERING_RELEASES: [&str; 2] = ["Elasticsearch_7.10", "OpenSearch_2.19"];

/// A value naming no instance type the service publishes, so a limits read of it is refused
/// with the accepted-value set the catalog states.
const UNKNOWN_TYPE: &str = "t9.nonexistent.search";

/// One row of the coordinator-ceiling table: an instance type and the roles its entry
/// reports.
///
/// Source of the rows: the recorded listings of this operation. They carry the
/// dedicated-coordinator role on the `16xlarge` size of each coordinator-capable family of
/// the GRAVITON3 generation — the largest size those families are offered in — and the two
/// other hot-tier roles alone on the `16xlarge` size of the Graviton4 and Intel families of
/// the same fleet,
/// which is what makes the ceiling a property of the FAMILY; they carry the data role alone
/// on the NVMe-backed half of that memory-optimized generation, and the two hot-tier roles
/// alone on the `medium` size of a coordinator-capable family, which is what makes the FLOOR
/// a property of the size.
const CEILING_ROWS: [(&str, &[&str]); 9] = [
    // The family whose published ceiling is its largest size: the role is reported on that
    // size and on the one below it alike.
    ("r7g.12xlarge.search", &["data", "master", "coordinator"]),
    ("r7g.16xlarge.search", &["data", "master", "coordinator"]),
    // ... and its SMALLEST size, which is below the floor the service publishes the role
    // from, reports the two hot-tier roles alone.
    ("r7g.medium.search", &["data", "master"]),
    // The family of the same fleet whose ceiling is the fleet's: the role is reported up to
    // it and withheld above it.
    ("c7i.12xlarge.search", &["data", "master", "coordinator"]),
    ("c7i.16xlarge.search", &["data", "master"]),
    ("m8g.16xlarge.search", &["data", "master"]),
    // The compute-optimized Graviton half, inside the fleet's ceiling and at its own family's.
    ("c7g.2xlarge.search", &["data", "master", "coordinator"]),
    ("c7g.16xlarge.search", &["data", "master", "coordinator"]),
    // The NVMe-backed half of the memory-optimized Graviton3 generation, published for the
    // data tier alone — so a size inside the ceiling reports no coordinator role either.
    ("r7gd.xlarge.search", &["data"]),
];

/// RULE: a generation is published whole — the compute-optimized half of the Graviton3
/// generation is published, its whole ladder, from the release the Graviton line is offered
/// from and on no earlier release, beside the generation's other halves.
#[tokio::test]
async fn the_graviton3_compute_half_is_published_whole() {
    let emulator = Emulator::new();

    let offered = instance_types(&whole_listing(&emulator, GRAVITON_FROM, "").await);
    let before = instance_types(&whole_listing(&emulator, BEFORE_GRAVITON, "").await);

    for instance_type in GRAVITON_COMPUTE_LADDER {
        let case = format!("{instance_type} on {GRAVITON_FROM}");
        assert!(
            offered.contains(&instance_type.to_string()),
            "case {case}: expected the release the Graviton line is offered from to publish \
             it, got {} entries",
            offered.len()
        );
        assert!(
            !before.contains(&instance_type.to_string()),
            "case {instance_type} on {BEFORE_GRAVITON}: expected a release predating the \
             Graviton line to publish none of it, got {} entries",
            before.len()
        );

        // Every release that offers the line publishes it, whichever engine that release
        // runs, and the limits read serves the pairing the listing offered.
        for release in OFFERING_RELEASES {
            let case = format!("{instance_type} on {release}");
            let listed_types = instance_types(&whole_listing(&emulator, release, "").await);
            assert!(
                listed_types.contains(&instance_type.to_string()),
                "case {case}: expected every release that offers the line to publish it, got \
                 {} entries",
                listed_types.len()
            );
            let answer = describe_limits(&emulator, release, instance_type, "").await;
            assert_eq!(
                answer.status, 200,
                "case {case}: expected the limits read to serve a published pairing, got {} \
                 {:?}",
                answer.status, answer.body
            );
        }
    }

    // The generation really is published as a set of halves rather than as this one family.
    for sibling in THE_GENERATIONS_OTHER_HALVES {
        assert!(
            offered.contains(&sibling.to_string()),
            "case {sibling} on {GRAVITON_FROM}: expected the generation's other halves to be \
             published beside it, got {} entries",
            offered.len()
        );
    }
}

/// RULE: the ceiling a family publishes the dedicated-coordinator role up to is the FAMILY's,
/// so the same size reports the role on one family and not on another, on every release that
/// offers them.
#[tokio::test]
async fn the_coordinator_role_follows_the_ceiling_its_own_family_publishes() {
    let emulator = Emulator::new();

    for release in OFFERING_RELEASES {
        for (instance_type, expected) in CEILING_ROWS {
            let case = format!("{instance_type} on {release}");
            let reported = published_roles(&emulator, release, instance_type).await;
            assert_eq!(
                reported,
                expected
                    .iter()
                    .map(|role| (*role).to_owned())
                    .collect::<Vec<String>>(),
                "case {case}: expected the roles the service publishes for the type, got \
                 {reported:?}"
            );
        }
    }

    // The table is not vacuous about the ceiling being the family's: one `16xlarge` entry
    // reports the role and another does not, on the same release.
    assert_ne!(
        published_roles(&emulator, OFFERING_RELEASES[1], "r7g.16xlarge.search").await,
        published_roles(&emulator, OFFERING_RELEASES[1], "c7i.16xlarge.search").await,
        "case the two 16xlarge entries: expected the ceiling to be the family's"
    );
}

/// RULE: both reads project ONE table — the roles the listing reports for a type are the
/// roles the limit catalog publishes a block under (the coordinator role excepted, which
/// carries no published limit), and a family the listing publishes is a value the refusal's
/// accepted-value set enumerates.
#[tokio::test]
async fn the_listing_and_the_limit_catalog_report_one_catalog() {
    let emulator = Emulator::new();
    let release = OFFERING_RELEASES[1];

    for (instance_type, expected) in CEILING_ROWS {
        let case = format!("{instance_type} on {release}");
        let answer = describe_limits(&emulator, release, instance_type, "").await;
        let limits = limits_by_role(&answer, &case);
        let mut published: Vec<String> = limits
            .as_object()
            .map(|entries| entries.keys().cloned().collect())
            .unwrap_or_default();
        published.sort();
        let mut with_limits: Vec<String> = expected
            .iter()
            .filter(|role| **role != "coordinator")
            .map(|role| (*role).to_owned())
            .collect();
        with_limits.sort();
        assert_eq!(
            published, with_limits,
            "case {case}: expected a limit block under the roles the listing reports that \
             carry limits, got {limits:?}"
        );
    }

    // The accepted-value set a refusal enumerates is the catalog's membership, so every size
    // of the newly published half is one of its values.
    let refusal = describe_limits(&emulator, release, UNKNOWN_TYPE, "").await;
    assert_eq!(
        refusal.status, 400,
        "case {UNKNOWN_TYPE}: expected the accepted-value refusal, got {} {:?}",
        refusal.status, refusal.body
    );
    let accepted: BTreeSet<String> = listed(&refusal, UNKNOWN_TYPE).into_iter().collect();
    for instance_type in GRAVITON_COMPUTE_LADDER {
        assert!(
            accepted.contains(instance_type),
            "case {instance_type}: expected the accepted-value set to carry every published \
             size, got {} values",
            accepted.len()
        );
    }

    // And it is the catalog rather than the listing of one release: it carries the
    // OpenSearch-optimized line an Elasticsearch release is offered none of.
    let elasticsearch = describe_limits(&emulator, OFFERING_RELEASES[0], UNKNOWN_TYPE, "").await;
    let from_elasticsearch: BTreeSet<String> = listed(&elasticsearch, UNKNOWN_TYPE)
        .into_iter()
        .collect();
    assert_eq!(
        accepted, from_elasticsearch,
        "case the two releases: expected one accepted-value set, got {} values against {}",
        accepted.len(),
        from_elasticsearch.len()
    );
}
