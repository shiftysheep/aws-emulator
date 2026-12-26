// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH service software release a domain can be moved onto —
//! `DomainStatus$ServiceSoftwareOptions`' `UpdateAvailable` ("True if you're able to update
//! your service software version"), `NewVersion` ("the new service software version, if one
//! is available") and `UpdateStatus` (`DeploymentStatus`: `ELIGIBLE` when a release is
//! waiting, `COMPLETED` when the domain is settled on the one it runs) —
//! `smithy_query(query="shape",shape="ServiceSoftwareOptions,DeploymentStatus")`.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness, the readiness wait and the two call wrappers come from
//! [`super::domain_lifecycle`], [`super::service_software_update`] and
//! [`super::service_software_rollback`]; this suite adds no second copy of them.
//!
//! The rule under test: the service goes on publishing service software builds for the
//! engine versions it supports, so a domain provisioned with the build current for its own
//! release reports the newest published build as the release it can be MOVED ONTO from the
//! moment it comes up, and one already running that build has none. Which is why the whole
//! deployment surface is reachable through the API alone: `StartServiceSoftwareUpdate`
//! deploys that release on a domain created through `CreateDomain`, and the rollback window
//! the landed deployment opens is what `RollbackServiceSoftwareUpdate` returns the domain
//! inside.
//!
//! Every expectation is READ OUT of the service's own published release catalog
//! (`crate::state::SERVICE_SOFTWARE_RELEASES`, the way [`super::service_software_release_catalog`]
//! reads it) rather than restated as a literal that goes stale the next time a release row is
//! published; what this suite states for itself is the FORM of a label and the relation
//! between the provisioned and the published build. The rows span what the rule generalises
//! over: both engine lines (where the label differs), two ages of release inside the
//! OpenSearch line, and the one release that has nothing later published for it. The
//! clock-owed waits poll the CONDITION (a settled domain, a landed deployment) rather than
//! sleeping for a span, so every case passes on a fast host and on a loaded one.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    DEPLOYMENT_STATUS_COMPLETED, DEPLOYMENT_STATUS_ELIGIBLE, DEPLOYMENT_STATUS_PENDING_UPDATE,
    DOMAIN_NOT_AVAILABLE_FOR_UPDATE, SERVICE_SOFTWARE_RELEASES,
};

use super::domain_lifecycle::{error_code, poll_until, settled_domain, string_member, Emulator};
use super::service_software_rollback::rollback;
use super::service_software_update::start;

/// The two releases inside the OpenSearch line the rows below pin by name: a current one —
/// also the release the deployment sequence runs on — and an older one, neither of which the
/// report that asked for this suite cited.
const CURRENT_RELEASE: &str = "OpenSearch_2.11";
const OLDER_RELEASE: &str = "OpenSearch_1.3";

/// And the legacy Elasticsearch release, whose label carries the build alone.
const LEGACY_RELEASE: &str = "Elasticsearch_7.10";

/// The build the service PROVISIONS a domain created on `engine_version` with, read out of
/// the published catalog rather than restated here.
fn provisioned_build(engine_version: &str) -> &'static str {
    SERVICE_SOFTWARE_RELEASES
        .iter()
        .find(|(version, _)| *version == engine_version)
        .map(|(_, build)| *build)
        .unwrap_or_else(|| {
            panic!("case {engine_version}: the published catalog carries a build for every release")
        })
}

/// The newest build that catalog carries: every label is `R` followed by the eight digits of
/// a calendar date, so the newest publication is the greatest label.
fn published_build() -> &'static str {
    SERVICE_SOFTWARE_RELEASES
        .iter()
        .map(|(_, build)| *build)
        .max()
        .expect("the published catalog is not empty")
}

/// The engine version whose row carries that newest build — the newest release the service
/// publishes, which therefore has nothing later to be offered.
fn newest_release() -> &'static str {
    SERVICE_SOFTWARE_RELEASES
        .iter()
        .max_by_key(|(_, build)| *build)
        .map(|(version, _)| *version)
        .expect("the published catalog is not empty")
}

/// The label a domain running `engine_version` reports `build` under.
///
/// The two forms the service publishes: an OpenSearch domain's label names the version in
/// front of the build with the separator an underscore (`OpenSearch_<major>_<minor>_R<date>`),
/// and a legacy Elasticsearch domain's is the build alone. Stated here, independently of the
/// implementation, so an expectation is a statement of the form rather than an echo of it.
fn label(engine_version: &str, build: &str) -> String {
    if let Some(version) = engine_version.strip_prefix("OpenSearch_") {
        return format!("OpenSearch_{}_{build}", version.replace('.', "_"));
    }
    build.to_string()
}

/// What `engine_version` must be offered: the published build under its own label, or
/// nothing at all once it IS the published build.
fn offered(engine_version: &str) -> Option<String> {
    let published = published_build();
    (published > provisioned_build(engine_version)).then(|| label(engine_version, published))
}

/// The domain name the row at `index` is created under: `DomainName` is
/// `^[a-z][a-z0-9\-]+$`, 3..28 characters.
fn domain_name(index: usize) -> String {
    format!("software-eligible-{index}")
}

/// One engine version a domain here is created on, with the case it stands for.
fn eligibility_rows() -> Vec<(&'static str, &'static str)> {
    vec![
        ("a current OpenSearch release", CURRENT_RELEASE),
        ("an older OpenSearch release", OLDER_RELEASE),
        ("a legacy Elasticsearch release", LEGACY_RELEASE),
        ("the newest release the service publishes", newest_release()),
    ]
}

/// `CreateDomain` for `name` on `engine_version`, asserting it was accepted.
///
/// The smallest body every release here is created with — a cluster of one node and a
/// volume — so the release is the only thing that differs between rows.
async fn create_on(emulator: &Emulator, name: &str, engine_version: &str, case: &str) {
    let created = emulator
        .create(json!({
            "DomainName": name,
            "EngineVersion": engine_version,
            "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
            "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "case {case}: expected CreateDomain({name:?} on {engine_version:?}) accepted, got {} \
         with {:?}",
        created.status, created.body
    );
}

/// The `ServiceSoftwareOptions` `DescribeDomain` reports for `name`.
async fn software(emulator: &Emulator, name: &str, case: &str) -> Value {
    let answer = emulator.describe(name).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected DescribeDomain({name:?}) to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainStatus"]["ServiceSoftwareOptions"].clone()
}

/// The three members every case below reads off a `ServiceSoftwareOptions`.
fn offer(options: &Value) -> (Option<&str>, Option<bool>, Option<&str>) {
    (
        options["UpdateStatus"].as_str(),
        options["UpdateAvailable"].as_bool(),
        options["NewVersion"].as_str(),
    )
}

/// RULE: a domain reports the newest published build as the release it can be moved onto
/// whenever that build is later than the one the service provisioned it with, and reports
/// none when it is already running it.
#[tokio::test]
async fn a_domain_is_offered_the_newest_published_build_for_the_release_it_runs() {
    let emulator = Emulator::new();
    let rows = eligibility_rows();

    // Every row's domain is created first, so the provisioning the clock owes them runs
    // alongside rather than one row after another.
    for (index, (case, engine_version)) in rows.iter().enumerate() {
        create_on(&emulator, &domain_name(index), engine_version, case).await;
    }

    // The table is only a table of the rule while it holds rows of BOTH kinds: a release
    // with a later build published for it, and the one that is itself the newest.
    assert!(
        rows.iter().any(|(_, version)| offered(version).is_some())
            && rows.iter().any(|(_, version)| offered(version).is_none()),
        "expected the rows to span both sides of the rule, got {:?}",
        rows.iter()
            .map(|(_, version)| (*version, offered(version)))
            .collect::<Vec<_>>()
    );

    for (index, (case, engine_version)) in rows.iter().enumerate() {
        let name = domain_name(index);
        settled_domain(&emulator, &name).await;
        let options = software(&emulator, &name, case).await;
        let waiting = offered(engine_version);
        let expected = match waiting {
            // "The new service software version, if one is available" is the empty version
            // for a domain with none, rather than no member at all.
            None => (Some(DEPLOYMENT_STATUS_COMPLETED), Some(false), Some("")),
            Some(ref label) => (
                Some(DEPLOYMENT_STATUS_ELIGIBLE),
                Some(true),
                Some(label.as_str()),
            ),
        };
        assert_eq!(
            offer(&options),
            expected,
            "case {case} ({engine_version}): expected {expected:?}, got {options:?}"
        );
        assert_eq!(
            string_member(&options, "CurrentVersion", case),
            label(engine_version, provisioned_build(engine_version)),
            "case {case} ({engine_version}): expected the build the service provisions for it, \
             got {options:?}"
        );
        assert_eq!(
            options["Cancellable"].as_bool(),
            Some(false),
            "case {case} ({engine_version}): nothing is scheduled on it to cancel, got {options:?}"
        );
    }
}

/// RULE, through the operation the offer gates: a domain created through `CreateDomain` can
/// be moved onto the release it was offered, that deployment lands on the service's own
/// clock, and the rollback window it opens returns the domain to the build it came off —
/// the whole sequence over the wire, with nothing written into the store.
#[tokio::test]
async fn the_offered_release_deploys_and_the_landed_deployment_can_be_rolled_back() {
    let emulator = Emulator::new();
    let case = "the deployment sequence";
    let name = "software-deployed";
    let running = label(CURRENT_RELEASE, provisioned_build(CURRENT_RELEASE));
    let offered = offered(CURRENT_RELEASE).unwrap_or_else(|| {
        panic!("case {case}: the catalog must publish a later build than {CURRENT_RELEASE}'s")
    });

    create_on(&emulator, name, CURRENT_RELEASE, case).await;
    settled_domain(&emulator, name).await;
    assert_eq!(
        offer(&software(&emulator, name, case).await),
        (
            Some(DEPLOYMENT_STATUS_ELIGIBLE),
            Some(true),
            Some(offered.as_str())
        ),
        "case {case}: expected the created domain to be offered the published build"
    );

    // The update is accepted on the read that first reported the domain quiet, and the
    // instant the call returns it is scheduled onto the offered release rather than
    // already applied.
    let started = start(&emulator, name, json!({})).await;
    assert_eq!(
        started.status, 200,
        "case {case}: expected StartServiceSoftwareUpdate accepted, got {} with {:?}",
        started.status, started.body
    );
    let answered = started.body["ServiceSoftwareOptions"].clone();
    assert_eq!(
        (
            answered["UpdateStatus"].as_str(),
            answered["CurrentVersion"].as_str(),
            answered["NewVersion"].as_str(),
        ),
        (
            Some(DEPLOYMENT_STATUS_PENDING_UPDATE),
            Some(running.as_str()),
            Some(offered.as_str()),
        ),
        "case {case}: expected the update scheduled onto the offered release, got {answered:?}"
    );
    assert_eq!(
        software(&emulator, name, case).await,
        answered,
        "case {case}: expected DescribeDomain to report the record the start answered with"
    );

    // Polling the domain ALONE lands it: nothing else drives the deployment.
    poll_until(case, || async {
        software(&emulator, name, case).await["CurrentVersion"].as_str() == Some(&offered)
    })
    .await;
    let landed = software(&emulator, name, case).await;
    assert_eq!(
        (
            landed["UpdateStatus"].as_str(),
            string_member(&landed, "CurrentVersion", case).as_str(),
            landed["UpdateAvailable"].as_bool(),
        ),
        (
            Some(DEPLOYMENT_STATUS_COMPLETED),
            offered.as_str(),
            Some(false)
        ),
        "case {case}: expected the domain settled on the release it was moved onto, got {landed:?}"
    );

    // ... and the window that landing opened is one a rollback is accepted inside, back onto
    // the build the domain came off.
    let rolled = rollback(&emulator, name).await;
    assert_eq!(
        rolled.status, 200,
        "case {case}: expected RollbackServiceSoftwareUpdate accepted, got {} with {:?}",
        rolled.status, rolled.body
    );
    let options = rolled.body["RollbackServiceSoftwareOptions"].clone();
    assert_eq!(
        (
            options["RollbackAvailable"].as_bool(),
            options["CurrentVersion"].as_str(),
            options["NewVersion"].as_str(),
        ),
        (Some(true), Some(offered.as_str()), Some(running.as_str())),
        "case {case}: expected the rollback onto the build the domain came off, got {options:?}"
    );

    poll_until(case, || async {
        software(&emulator, name, case).await["CurrentVersion"].as_str() == Some(&running)
    })
    .await;
    let returned = software(&emulator, name, case).await;
    assert_eq!(
        (
            string_member(&returned, "CurrentVersion", case).as_str(),
            returned["UpdateStatus"].as_str(),
            returned["NewVersion"].as_str(),
        ),
        (
            running.as_str(),
            Some(DEPLOYMENT_STATUS_ELIGIBLE),
            Some(offered.as_str()),
        ),
        "case {case}: expected the domain back on the build it came off with the release it \
         left available again, got {returned:?}"
    );
}

/// RULE, on the side where the offer is empty: a domain already running the newest published
/// build has no release to deploy, so the start is refused with the operation's modelled
/// `ValidationException` and the record is left exactly as it was.
#[tokio::test]
async fn a_domain_on_the_newest_published_build_is_refused_a_deployment() {
    let emulator = Emulator::new();
    let case = "a domain with nothing later published for it";
    let name = "software-up-to-date";
    let release = newest_release();
    assert!(
        offered(release).is_none(),
        "case {case}: expected {release} to carry the newest published build"
    );

    create_on(&emulator, name, release, case).await;
    settled_domain(&emulator, name).await;
    let before = software(&emulator, name, case).await;

    let refused = start(&emulator, name, json!({})).await;
    assert_eq!(
        (refused.status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "case {case}: expected the modelled validation refusal, got {} with {:?}",
        refused.status,
        refused.body
    );
    assert_eq!(
        refused.body["message"]
            .as_str()
            .or(refused.body["Message"].as_str()),
        Some(DOMAIN_NOT_AVAILABLE_FOR_UPDATE),
        "case {case}: expected the service's one wording for a domain that cannot take an \
         update, got {:?}",
        refused.body
    );
    assert_eq!(
        software(&emulator, name, case).await,
        before,
        "case {case}: a refused start must leave the record alone"
    );
}
