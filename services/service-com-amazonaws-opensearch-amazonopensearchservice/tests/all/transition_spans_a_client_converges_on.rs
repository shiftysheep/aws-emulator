// SPDX-License-Identifier: CC0-1.0

//! What a client that STARTS work on this control plane and then polls for its outcome
//! spends, driven over the real wire path: a `restJson1` request through the multi-service
//! router into the mounted service, so what is asserted is what a polling client sees.
//!
//! ONE rule, over every transition this control plane owes the clock:
//!
//! > an accepted transition advances itself to its terminal state SERVER-SIDE — no
//! > client-driven step call advances it — and the span it is owed is neither zero nor
//! > longer than the longest window this control plane chooses for work of its own
//! > (`CLUSTER_DEPLOYMENT`), so the call a client takes straight after the one that started
//! > the work still reads the transient status and the state errors keyed on it, while a
//! > client that polls converges on the terminal state.
//!
//! Every span asserted here is read off the record the call that started the work WROTE
//! ([`Emulator::store`], reached the way a handler reaches it): relative to that record's
//! OWN stamped instant where it carries one, and otherwise — a VPC endpoint's record dates
//! only the outcome — relative to the instant read once that call had ANSWERED, which keeps
//! the lower bound the tripwire it exists to be (the window was still open when the call
//! returned) and makes the upper bound stricter than the span itself rather than looser.
//! Every terminal state is reached by polling the CONDITION through the operation a client
//! polls ([`super::domain_lifecycle::poll_until`]) rather than by sleeping for a span.
//!
//! The rows span the lifecycles a client of this service chains: a PACKAGE's content copy,
//! the ASSOCIATION of a
//! package with a domain and the DISSOCIATION that takes it off again, a service-managed VPC
//! ENDPOINT's create and the change to one, and an engine version UPGRADE — each the
//! lifecycle of a different resource, so the rule is asserted across the set rather than on
//! one of them.
//!
//! [`super::waiter_poll_gap_cost`] owns the same two-sided bound for the two transitions a
//! maintenance client waits on (a domain's provisioning and a maintenance run), and
//! [`super::clock_owed_readiness`] owns what each transient and terminal status IS on every
//! reader of it; this suite adds the bound over the rest of the set, and every harness,
//! call path and read it uses comes from the sibling suites rather than from a second copy
//! here.

use std::slice;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    CLUSTER_DEPLOYMENT, DOMAIN_PACKAGE_STATUS_ACTIVE, DOMAIN_PACKAGE_STATUS_ASSOCIATING,
    DOMAIN_PACKAGE_STATUS_DISSOCIATING, PACKAGE_STATUS_AVAILABLE, PACKAGE_TYPE_TXT_DICTIONARY,
    UPGRADE_STATUS_SUCCEEDED, UPGRADE_STEP_UPGRADE, VPC_ENDPOINT_STATUS_ACTIVE,
    VPC_ENDPOINT_STATUS_CREATING, VPC_ENDPOINT_STATUS_UPDATING,
};

use super::compatible_versions::{compatible, entries as version_rows, target_versions};
use super::domain_lifecycle::{create_baseline, poll_until, settled_domain, Emulator};
use super::package_associations::{create_importing_package, member as association_member};
use super::package_dissociation::{associate, dissociate_one, listed_status};
use super::published_package_catalog::{describe as describe_packages, reported as package_rows};
use super::upgrade_history::upgrade;
use super::upgrade_status::status as upgrade_status;
use super::vpc_endpoint_updates::{read_endpoint, update_endpoint};
use super::vpc_endpoints::{create_endpoint, member as endpoint_member, minted, vpc_domain};
use super::waiter_poll_gap_cost::owed_inside_one_poll_gap;

/// The upper bounds every transition below is held to, passed as the list of bounds the
/// shared two-sided assertion takes ([`owed_inside_one_poll_gap`], which states that rule
/// for the two transitions a maintenance client waits on): this suite passes its own bounds
/// to that assertion rather than keeping a second copy of it.
///
/// Two of them, for the two things the bound is about. [`CLIENT_POLL_GAP`] is stated
/// INDEPENDENTLY of the crate, so no change to a window of this control plane can satisfy
/// the upper half of the rule by growing; `crate::state::CLUSTER_DEPLOYMENT` is the longest
/// window this control plane chooses for work of its own — the span a change it applies by
/// deploying the running cluster anew is owed — so no lifecycle below is owed longer than
/// the longest piece of work this service does.
const BOUNDS: [Duration; 2] = [CLIENT_POLL_GAP, CLUSTER_DEPLOYMENT];

/// The gap between two polls of a client waiting on one of these lifecycles.
///
/// The recorded clients sample a package's copy and a domain-package association every 10 s
/// and a VPC endpoint every 15 s, so one such gap is the most a transition of them may be
/// owed if the client is to read the settled value on the next poll it issues rather than
/// spending one of its own intervals. A client polling the steps of an engine upgrade
/// samples far more tightly than that and converges inside the run itself, which is what the
/// second bound beside this one is for. Stated here rather than taken from the crate, so
/// raising one of this service's own windows past a client's pace fails this suite.
const CLIENT_POLL_GAP: Duration = Duration::from_secs(10);

/// The subnet every endpoint below is created in — the one
/// [`super::vpc_endpoints::vpc_domain`] places the domain itself in, because an endpoint of
/// a domain lives in that domain's own VPC.
const SUBNET: &str = "subnet-0123456789abcdef0";

/// The security group the change to the endpoint adds, so the update has something to apply.
const ADDED_GROUP: &str = "sg-0123456789abcdef1";

/// RULE, one half: the span a transition was owed is one a polling client converges on —
/// never zero, so the transient status is observable to the call taken next, and no longer
/// than the gap between two polls of a client waiting on it or the longest window this
/// control plane chooses, whichever is tighter ([`BOUNDS`]). Stated through the sibling
/// suite's shared assertion ([`owed_inside_one_poll_gap`]).
fn converging_span(case: &str, span: Duration) {
    owed_inside_one_poll_gap(case, span, &BOUNDS);
}

/// The span between two instants a record carries, with the case named where the record
/// dates the outcome BEFORE the work started — which is no span a client can wait out.
fn span_between(case: &str, started: SystemTime, due: SystemTime) -> Duration {
    due.duration_since(started).unwrap_or_else(|_| {
        panic!("case {case}: expected the outcome to fall due after the work started")
    })
}

/// The span the create of `package_id` owed its content copy, off the stored record.
fn package_copy_span(emulator: &Emulator, package_id: &str, case: &str) -> Duration {
    let store = emulator.store();
    let guard = store.lock();
    let package = guard
        .packages
        .get(package_id)
        .unwrap_or_else(|| panic!("case {case}: expected the store to hold package {package_id}"));
    let owed = package
        .owed
        .as_ref()
        .unwrap_or_else(|| panic!("case {case}: expected the create to owe the content copy"));
    span_between(case, package.created_at, owed.due)
}

/// The span the association of `package_id` with `domain` was owed, off the stored record:
/// the move to its terminal status, or — once a dissociation has asked for one — the
/// removal, whichever the record is waiting on.
fn association_span(
    emulator: &Emulator,
    domain: &str,
    package_id: &str,
    case: &str,
    removal: bool,
) -> Duration {
    let store = emulator.store();
    let guard = store.lock();
    let held = guard
        .domains
        .get(domain)
        .and_then(|held| held.package_associations.get(package_id))
        .unwrap_or_else(|| {
            panic!("case {case}: expected {domain} to hold an association with {package_id}")
        });
    let due = if removal {
        held.removal_due
            .unwrap_or_else(|| panic!("case {case}: expected the call to owe the removal"))
    } else {
        held.owed
            .as_ref()
            .unwrap_or_else(|| panic!("case {case}: expected the call to owe the status move"))
            .due
    };
    span_between(case, held.last_updated, due)
}

/// The span the upgrade the newest run of `domain` performs was owed, off that record.
fn upgrade_run_span(emulator: &Emulator, domain: &str, case: &str) -> Duration {
    let store = emulator.store();
    let guard = store.lock();
    let run = guard
        .domains
        .get(domain)
        .and_then(|held| held.upgrades.back())
        .unwrap_or_else(|| panic!("case {case}: expected {domain} to hold an upgrade run"));
    span_between(case, run.started_at, run.completes_at)
}

/// The span the newest change to `endpoint_id` was owed, measured from `answered_at` — the
/// instant the caller read once the call that started it had ANSWERED.
///
/// `VpcEndpointRecord` dates the OUTCOME and keeps no instant of its own for the call that
/// started the change, so this is the one row whose span is not measured from a stamp on the
/// record. Measuring it from an instant AFTER the call makes the span reported here no longer
/// than the one the handler wrote, so the upper bound is stricter rather than looser, while
/// the lower bound stays the tripwire it exists to be: it holds only if the window was still
/// open once the call had answered.
fn endpoint_owed_span(
    emulator: &Emulator,
    endpoint_id: &str,
    case: &str,
    answered_at: SystemTime,
) -> Duration {
    let store = emulator.store();
    let guard = store.lock();
    let endpoint = guard.vpc_endpoints.get(endpoint_id).unwrap_or_else(|| {
        panic!("case {case}: expected the store to hold endpoint {endpoint_id}")
    });
    let owed = endpoint
        .owed
        .as_ref()
        .unwrap_or_else(|| panic!("case {case}: expected the call to owe the endpoint a status"));
    span_between(case, answered_at, owed.due)
}

/// The `PackageStatus` `DescribePackages` reports for `package_id`.
async fn package_status(emulator: &Emulator, package_id: &str, case: &str) -> Option<String> {
    let answer = describe_packages(
        emulator,
        json!({ "Filters": [{ "Name": "PackageID", "Value": [package_id] }] }),
    )
    .await;
    package_rows(&answer, case)
        .first()
        .and_then(|details| details["PackageStatus"].as_str())
        .map(str::to_string)
}

/// RULE over the package plane: the content copy a create starts, the association an
/// `AssociatePackages` starts and the removal a `DissociatePackages` starts are each owed a
/// span a polling client converges on, and each reaches its terminal state with nothing but
/// the client's own reads in between.
#[tokio::test]
async fn each_package_transition_is_owed_a_span_a_polling_client_converges_on() {
    let emulator = Emulator::new();
    let domain = "converging-packages";
    create_baseline(&emulator, domain).await;
    settled_domain(&emulator, domain).await;

    // === a package's content copy ===
    let case = "a package's content copy";
    let package_id =
        create_importing_package(&emulator, "converging-dictionary", PACKAGE_TYPE_TXT_DICTIONARY)
            .await;
    converging_span(case, package_copy_span(&emulator, &package_id, case));
    poll_until(case, || async {
        package_status(&emulator, &package_id, case).await.as_deref()
            == Some(PACKAGE_STATUS_AVAILABLE)
    })
    .await;

    // === the association of that package with the domain ===
    let case = "a package association";
    let answer = associate(&emulator, domain, slice::from_ref(&package_id)).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected AssociatePackages to be accepted, got {} with {:?}",
        answer.status, answer.body
    );
    let answered = association_member(
        &answer.body["DomainPackageDetailsList"][0],
        "DomainPackageStatus",
        case,
    );
    assert_eq!(
        answered, DOMAIN_PACKAGE_STATUS_ASSOCIATING,
        "case {case}: expected the call to answer the transient status, got {answered:?}"
    );
    converging_span(
        case,
        association_span(&emulator, domain, &package_id, case, false),
    );
    poll_until(case, || async {
        listed_status(&emulator, domain, &package_id, case).await.as_deref()
            == Some(DOMAIN_PACKAGE_STATUS_ACTIVE)
    })
    .await;

    // === the removal a dissociation asks for ===
    let case = "a package dissociation";
    let answer = dissociate_one(&emulator, domain, &package_id).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected DissociatePackage to be accepted, got {} with {:?}",
        answer.status, answer.body
    );
    let answered = association_member(&answer.body["DomainPackageDetails"], "DomainPackageStatus", case);
    assert_eq!(
        answered, DOMAIN_PACKAGE_STATUS_DISSOCIATING,
        "case {case}: expected the call to answer the transient status, got {answered:?}"
    );
    converging_span(
        case,
        association_span(&emulator, domain, &package_id, case, true),
    );
    poll_until(case, || async {
        listed_status(&emulator, domain, &package_id, case).await.is_none()
    })
    .await;
}

/// RULE over the VPC-endpoint plane: the create of a service-managed endpoint and a change
/// to one are owed the same span a polling client converges on, and the endpoint reaches
/// `ACTIVE` with nothing but the client's own reads in between — carrying what the change
/// asked for.
#[tokio::test]
async fn each_vpc_endpoint_transition_is_owed_a_span_a_polling_client_converges_on() {
    let emulator = Emulator::new();
    let arn = vpc_domain(&emulator, "converging-endpoint").await;

    let case = "a VPC endpoint create";
    let answer = create_endpoint(
        &emulator,
        json!({ "DomainArn": arn, "VpcOptions": { "SubnetIds": [SUBNET] } }),
    )
    .await;
    let answered_at = SystemTime::now();
    let created = minted(&answer, case);
    let endpoint_id = endpoint_member(&created, "VpcEndpointId", case);
    let answered = endpoint_member(&created, "Status", case);
    assert_eq!(
        answered, VPC_ENDPOINT_STATUS_CREATING,
        "case {case}: expected the create to answer the transient status, got {answered:?}"
    );
    converging_span(
        case,
        endpoint_owed_span(&emulator, &endpoint_id, case, answered_at),
    );
    poll_until(case, || async {
        read_endpoint(&emulator, &endpoint_id).await["Status"].as_str()
            == Some(VPC_ENDPOINT_STATUS_ACTIVE)
    })
    .await;

    let case = "a VPC endpoint change";
    let answer = update_endpoint(
        &emulator,
        &endpoint_id,
        &json!({ "SubnetIds": [SUBNET], "SecurityGroupIds": [ADDED_GROUP] }),
    )
    .await;
    let answered_at = SystemTime::now();
    assert_eq!(
        answer.status, 200,
        "case {case}: expected UpdateVpcEndpoint to be accepted, got {} with {:?}",
        answer.status, answer.body
    );
    let answered = endpoint_member(&answer.body["VpcEndpoint"], "Status", case);
    assert_eq!(
        answered, VPC_ENDPOINT_STATUS_UPDATING,
        "case {case}: expected the change to answer the transient status, got {answered:?}"
    );
    converging_span(
        case,
        endpoint_owed_span(&emulator, &endpoint_id, case, answered_at),
    );
    poll_until(case, || async {
        read_endpoint(&emulator, &endpoint_id).await["Status"].as_str()
            == Some(VPC_ENDPOINT_STATUS_ACTIVE)
    })
    .await;

    // The endpoint the wait converged on carries what the change asked for: the terminal
    // status is of the applied change rather than of a change that was dropped.
    let settled = read_endpoint(&emulator, &endpoint_id).await;
    let groups: Vec<&str> = settled["VpcOptions"]["SecurityGroupIds"]
        .as_array()
        .map(|groups| groups.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert!(
        groups.contains(&ADDED_GROUP),
        "case {case}: expected the settled endpoint to carry the group the change added, got \
         {settled:?}"
    );
}

/// RULE over the engine-version plane: the run an `UpgradeDomain` starts is owed a span a
/// polling client converges on, and `GetUpgradeStatus` ALONE reaches the terminal step of
/// the run — the domain then reporting the release it was upgraded onto.
#[tokio::test]
async fn an_engine_version_upgrade_is_owed_a_span_a_polling_client_converges_on() {
    let emulator = Emulator::new();
    let domain = "converging-upgrade";
    create_baseline(&emulator, domain).await;
    settled_domain(&emulator, domain).await;

    // The target comes from the table the service PUBLISHES for this domain, which is where
    // a client takes one from, so the case cannot name a release the service does not offer.
    let case = "an engine version upgrade";
    let published = compatible(&emulator, Some(domain)).await;
    let offered = version_rows(&published, case)
        .first()
        .map(|row| target_versions(row, case))
        .unwrap_or_default();
    let target = offered
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: expected the published table to offer a target"));

    let answer = upgrade(&emulator, domain, &target, false).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected UpgradeDomain to be accepted, got {} with {:?}",
        answer.status, answer.body
    );
    converging_span(case, upgrade_run_span(&emulator, domain, case));

    poll_until(case, || async {
        let read = upgrade_status(&emulator, domain).await;
        read.body["UpgradeStep"].as_str() == Some(UPGRADE_STEP_UPGRADE)
            && read.body["StepStatus"].as_str() == Some(UPGRADE_STATUS_SUCCEEDED)
    })
    .await;

    poll_until(case, || async {
        emulator.describe(domain).await.body["DomainStatus"]["EngineVersion"].as_str()
            == Some(target.as_str())
    })
    .await;
}
