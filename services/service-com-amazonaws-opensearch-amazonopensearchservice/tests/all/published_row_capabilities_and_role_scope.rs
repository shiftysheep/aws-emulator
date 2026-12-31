// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what ONE row of the published instance-type catalog reports: the
//! capability flags that follow the instance FAMILY, the node roles that follow the family
//! and the SIZE, and the sizes a family is published in at all.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness comes from [`super::domain_lifecycle`] and
//! the per-operation calls from the suites that own those operations
//! ([`super::instance_type_catalog`], [`super::instance_type_limits`]); this suite adds no
//! second copy of them, and states the rules those suites did not:
//!
//! * `EncryptionEnabled` reports a capability of the HARDWARE, published per family: the
//!   service publishes the two encryption features as unavailable on the burstable previous
//!   generation and on the general-purpose and memory-optimized previous generations, and as
//!   available on every other family — the storage-optimized previous generations among
//!   them, which share neither the generation nor the class of the three it withholds them
//!   from;
//! * the dedicated-coordinator role is published on a BAND of sizes of a coordinator-capable
//!   family: from the smallest size the service provisions such a node on up to the ceiling
//!   that family publishes, so the sizes below the band and above it report the two other
//!   hot-tier roles alone;
//! * a family is published in the sizes the service offers it in, and in no other: a size
//!   the modelled snapshot declares and the service has withdrawn is published by no
//!   release and is named by neither the listing nor the accepted-value set a refusal
//!   states.
//!
//! Each rule is asserted over a TABLE spanning what it generalises over — the families and
//! classes for the first, the whole size ladder and both halves of a fleet for the second,
//! and both of the catalog's two reads for the third — and every row names a type the report
//! that asked for this suite did not cite.

use std::collections::BTreeSet;

use serde_json::Value;

use super::constraint_refusal_messages::message;
use super::domain_lifecycle::{error_code, Emulator};
use super::instance_type_catalog::{
    details, flag, instance_types, list_type, roles, whole_listing,
};
use super::instance_type_limits::describe_limits;

/// A release past every capability prerequisite the catalog gates a feature on, so a row
/// read on it reports what the FAMILY publishes rather than what the engine lacks.
const CURRENT_RELEASE: &str = "OpenSearch_2.19";

/// A release OLDER than the one the service offers encryption from, so the same rows report
/// the pair unsupported whatever their family: the member needs both halves.
const BEFORE_ENCRYPTION: &str = "Elasticsearch_1.5";

/// A release past the encryption prerequisite on the LEGACY engine line, so the family half
/// of the rule is read on both lines.
const LEGACY_RELEASE: &str = "Elasticsearch_7.10";

/// One row of the encryption table: an instance type and whether the service publishes the
/// two encryption features as available on its family.
///
/// Source of the rows: the catalog's own statement of which families the features are
/// withheld from (`state::UNENCRYPTED_FAMILIES`), spanned by class and by generation — the
/// three withheld families at more than one size each, and, on the other side, the
/// storage-optimized previous generations (`i2`, `d2`), a previous-generation
/// general-purpose and compute family, and current families of four classes.
const ENCRYPTION_ROWS: [(&str, bool); 16] = [
    ("m3.medium.search", false),
    ("m3.xlarge.search", false),
    ("r3.large.search", false),
    ("r3.4xlarge.search", false),
    ("t2.small.search", false),
    ("t2.medium.search", false),
    ("i2.xlarge.search", true),
    ("i2.2xlarge.search", true),
    ("d2.xlarge.search", true),
    ("d2.8xlarge.search", true),
    ("m4.2xlarge.search", true),
    ("c4.4xlarge.search", true),
    ("t3.medium.search", true),
    ("r6gd.2xlarge.search", true),
    ("i4g.4xlarge.search", true),
    ("ultrawarm1.medium.search", true),
];

/// One row of the role table: an instance type and the roles the catalog publishes for it.
///
/// Source of the rows: the role set the catalog publishes per family
/// (`state::ROLES_WITH_COORDINATOR` and its siblings) narrowed to the band of sizes the
/// service provisions a dedicated coordinator node on (`state::COORDINATOR_SIZE_FLOOR` and
/// `state::COORDINATOR_SIZE_CEILINGS`). The rows walk a coordinator-capable family's whole
/// ladder — the size below the floor, the floor itself, the fleet's ceiling, the size one
/// past it and the size one past the widest published ceiling — and take each bound on BOTH
/// halves of the current fleet, since the ceiling is the family's; the last two rows are the
/// families published for the data tier alone and for the warm tier, which publish the role
/// on no size at all.
const ROLE_ROWS: [(&str, &[&str]); 16] = [
    // Below the floor: the smallest size a coordinator-capable family is offered in.
    ("m8g.medium.search", &["data", "master"]),
    ("r8g.medium.search", &["data", "master"]),
    ("m7g.medium.search", &["data", "master"]),
    // The floor, and a size inside the band.
    ("m8g.large.search", &["data", "master", "coordinator"]),
    ("m7g.large.search", &["data", "master", "coordinator"]),
    ("c7i.2xlarge.search", &["data", "master", "coordinator"]),
    // The fleet's ceiling.
    ("m8g.12xlarge.search", &["data", "master", "coordinator"]),
    ("c7g.12xlarge.search", &["data", "master", "coordinator"]),
    // One size past it: inside the Graviton3 families' own published ceiling, past the
    // ceiling of every other family of the same fleet.
    ("m7g.16xlarge.search", &["data", "master", "coordinator"]),
    ("c7g.16xlarge.search", &["data", "master", "coordinator"]),
    ("r7g.16xlarge.search", &["data", "master", "coordinator"]),
    ("m8g.16xlarge.search", &["data", "master"]),
    ("r7i.16xlarge.search", &["data", "master"]),
    // One size past the widest published ceiling.
    ("m8g.24xlarge.search", &["data", "master"]),
    // The families published for one tier alone: no size of them reports the role.
    ("or1.2xlarge.search", &["data"]),
    ("ultrawarm1.large.search", &["ultra_warm"]),
];

/// The sizes the service publishes the UltraWarm family in.
///
/// Source: the catalog's own entry for that family, whose sizes are the ones both of the
/// catalog's reads carry.
const PUBLISHED_WARM_SIZES: [&str; 2] = ["ultrawarm1.medium.search", "ultrawarm1.large.search"];

/// A size the modelled snapshot declares for that family and the service does not publish
/// (`state::WITHDRAWN_MODELLED_INSTANCE_TYPES`).
const WITHDRAWN_WARM_SIZE: &str = "ultrawarm1.xlarge.search";

/// Every release the catalog is read on below, so no rule rests on one release or one
/// engine line. Source of the set: the engine versions `ListVersions` publishes, which
/// [`super::version_catalog`] holds.
const RELEASES: [&str; 4] = [
    "Elasticsearch_6.8",
    LEGACY_RELEASE,
    "OpenSearch_1.0",
    CURRENT_RELEASE,
];

/// The one entry the narrowed read reports for `instance_type` on `release`, or `None` when
/// the release publishes no such entry — so a case reads its premise off the ANSWER.
async fn entry_of(emulator: &Emulator, release: &str, instance_type: &str) -> Option<Value> {
    let case = format!("{instance_type} on {release}");
    let answer = list_type(emulator, release, instance_type).await;
    if answer.status != 200 {
        return None;
    }
    let mut entries = details(&answer, &case);
    assert!(
        entries.len() <= 1,
        "case {case}: expected at most the one entry the type names, got {}",
        entries.len()
    );
    entries.pop()
}

/// RULE: `EncryptionEnabled` is the pairing of a capability the FAMILY provides with a
/// release that has it, so it follows the family on every release past the prerequisite and
/// is off for every family on a release before it.
#[tokio::test]
async fn the_encryption_member_follows_the_family_on_every_release_that_has_the_features() {
    let emulator = Emulator::new();

    for (instance_type, available) in ENCRYPTION_ROWS {
        for release in [CURRENT_RELEASE, LEGACY_RELEASE] {
            let case = format!("{instance_type} on {release}");
            let Some(entry) = entry_of(&emulator, release, instance_type).await else {
                panic!("case {case}: expected the release to publish the row's type");
            };
            let reported = flag(&entry, "EncryptionEnabled", &case);
            assert_eq!(
                reported, available,
                "case {case}: expected the two encryption features to follow the family \
                 ({available}), got {reported}"
            );
        }

        // The release half of the same member: a release older than the one the service
        // offers encryption from reports the pair unsupported for every family, the ones
        // that do provide it included.
        let case = format!("{instance_type} on {BEFORE_ENCRYPTION}");
        if let Some(entry) = entry_of(&emulator, BEFORE_ENCRYPTION, instance_type).await {
            let reported = flag(&entry, "EncryptionEnabled", &case);
            assert!(
                !reported,
                "case {case}: expected a release older than the feature to report the pair \
                 unsupported, got {reported}"
            );
        }
    }

    // The table really spans both answers, so neither assertion above is vacuous.
    let available = ENCRYPTION_ROWS.iter().filter(|(_, row)| *row).count();
    assert!(
        available >= 4 && available + 4 <= ENCRYPTION_ROWS.len(),
        "case the encryption table: expected rows on both sides of the rule, got {available} \
         of {} available",
        ENCRYPTION_ROWS.len()
    );
}

/// RULE: the dedicated-coordinator role is published on the band of sizes the service
/// provisions such a node on — from the published floor up to the family's own published
/// ceiling — so the sizes below and above the band report the family's other roles alone, on
/// every release that offers the type.
#[tokio::test]
async fn the_coordinator_role_is_published_on_the_band_of_sizes_its_family_publishes() {
    let emulator = Emulator::new();

    let mut with_coordinator = 0_usize;
    for (instance_type, expected) in ROLE_ROWS {
        let expected: Vec<String> = expected.iter().map(|role| (*role).to_owned()).collect();
        if expected.iter().any(|role| role == "coordinator") {
            with_coordinator += 1;
        }
        let mut offering_releases = 0_usize;
        for release in RELEASES {
            let case = format!("{instance_type} on {release}");
            let Some(entry) = entry_of(&emulator, release, instance_type).await else {
                continue;
            };
            offering_releases += 1;
            let reported = roles(&entry, &case);
            assert_eq!(
                reported, expected,
                "case {case}: expected the roles the service publishes for the type, got \
                 {reported:?}"
            );
        }
        assert!(
            offering_releases > 0,
            "case {instance_type}: expected some release of the table to publish the type"
        );
    }

    // The table spans both answers of the rule, so the band is a distinction rather than a
    // blanket one.
    assert!(
        with_coordinator >= 4 && with_coordinator + 4 <= ROLE_ROWS.len(),
        "case the role table: expected rows on both sides of the band, got {with_coordinator} \
         of {} carrying the role",
        ROLE_ROWS.len()
    );
}

/// RULE: a family is published in the sizes the service offers it in and in no other, and
/// both reads of the catalog state the same sizes — so a size the modelled snapshot declares
/// and the service has withdrawn is published by no release and accepted by neither read.
#[tokio::test]
async fn a_withdrawn_size_is_published_by_no_release_and_accepted_by_neither_read() {
    let emulator = Emulator::new();

    for release in RELEASES {
        let published: BTreeSet<String> = instance_types(&whole_listing(&emulator, release, "").await)
            .into_iter()
            .collect();
        // A release that offers the warm tier at all publishes the sizes the service offers
        // it in; one that predates the tier publishes none of them. Either way the withdrawn
        // size is published by neither.
        let offers_warm = published.contains(PUBLISHED_WARM_SIZES[0]);
        for size in PUBLISHED_WARM_SIZES {
            assert_eq!(
                published.contains(size),
                offers_warm,
                "case {size} on {release}: expected the sizes the service publishes the \
                 family in to be published together, got {} entries",
                published.len()
            );
        }
        assert!(
            !published.contains(WITHDRAWN_WARM_SIZE),
            "case {WITHDRAWN_WARM_SIZE} on {release}: expected a withdrawn size to be \
             published by no release, got it among {} entries",
            published.len()
        );
    }

    // The limit catalog is the other read of the same catalog: it answers for the published
    // sizes and refuses the withdrawn one as a value naming no instance type, stating the
    // accepted set — which carries the published sizes and not the withdrawn one.
    for size in PUBLISHED_WARM_SIZES {
        let case = format!("{size} on {CURRENT_RELEASE}");
        let answer = describe_limits(&emulator, CURRENT_RELEASE, size, "").await;
        assert_eq!(
            answer.status, 200,
            "case {case}: expected the limits read to answer for a published size, got {} {:?}",
            answer.status, answer.body
        );
    }

    let case = format!("{WITHDRAWN_WARM_SIZE} on {CURRENT_RELEASE}");
    let answer = describe_limits(&emulator, CURRENT_RELEASE, WITHDRAWN_WARM_SIZE, "").await;
    assert_eq!(
        answer.status, 400,
        "case {case}: expected a withdrawn size to name no instance type, got {} {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        error_code(&answer),
        "ValidationException",
        "case {case}: expected the constraint refusal, got {:?}",
        answer.body
    );
    let stated = message(&answer, &case);
    let accepted: BTreeSet<&str> = stated
        .rsplit_once("enum value set: [")
        .and_then(|(_, tail)| tail.strip_suffix(']'))
        .unwrap_or_else(|| panic!("case {case}: expected a bracketed value set, got {stated:?}"))
        .split(", ")
        .collect();
    for size in PUBLISHED_WARM_SIZES {
        assert!(
            accepted.contains(size),
            "case {case}: expected the accepted set to carry the published size {size}, got \
             {} values",
            accepted.len()
        );
    }
    assert!(
        !accepted.contains(WITHDRAWN_WARM_SIZE),
        "case {case}: expected the accepted set to carry no withdrawn size, got {} values",
        accepted.len()
    );
}
