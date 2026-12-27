// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that the engine-version catalog this service publishes is a SET a
//! release is a MEMBER of — not a range of releases, and not a floor and a ceiling.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The harness and the catalog readers come from
//! [`super::domain_lifecycle`], [`super::version_catalog`], [`super::compatible_versions`],
//! [`super::instance_type_catalog`] and [`super::constraint_refusal_messages`]; this suite
//! adds no second copy of them.
//!
//! The rule, asserted over sets of inputs rather than over one recorded call: every
//! version-aware answer projects the ONE set of releases the service publishes, so a
//! release that set does not carry is offered NOWHERE and every release it does carry is
//! served everywhere. So:
//!
//! * a well-formed release the catalog does not carry — one sitting INSIDE the span the
//!   catalog covers as well as one past its newest release — is no member of the published
//!   listing, is the source of no row of the upgrade table and the target of no row of it,
//!   is refused by each read keyed on a release with the sentence that enumerates the
//!   catalog, and is refused as the engine a domain is created on;
//! * every release the listing DOES carry is served by the read keyed on a release, so what
//!   refuses the cases above is MEMBERSHIP of the published set rather than how new or how
//!   old the value is;
//! * the catalog that refusal enumerates is the published listing itself — the same
//!   releases in the same order — so the two ways a client reads the set cannot disagree.
//!
//! The candidate releases are DERIVED from the published listing (the gaps it leaves inside
//! its own span, and the releases past its head) rather than named here, so the cases follow
//! the catalog as it changes instead of pinning one release.
//!
//! [`super::published_engine_version_currency`] is where WHICH releases the catalog carries
//! is asserted; this suite states that nothing outside it is offered.

use serde_json::json;

use super::compatible_versions::{compatible, entries, rank, target_versions};
use super::constraint_refusal_messages::message;
use super::domain_lifecycle::{error_code, string_member, Emulator, PREFIX};
use super::instance_type_catalog::{details, list as instance_type_details};
use super::version_catalog::{list, versions};

/// An instance type the service publishes, so a refusal of a read keyed on BOTH a release
/// and an instance type is the release's and not the type's. Source: the published
/// instance-type catalog ([`super::instance_type_catalog`]'s own suite).
const INSTANCE_TYPE: &str = "r6g.large.search";

/// Whether `VersionString`'s own `@length(min 14, max 18)` and `@pattern`
/// `^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$`
/// (`smithy_query(query="shape",shape="com.amazonaws.opensearch#VersionString")`) admit a
/// value — so a candidate built below is refused for the CATALOG and not for the boundary.
fn admitted(version: &str) -> bool {
    let Some((engine, numbers)) = version.split_once('_') else {
        return false;
    };
    let Some((major, minor)) = numbers.split_once('.') else {
        return false;
    };
    let digits = |part: &str, most: usize| {
        !part.is_empty() && part.len() <= most && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    let shape = match engine {
        "Elasticsearch" => digits(major, 1) && digits(minor, 2),
        "OpenSearch" => digits(major, 2) && digits(minor, 2),
        _ => false,
    };
    shape && (14..=18).contains(&version.len())
}

/// The engine a release names — the part in front of the `_` of a `VersionString`.
fn engine_of(version: &str) -> &str {
    version
        .split_once('_')
        .map(|(engine, _)| engine)
        .unwrap_or_else(|| panic!("case {version}: expected an <engine>_<major>.<minor> release"))
}

/// Releases the published listing does NOT carry, derived from the listing itself:
///
/// * one inside each GAP the listing leaves in its own span — the minor after a published
///   minor whose successor the listing skips, and the first minor of a major line the
///   listing skips between two majors of one engine;
/// * the releases just PAST its head, which nothing published is later than.
///
/// Every candidate is inside the member's own constraints ([`admitted`]), so what answers
/// for it below is the catalog rather than the request boundary.
fn unpublished_candidates(catalog: &[String]) -> Vec<String> {
    let mut candidates: Vec<String> = Vec::new();
    // The listing descends, so each window holds the later release in front of the
    // earlier one.
    for pair in catalog.windows(2) {
        let (later, earlier) = (&pair[0], &pair[1]);
        let (later_rank, earlier_rank) = (rank(later), rank(earlier));
        if later_rank.0 != earlier_rank.0 {
            // The two sit on different engine lines: the step between them is the
            // crossing the service publishes, not a gap in a line.
            continue;
        }
        let engine = engine_of(later);
        if later_rank.1 == earlier_rank.1 && later_rank.2 > earlier_rank.2 + 1 {
            candidates.push(format!(
                "{engine}_{}.{}",
                earlier_rank.1,
                earlier_rank.2 + 1
            ));
        }
        if later_rank.1 > earlier_rank.1 + 1 {
            candidates.push(format!("{engine}_{}.0", earlier_rank.1 + 1));
        }
    }

    if let Some(head) = catalog.first() {
        let engine = engine_of(head);
        let (_, major, minor) = rank(head);
        candidates.push(format!("{engine}_{major}.{}", minor + 1));
        candidates.push(format!("{engine}_{}.0", major + 1));
    }

    candidates.retain(|candidate| admitted(candidate) && !catalog.contains(candidate));
    candidates.dedup();
    candidates
}

/// The releases the refusal sentence enumerates: the comma-separated list it states
/// between `[` and `]`.
fn enumerated(sentence: &str, case: &str) -> Vec<String> {
    let listed = sentence
        .split_once('[')
        .and_then(|(_, rest)| rest.rsplit_once(']'))
        .map(|(listed, _)| listed)
        .unwrap_or_else(|| {
            panic!("case {case}: expected the refusal to enumerate a catalog, got {sentence:?}")
        });
    listed.split(", ").map(str::to_owned).collect()
}

/// The `SourceVersion` of every row of the published upgrade table.
fn sources(table: &[serde_json::Value]) -> Vec<String> {
    table
        .iter()
        .map(|entry| string_member(entry, "SourceVersion", "a row of the published upgrade table"))
        .collect()
}

/// RULE: a well-formed release the published set does not carry is offered by no answer —
/// not by the listing, not by the upgrade table, not by a read keyed on a release, and not
/// by a create.
#[tokio::test]
async fn a_release_the_published_set_does_not_carry_is_offered_nowhere() {
    let emulator = Emulator::new();
    let catalog = versions(&list(&emulator, "").await, "the published listing");
    let table = entries(
        &compatible(&emulator, None).await,
        "the published upgrade table",
    );
    let rows = unpublished_candidates(&catalog);
    assert!(
        rows.len() >= 3,
        "case the candidate set: expected the published listing to leave gaps inside its span \
         and to have releases past its head, got {catalog:?}"
    );

    let expected_catalog = catalog.join(", ");
    for (index, candidate) in rows.iter().enumerate() {
        assert!(
            !catalog.contains(candidate),
            "case {candidate}: expected the published listing not to carry it, got {catalog:?}"
        );

        // No row of the upgrade table is sourced on it, and no row reaches it.
        assert!(
            !sources(&table).contains(candidate),
            "case {candidate}: expected no row of the upgrade table to be sourced on a release \
             the listing does not carry, got sources {:?}",
            sources(&table)
        );
        for entry in &table {
            let source = string_member(entry, "SourceVersion", candidate);
            let targets = target_versions(entry, candidate);
            assert!(
                !targets.contains(candidate),
                "case {candidate}: expected no row of the upgrade table to reach a release the \
                 listing does not carry, got {source} -> {targets:?}"
            );
        }

        // Each read KEYED on a release refuses it, with the sentence that enumerates the
        // catalog it was resolved against — the listing, in the order it is published in.
        let expected = format!(
            "Unsupported Version: {candidate}, allowed Versions are: [{expected_catalog}]"
        );
        for (read, uri) in [
            (
                "the instance types published for a release",
                format!("{PREFIX}/opensearch/instanceTypeDetails/{candidate}"),
            ),
            (
                "the limits of one instance type on a release",
                format!("{PREFIX}/opensearch/instanceTypeLimits/{candidate}/{INSTANCE_TYPE}"),
            ),
        ] {
            let case = format!("{candidate} / {read}");
            let refused = emulator.call("GET", &uri, None).await;
            assert_eq!(
                refused.status, 400,
                "case {case}: expected the read to be refused 400, got {} with {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                error_code(&refused),
                "ValidationException",
                "case {case}: expected ValidationException, got {:?}",
                refused.body
            );
            assert_eq!(
                message(&refused, &case),
                expected,
                "case {case}: expected the refusal to enumerate the published catalog"
            );
        }

        // And no domain runs it, so a release the catalog withholds cannot enter the
        // service's state by another door.
        let name = format!("unpublished-release-{index}");
        let created = emulator
            .create(json!({ "DomainName": name, "EngineVersion": candidate }))
            .await;
        assert_eq!(
            created.status, 400,
            "case {candidate}: expected a create naming it to be refused 400, got {} with {:?}",
            created.status, created.body
        );
    }
}

/// RULE: every release the published listing carries is served by the read keyed on a
/// release, and the catalog a refusal enumerates IS that listing — so what refuses the
/// cases above is membership of the one published set.
#[tokio::test]
async fn every_published_release_is_served_and_the_refusal_enumerates_the_listing() {
    let emulator = Emulator::new();
    let catalog = versions(&list(&emulator, "").await, "the published listing");
    assert!(
        catalog.len() > 1,
        "case the published listing: expected the catalog the service publishes, got {catalog:?}"
    );

    for release in &catalog {
        let answer = instance_type_details(&emulator, release, "").await;
        let rows = details(&answer, release);
        assert!(
            !rows.is_empty(),
            "case {release}: expected the instance types published for a release the listing \
             carries, got {} with {:?}",
            answer.status,
            answer.body
        );
    }

    // The refusal's enumeration is the listing itself: same releases, same order. Asked for
    // with a value derived from the head, so the case names no release of its own.
    let past_the_head = unpublished_candidates(&catalog)
        .into_iter()
        .next_back()
        .expect("a release past the newest published one is constructible");
    let case = format!("{past_the_head} / the enumerated catalog");
    let refused = emulator
        .call(
            "GET",
            &format!("{PREFIX}/opensearch/instanceTypeDetails/{past_the_head}"),
            None,
        )
        .await;
    assert_eq!(
        refused.status, 400,
        "case {case}: expected the read to be refused 400, got {} with {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        enumerated(&message(&refused, &case), &case),
        catalog,
        "case {case}: expected the refusal to enumerate the published listing, got {:?}",
        refused.body
    );
}
