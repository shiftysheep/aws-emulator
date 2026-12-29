// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE service software record every projection of a domain's
//! `DomainStatus` reports — `CreateDomain`'s own answer, `DescribeDomain`,
//! `DescribeDomains` and `DeleteDomain`.
//!
//! RULE: `ServiceSoftwareOptions` is a projection of the service software the domain's
//! record holds, so every operation that answers a `DomainStatus` reports that one record:
//! a domain running the release the service publishes for its engine line has nothing to be
//! moved onto, hence `UpdateAvailable` false ("true if you're able to update your service
//! software version"), `UpdateStatus` `COMPLETED`, `NewVersion` the empty version ("the new
//! service software version, if one is available") and the service's fixed sentence for a
//! domain with no update in `Description` ("a description of the service software update
//! status"); a domain whose record DOES carry a release waiting reports that release, with
//! `UpdateAvailable` true and `UpdateStatus` `ELIGIBLE`, through the same four readers
//! (`smithy_query(query="shape",shape="com.amazonaws.opensearch#ServiceSoftwareOptions,com.amazonaws.opensearch#DeploymentStatus")`;
//! `CreateDomain` POST /2021-01-01/opensearch/domain, `DescribeDomain` GET
//! /2021-01-01/opensearch/domain/{DomainName}, `DescribeDomains` POST
//! /2021-01-01/opensearch/domain-info and `DeleteDomain` DELETE
//! /2021-01-01/opensearch/domain/{DomainName}, each answering a `DomainStatus`).
//!
//! WHAT IS DELTA HERE: [`super::service_software_eligibility`] asserts WHICH release a
//! domain is offered, and [`super::settled_domain_scheduled_actions`] asserts the members a
//! settled domain reports to `DescribeDomain`. Neither reaches the other three readers, and
//! the fault these cases pin was exactly that one of them could report a pending update
//! where the record carries none. So the cases below assert every reader of one domain
//! against the record, and against each other.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness, the readiness wait and the record seams come from
//! [`super::domain_lifecycle`] and [`super::service_software_update`]; this suite adds no
//! second copy of them. The rows span what the rule generalises over: both engine lines
//! (whose release labels are spelled differently), two ages of OpenSearch release, the
//! newest release the service publishes, and — on the waiting side — a record holding a
//! bare build label beside one holding a label that names its engine line. The clock-owed wait polls the
//! CONDITION rather than sleeping for a span.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    DEPLOYMENT_STATUS_COMPLETED, DEPLOYMENT_STATUS_ELIGIBLE,
};

use super::domain_lifecycle::{settled_domain, Emulator, PREFIX};
use super::service_software_eligibility::{
    newest_release, CURRENT_RELEASE, LEGACY_RELEASE, OLDER_RELEASE,
};
use super::service_software_update::{seed, with_update_available};

/// `ServiceSoftwareOptions$NewVersion` for a domain with no release to move onto: "the new
/// service software version, if one is available" is the empty version rather than no
/// member at all, so a caller reading it always has a version string to compare.
const NO_NEW_VERSION: &str = "";

/// How the service states, in `ServiceSoftwareOptions$Description`, that the domain being
/// described has no service software update to apply: one fixed sentence, with no variable
/// part.
const NO_UPDATE_AVAILABLE: &str = "There is no software update available for this domain.";

/// And how it states that a release is waiting for the domain, whose only variable part is
/// the release itself.
fn update_available_sentence(release: &str) -> String {
    format!("Service software update {release} is available.")
}

/// The five members every case below reads off a `ServiceSoftwareOptions`: what a
/// descriptor says a client may do about this domain's service software.
///
/// A member a reader left out reads as `None`, so an answer that omits one is a failure
/// rather than a value silently defaulted.
#[derive(Debug, PartialEq, Eq)]
struct Offer {
    update_status: Option<String>,
    update_available: Option<bool>,
    new_version: Option<String>,
    cancellable: Option<bool>,
    description: Option<String>,
}

impl Offer {
    /// What `options` — one reader's `ServiceSoftwareOptions` — reports.
    fn reported(options: &Value) -> Self {
        Self {
            update_status: options["UpdateStatus"].as_str().map(str::to_owned),
            update_available: options["UpdateAvailable"].as_bool(),
            new_version: options["NewVersion"].as_str().map(str::to_owned),
            cancellable: options["Cancellable"].as_bool(),
            description: options["Description"].as_str().map(str::to_owned),
        }
    }

    /// What a domain running the release published for its own line reports: it has nothing
    /// to be moved onto, so there is no update, no version to move to and nothing to cancel.
    fn up_to_date() -> Self {
        Self {
            update_status: Some(DEPLOYMENT_STATUS_COMPLETED.to_owned()),
            update_available: Some(false),
            new_version: Some(NO_NEW_VERSION.to_owned()),
            cancellable: Some(false),
            description: Some(NO_UPDATE_AVAILABLE.to_owned()),
        }
    }

    /// What a domain whose record carries `release` waiting reports: that release is one it
    /// is able to update onto, and nothing is scheduled on it yet to call off.
    fn waiting_on(release: &str) -> Self {
        Self {
            update_status: Some(DEPLOYMENT_STATUS_ELIGIBLE.to_owned()),
            update_available: Some(true),
            new_version: Some(release.to_owned()),
            cancellable: Some(false),
            description: Some(update_available_sentence(release)),
        }
    }
}

/// `CreateDomain` for `name` on `engine_version`, asserting it was accepted, and the
/// `DomainStatus` the create itself answered with.
///
/// The smallest body every release here is created with — a cluster of one node and a
/// volume — so the engine version is the only thing that differs between rows.
async fn created(emulator: &Emulator, name: &str, engine_version: &str, case: &str) -> Value {
    let answer = emulator
        .create(json!({
            "DomainName": name,
            "EngineVersion": engine_version,
            "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
            "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        }))
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected CreateDomain({name:?} on {engine_version:?}) accepted, got {} \
         with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainStatus"].clone()
}

/// The `DomainStatus` `DescribeDomain` reports for `name`.
async fn described(emulator: &Emulator, name: &str, case: &str) -> Value {
    let answer = emulator.describe(name).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected DescribeDomain({name:?}) to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainStatus"].clone()
}

/// The `DomainStatus` `DescribeDomains` — the BATCH read — reports for `name` alone.
async fn batch_described(emulator: &Emulator, name: &str, case: &str) -> Value {
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain-info"),
            Some(json!({ "DomainNames": [name] })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected DescribeDomains({name:?}) to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    let listed = answer.body["DomainStatusList"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected a DomainStatusList, got {:?}",
                answer.body
            )
        });
    assert_eq!(
        listed.len(),
        1,
        "case {case}: expected the one domain asked for, got {listed:?}"
    );
    listed[0].clone()
}

/// The `DomainStatus` `DeleteDomain` answers with for `name` — the teardown read a client
/// uses to confirm what it deleted.
async fn deleted(emulator: &Emulator, name: &str, case: &str) -> Value {
    let answer = emulator.delete(name).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected DeleteDomain({name:?}) to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainStatus"].clone()
}

/// The domain name the row at `index` is created under: `DomainName` is
/// `^[a-z][a-z0-9\-]+$`, 3..28 characters.
fn domain_name(prefix: &str, index: usize) -> String {
    format!("{prefix}-{index}")
}

/// One engine version a domain here is created on, with the case it stands for: both engine
/// lines, two ages of OpenSearch release, and the newest release the service publishes.
fn release_rows() -> Vec<(&'static str, &'static str)> {
    vec![
        ("a current OpenSearch release", CURRENT_RELEASE),
        ("an older OpenSearch release", OLDER_RELEASE),
        ("a legacy Elasticsearch release", LEGACY_RELEASE),
        ("the newest release the service publishes", newest_release()),
    ]
}

/// RULE: a domain the service has just created runs the release published for its own line,
/// so it has no update at all — and EVERY reader of it says so: the create's own answer, the
/// single read, the batch read and the delete that tears it down.
#[tokio::test]
async fn every_reader_of_a_created_domain_reports_the_same_up_to_date_service_software() {
    let emulator = Emulator::new();
    let rows = release_rows();
    let expected = Offer::up_to_date();

    // Every row's domain is created first, so the provisioning the clock owes them runs
    // alongside rather than one row after another.
    let mut answered: Vec<Value> = Vec::new();
    for (index, (case, engine_version)) in rows.iter().enumerate() {
        answered.push(
            created(
                &emulator,
                &domain_name("software-read", index),
                engine_version,
                case,
            )
            .await,
        );
    }

    for (index, (case, engine_version)) in rows.iter().enumerate() {
        let name = domain_name("software-read", index);
        let case = format!("{case} ({engine_version})");
        let create_answer = answered[index]["ServiceSoftwareOptions"].clone();

        settled_domain(&emulator, &name).await;
        let single = described(&emulator, &name, &case).await;
        let batch = batch_described(&emulator, &name, &case).await;
        // The delete is taken last, because it is the one reader that also tears the domain
        // down.
        let torn_down = deleted(&emulator, &name, &case).await;

        for (reader, status) in [
            ("CreateDomain", &create_answer),
            ("DescribeDomain", &single["ServiceSoftwareOptions"]),
            ("DescribeDomains", &batch["ServiceSoftwareOptions"]),
            ("DeleteDomain", &torn_down["ServiceSoftwareOptions"]),
        ] {
            assert_eq!(
                Offer::reported(status),
                expected,
                "case {case} ({reader}): expected a domain with no release to move onto to \
                 report no update at all, got {status:?}"
            );
        }

        // The two reads taken while the domain rested settled report the record whole, not
        // only the members above: one record, two projections of it.
        assert_eq!(
            single["ServiceSoftwareOptions"], batch["ServiceSoftwareOptions"],
            "case {case}: expected the single and the batch read to report one service \
             software record, got {:?} then {:?}",
            single["ServiceSoftwareOptions"], batch["ServiceSoftwareOptions"]
        );
    }
}

/// RULE, on the side where the record DOES carry a release waiting — so the projection is
/// shown to be read from the record rather than written by the reader: every reader of such
/// a domain reports that release, offered and eligible.
///
/// The rows differ along the form of the labels the record holds, which is what a domain
/// provisioned on either engine line carries: a bare build label and a label naming the
/// OpenSearch line in front of its build.
#[tokio::test]
async fn every_reader_reports_the_release_a_domain_has_waiting() {
    let emulator = Emulator::new();
    // (the case, the release the record says the domain runs, the release it has waiting)
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "a bare build label, as a legacy Elasticsearch domain carries",
            "R20250101",
            "R20250601",
        ),
        (
            "a label naming the OpenSearch line in front of its build",
            "OpenSearch_2_11_R20260127",
            "OpenSearch_2_11_R20260526",
        ),
    ];

    for (index, (case, running, waiting)) in rows.iter().enumerate() {
        let name = domain_name("software-waiting", index);
        created(&emulator, &name, CURRENT_RELEASE, case).await;
        settled_domain(&emulator, &name).await;
        seed(&emulator, &name, with_update_available(running, waiting));

        let expected = Offer::waiting_on(waiting);

        // A create of a name the account already holds resolves to that domain and answers
        // its own status, so it is a reader of the record like the other three.
        let create_answer = created(&emulator, &name, CURRENT_RELEASE, case).await;
        let single = described(&emulator, &name, case).await;
        let batch = batch_described(&emulator, &name, case).await;
        let torn_down = deleted(&emulator, &name, case).await;

        for (reader, status) in [
            ("CreateDomain", &create_answer["ServiceSoftwareOptions"]),
            ("DescribeDomain", &single["ServiceSoftwareOptions"]),
            ("DescribeDomains", &batch["ServiceSoftwareOptions"]),
            ("DeleteDomain", &torn_down["ServiceSoftwareOptions"]),
        ] {
            assert_eq!(
                Offer::reported(status),
                expected,
                "case {case} ({reader}): expected the release the record has waiting to be \
                 reported as an available update, got {status:?}"
            );
        }
    }
}
