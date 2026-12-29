// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the scheduled-action listing of a domain that has no scheduled
//! change at all.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness and the readiness wait come from [`super::domain_lifecycle`], the
//! listing call and its acceptance check from [`super::scheduled_actions`], the releases the
//! rows are created on from [`super::service_software_eligibility`] and the rollback wrapper
//! from [`super::service_software_rollback`]; this suite adds no second copy of the path or
//! the wire call.
//!
//! The rule under test: `ListScheduledActions` "retrieves a list of configuration changes
//! that are scheduled for a domain"
//! (`smithy_query(query="operation",operation="ListScheduledActions")`), so the listing is
//! a PROJECTION of the changes the named domain really carries — the Auto-Tune changes
//! stored on it and the service software update its own record is moving — and a domain
//! carrying none of them lists nothing, whatever reason it has none for. A domain the
//! service has just created is one such domain: it runs the build published for its own
//! line, so it has no release to be moved onto and therefore no service software change to
//! report, and `ServiceSoftwareOptions` on the same domain says exactly that — the listing
//! and the descriptor are ONE answer about the work a domain has.
//!
//! The rows span what the rule generalises over: both engine lines (whose release labels
//! differ), two ages of OpenSearch release, the newest release the service publishes, the
//! two ways to ask for no page bound and the published bound itself, a second read of the
//! same listing, and a call that leaves the record alone (a declined rollback). The
//! contrast case stores one real change on a sibling domain and reads it back, so an empty
//! answer is shown to follow from the records rather than from a constant. The other side
//! of the rule — the listing of a domain whose record IS moving a service software update
//! — is [`super::service_software_scheduled_action`]'s, and the paging and refusal surface
//! is [`super::scheduled_actions`]'.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::ops::types::{
    ACTION_SEVERITY_VALUES, ACTION_STATUS_VALUES, ACTION_TYPE_VALUES, SCHEDULED_BY_VALUES,
};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::ScheduledChange;

use super::domain_lifecycle::{create_baseline, settled_domain, string_member, Emulator};
use super::scheduled_actions::{actions, list};
use super::service_software_eligibility::{
    newest_release, CURRENT_RELEASE, LEGACY_RELEASE, OLDER_RELEASE,
};
use super::service_software_rollback::rollback;

/// `DeploymentStatus`' value for a domain settled on the release it runs, and the
/// `ServiceSoftwareOptions$NewVersion` such a domain reports: "the new service software
/// version, if one is available" is the empty version rather than no member at all.
const COMPLETED: &str = "COMPLETED";
const NO_NEW_VERSION: &str = "";

/// How the service states, in `ServiceSoftwareOptions$Description`, that the domain being
/// described has no service software update to apply.
const NO_UPDATE_AVAILABLE: &str = "There is no software update available for this domain.";

/// One engine version a domain here is created on, with the case it stands for.
///
/// The releases themselves — a current OpenSearch one, an older one, the legacy Elasticsearch
/// line and the newest release the published catalogue carries — are
/// [`super::service_software_eligibility`]'s, so the crate names them once.
fn release_rows() -> Vec<(&'static str, &'static str)> {
    vec![
        ("a current OpenSearch release", CURRENT_RELEASE),
        ("an older OpenSearch release", OLDER_RELEASE),
        ("a legacy Elasticsearch release", LEGACY_RELEASE),
        ("the newest release the service publishes", newest_release()),
    ]
}

/// The four ways a request asks for a page of the listing that must all answer the empty
/// set: no bound at all, `@default(0)`'s own value for one, the smallest bound and the
/// published maximum (`MaxResults` is `@range(max: 100)`).
const PAGE_QUERIES: [&str; 4] = ["", "maxResults=0", "maxResults=1", "maxResults=100"];

/// The domain name the row at `index` is created under: `DomainName` is
/// `^[a-z][a-z0-9\-]+$`, 3..28 characters.
fn domain_name(index: usize) -> String {
    format!("settled-sched-{index}")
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
async fn reported_software(emulator: &Emulator, name: &str, case: &str) -> Value {
    let answer = emulator.describe(name).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected DescribeDomain({name:?}) to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainStatus"]["ServiceSoftwareOptions"].clone()
}

/// Assert that `name` lists no scheduled change, however the page is asked for, and that
/// no page carries a token to resume from.
async fn lists_nothing(emulator: &Emulator, name: &str, case: &str) {
    for query in PAGE_QUERIES {
        let case = format!("{case} ({query:?})");
        let answer = list(emulator, name, query).await;
        let page = actions(&answer, &case);
        assert!(
            page.is_empty(),
            "case {case}: expected no scheduled change on a domain that has none, got {page:?}"
        );
        assert!(
            answer.body["NextToken"].is_null(),
            "case {case}: expected no NextToken beside an empty listing, got {:?}",
            answer.body["NextToken"]
        );
    }
}

/// RULE: the listing projects the changes a domain really carries, so a domain the service
/// has just created and settled — which runs the build published for its own line and has
/// therefore no release to be moved onto — lists nothing, on every engine line and for
/// every page size, and its own `ServiceSoftwareOptions` says the same about it.
#[tokio::test]
async fn a_settled_domain_with_no_change_of_its_own_lists_nothing() {
    let emulator = Emulator::new();
    let rows = release_rows();

    // Every row's domain is created first, so the provisioning the clock owes them runs
    // alongside rather than one row after another.
    for (index, (case, engine_version)) in rows.iter().enumerate() {
        create_on(&emulator, &domain_name(index), engine_version, case).await;
    }

    for (index, (case, engine_version)) in rows.iter().enumerate() {
        let name = domain_name(index);
        let case = format!("{case} ({engine_version})");
        settled_domain(&emulator, &name).await;

        // Nothing has been scheduled on it and nothing is being deployed onto it, so the
        // descriptor and the listing are one answer: no update, hence no action.
        let options = reported_software(&emulator, &name, &case).await;
        assert_eq!(
            (
                options["UpdateStatus"].as_str(),
                options["UpdateAvailable"].as_bool(),
                options["NewVersion"].as_str(),
                options["Cancellable"].as_bool(),
                string_member(&options, "Description", &case).as_str(),
            ),
            (
                Some(COMPLETED),
                Some(false),
                Some(NO_NEW_VERSION),
                Some(false),
                NO_UPDATE_AVAILABLE,
            ),
            "case {case}: expected a settled service software record on a created domain, got \
             {options:?}"
        );
        lists_nothing(&emulator, &name, &case).await;

        // A listing is a report: a second one answers exactly the same, so reading an
        // empty listing scheduled nothing.
        let again = reported_software(&emulator, &name, &case).await;
        assert_eq!(
            again, options,
            "case {case}: a read must leave the service software record as it was: {options:?} \
             then {again:?}"
        );
        lists_nothing(&emulator, &name, &format!("{case}, read twice")).await;
    }
}

/// RULE, shown to be a projection rather than a constant: a change stored on one domain is
/// listed as its own record while a sibling domain of the same account that carries none
/// lists nothing, and taking that record away empties the listing again.
///
/// The delta from [`super::scheduled_actions`]' empty-listing case is that NEITHER domain
/// here has its service software settled by hand: both are read exactly as `CreateDomain`
/// left them, so what is asserted is the record a created domain really carries.
#[tokio::test]
async fn the_empty_listing_follows_the_records_a_domain_holds() {
    let emulator = Emulator::new();
    let loaded = "settled-sched-loaded";
    let empty = "settled-sched-empty";
    create_baseline(&emulator, loaded).await;
    create_baseline(&emulator, empty).await;
    settled_domain(&emulator, loaded).await;
    settled_domain(&emulator, empty).await;

    // The one change this case is about, scheduled an hour out. Its values are the
    // model's own enums, as generated into `ops::types`: a record naming a value outside
    // one would assert nothing about this service's wire surface.
    let action_type = "JVM_HEAP_SIZE_TUNING";
    let severity = "MEDIUM";
    let status = "PENDING_UPDATE";
    let scheduled_by = "CUSTOMER";
    let description = "Auto-Tune change to the JVM heap size";
    assert!(
        ACTION_TYPE_VALUES.contains(&action_type)
            && ACTION_SEVERITY_VALUES.contains(&severity)
            && ACTION_STATUS_VALUES.contains(&status)
            && SCHEDULED_BY_VALUES.contains(&scheduled_by),
        "the values stored below must be the ones the model admits"
    );
    let seconds_ahead = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the test clock is after the epoch")
        .as_secs()
        + 3_600;
    let at = UNIX_EPOCH + Duration::from_secs(seconds_ahead);
    // The instant as the wire carries it: `ScheduledAction$ScheduledTime` is a `Long` of epoch
    // MILLISECONDS, computed here rather than read back off the emulator, so the unit is
    // asserted and not just the value.
    let scheduled_millis =
        i64::try_from(seconds_ahead * 1_000).expect("an instant of this era fits a Long");
    {
        let store = emulator.store();
        let mut guard = store.lock();
        let domain = guard
            .domains
            .get_mut(loaded)
            .expect("the domain must have been created");
        domain.scheduled_actions.insert(
            "heap-tuning".to_string(),
            ScheduledChange {
                id: "heap-tuning".to_string(),
                action_type: action_type.to_string(),
                severity: severity.to_string(),
                scheduled_at: at,
                description: Some(description.to_string()),
                scheduled_by: scheduled_by.to_string(),
                status: status.to_string(),
                mandatory: false,
                cancellable: true,
            },
        );
    }

    let case = "one stored change";
    let page = actions(&list(&emulator, loaded, "").await, case);
    assert_eq!(
        page.len(),
        1,
        "case {case}: expected the stored change to be the whole listing, got {page:?}"
    );
    // The WHOLE projection of the stored record, not a few of its members: a listing reports
    // the record as it stands, down to the instant it is scheduled for in epoch milliseconds.
    assert_eq!(
        (
            page[0]["Id"].as_str(),
            page[0]["Type"].as_str(),
            page[0]["Severity"].as_str(),
            page[0]["Status"].as_str(),
            page[0]["ScheduledBy"].as_str(),
            page[0]["Description"].as_str(),
            page[0]["Mandatory"].as_bool(),
            page[0]["Cancellable"].as_bool(),
            page[0]["ScheduledTime"].as_i64(),
        ),
        (
            Some("heap-tuning"),
            Some(action_type),
            Some(severity),
            Some(status),
            Some(scheduled_by),
            Some(description),
            Some(false),
            Some(true),
            Some(scheduled_millis),
        ),
        "case {case}: expected the stored record's own values, got {:?}",
        page[0]
    );
    lists_nothing(&emulator, empty, "a sibling domain holding no change").await;

    // Taking the record away leaves that domain with nothing to list either: the listing
    // follows the records, in both directions.
    {
        let store = emulator.store();
        let mut guard = store.lock();
        let domain = guard
            .domains
            .get_mut(loaded)
            .expect("the domain must have been created");
        domain.scheduled_actions.remove("heap-tuning");
    }
    lists_nothing(&emulator, loaded, "the change taken off the domain").await;
}

/// RULE, through a call that changes nothing: a rollback a settled domain has no landed
/// deployment to return to is declined, deploys nothing, and so leaves that domain with
/// nothing scheduled — the listing before the call and the listing after it are the same
/// empty answer.
#[tokio::test]
async fn a_declined_rollback_leaves_a_settled_domain_with_nothing_scheduled() {
    let emulator = Emulator::new();
    let case = "a declined rollback";
    let name = "settled-sched-rolled";
    create_baseline(&emulator, name).await;
    settled_domain(&emulator, name).await;
    lists_nothing(&emulator, name, &format!("{case}, before")).await;
    let before = reported_software(&emulator, name, case).await;

    let declined = rollback(&emulator, name).await;
    assert_eq!(
        declined.status, 200,
        "case {case}: a decline is answered, not refused: got {} with {:?}",
        declined.status, declined.body
    );
    assert_eq!(
        declined.body["RollbackServiceSoftwareOptions"]["RollbackAvailable"].as_bool(),
        Some(false),
        "case {case}: expected the decline on a domain with no release to return to, got {:?}",
        declined.body
    );

    lists_nothing(&emulator, name, &format!("{case}, after")).await;
    let after = reported_software(&emulator, name, case).await;
    assert_eq!(
        after, before,
        "case {case}: a declined rollback must leave the service software record alone: \
         {before:?} then {after:?}"
    );
}
