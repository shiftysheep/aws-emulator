// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that the service provisions a service-software build for EVERY release
//! it publishes — the relation the two tables this service states its engine catalog in have
//! to keep.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client sees,
//! not what a handler returns. The harness and the catalog readers come from
//! [`super::domain_lifecycle`], [`super::version_catalog`] and
//! [`super::instance_type_catalog`]; this suite adds no second copy of them.
//!
//! The rule, asserted over the WHOLE published set rather than over one cited release: a
//! release the service publishes is a release it RUNS, so a domain created on any release of
//! the published listing comes up reporting the build the service currently provisions for
//! that release — a build of its own, labelled for the release it was built for — and the
//! build of a later release is never older than the build of an earlier one. A release the
//! listing stops short of therefore has no build to report and no domain to report it on,
//! and a release the listing carries can never share another release's build.
//!
//! The rows are the published listing itself (`ListVersions`, which projects
//! `crate::state::SUPPORTED_ENGINE_VERSIONS`, the one statement of which releases the service
//! runs) rather than a list written here, so they span both engine lines and every major and
//! minor the catalog carries, including releases no report has cited. The instance type each
//! case creates its domain on is read off that release's OWN published catalog for the same
//! reason.
//!
//! [`super::published_engine_version_currency`] is where WHICH releases the catalog carries
//! is asserted and [`super::service_software_release_catalog`] states the build a sampled
//! release reports; this suite states that the two tables cover the same set.

use std::collections::BTreeSet;

use serde_json::json;

use super::domain_lifecycle::{settled_domain, string_member, Emulator};
use super::instance_type_catalog::{roles, whole_listing};
use super::version_catalog::{list, versions};

/// The node role a cluster's own instance type has to carry, as `InstanceTypeDetails$InstanceRole`
/// reports it ("whether the instance acts as a data node, a dedicated master node, or an
/// UltraWarm node"): a warm-only type is no type a domain's cluster is created on.
const DATA_ROLE: &str = "data";

/// The `R<YYYYMMDD>` build a reported `CurrentVersion` ends in, or `None` when it ends in no
/// such label.
///
/// `ServiceSoftwareOptions$CurrentVersion` is typed as a plain `String`
/// (`smithy_query(query="shape",shape="com.amazonaws.opensearch#ServiceSoftwareOptions")`),
/// so the form is the service's own: the build is `R` followed by the eight digits of a
/// calendar date, reported alone on the legacy engine line and behind the release it was
/// built for on the OpenSearch one.
fn build_of(stated: &str) -> Option<&str> {
    let build = stated.rsplit('_').next()?;
    let date = build.strip_prefix('R')?;
    (date.len() == 8 && date.chars().all(|digit| digit.is_ascii_digit())).then_some(build)
}

/// The label a domain running `release` reports its build under, with the build itself
/// taken from the answer: the release's own spelling with `.` replaced by `_` in front of the
/// build on the OpenSearch line, and the build alone on the legacy Elasticsearch line.
fn expected_label(release: &str, build: &str) -> String {
    if release.starts_with("OpenSearch") {
        format!("{}_{build}", release.replace('.', "_"))
    } else {
        build.to_owned()
    }
}

/// An instance type `release`'s own published catalog offers a data node on.
async fn data_instance_type(emulator: &Emulator, release: &str) -> String {
    let listing = whole_listing(emulator, release, "").await;
    listing
        .iter()
        .find(|entry| roles(entry, release).iter().any(|role| role == DATA_ROLE))
        .map(|entry| string_member(entry, "InstanceType", release))
        .unwrap_or_else(|| {
            panic!(
                "case {release}: expected the release's own catalog to publish a data-node \
                 instance type, got {listing:?}"
            )
        })
}

/// The domain name the row at `index` is created under: `DomainName` is
/// `^[a-z][a-z0-9\-]+$`, 3..28 characters.
fn domain_name(index: usize) -> String {
    format!("release-build-{index}")
}

#[tokio::test]
async fn every_published_release_comes_up_on_a_build_of_its_own() {
    let emulator = Emulator::new();
    let catalog = versions(&list(&emulator, "").await, "the published listing").to_vec();
    assert!(
        catalog.len() > 1,
        "case the published listing: expected the catalog the service publishes, got {catalog:?}"
    );

    // Every row's domain is created first, so the provisioning the clock owes them runs
    // alongside rather than one row after another.
    let mut instance_types: Vec<String> = Vec::new();
    for (index, release) in catalog.iter().enumerate() {
        let instance_type = data_instance_type(&emulator, release).await;
        let created = emulator
            .create(json!({
                "DomainName": domain_name(index),
                "EngineVersion": release,
                "ClusterConfig": { "InstanceType": instance_type, "InstanceCount": 1 },
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {release} on {instance_type}: expected a release the listing carries to be \
             created on, got {} with {:?}",
            created.status, created.body
        );
        instance_types.push(instance_type);
    }

    // The listing is published newest release first, so the builds below are read in that
    // order and a build may never get older along it.
    let mut reported: Vec<String> = Vec::new();
    for (index, release) in catalog.iter().enumerate() {
        let status = settled_domain(&emulator, &domain_name(index)).await;
        let stated = string_member(&status["ServiceSoftwareOptions"], "CurrentVersion", release);
        let build = build_of(&stated).unwrap_or_else(|| {
            panic!(
                "case {release}: expected the build the service provisions for it, R followed by \
                 a calendar date, got {stated:?}"
            )
        });
        assert_eq!(
            stated,
            expected_label(release, build),
            "case {release}: expected the build to be labelled for the release it was built for, \
             got {stated:?}"
        );
        reported.push(build.to_owned());
    }

    for (pair, releases) in reported.windows(2).zip(catalog.windows(2)) {
        assert!(
            pair[0] >= pair[1],
            "case {} after {}: expected the later release's build not to be older, got {} \
             against {}",
            releases[0],
            releases[1],
            pair[0],
            pair[1]
        );
    }

    // One build per release, which is what a release having a build OF ITS OWN means: a
    // release the build table does not carry would report the build of another release.
    let distinct: BTreeSet<&String> = reported.iter().collect();
    assert_eq!(
        distinct.len(),
        reported.len(),
        "expected each published release to report a build of its own, got {reported:?} for \
         {catalog:?}"
    );
}
