// SPDX-License-Identifier: CC0-1.0

//! The tier a `CreateHostedZone` NAMES is the tier the new zone holds, and the tier a zone
//! holds is the only thing that decides whether its change history may be read.
//!
//! `HostedZoneConfig$HostedZoneTier`: "The tier of the hosted zone. The tier controls which
//! features you get and which optional features you can turn on … `ADVANCED` is a tier that
//! includes Change History … If you don't specify a tier when you create a hosted zone, Route
//! 53 uses `STANDARD`. Route 53 always returns this value." `ChangeHistoryFeature$Status`:
//! "Route 53 turns Change History on or off when the hosted zone moves to or from a tier that
//! includes it." So a create that names the richer tier creates the zone in it, the zone
//! reports the feature on with the instant its history can be read from, and every read of
//! that history — `ListHostedZoneChangeBatches`, `GetHostedZoneChangeBatch` and
//! `ListResourceRecordSetChanges` — is SERVED, while the same reads of a zone in a tier that
//! does not include the feature are the modelled `FeatureNotEnabled` (HTTP 403).
//!
//! The sibling suites reach the richer tier through `UpdateHostedZoneTier` and pin what each
//! read reports; this one pins the chain from the CREATE on, because the create is where the
//! tier is first decided: one create naming one tier is ONE row of that class, so the table
//! below spans the three ways a create can name a tier (not at all, the default one, the
//! richer one) and drives each of the four reads of every row's zone — the zone's own read
//! and the three history reads — over a history holding both kinds of batch a zone can have
//! (the one its create submitted, and the one a record-set change submitted).
//!
//! Beside it, on a zone created in the tier that includes the feature, each read judges its
//! OWN input rather than answering the feature gate: a change id the retained history does
//! not hold is `NoSuchChange` (HTTP 404), a `RecordName` the domain-name format does not
//! admit is `InvalidInput` (HTTP 400) naming the member and the value, and a well-formed
//! filter nothing matches is an EMPTY page rather than a refusal. (The format class itself is
//! spanned by `change_listing_input_refusals`; the rows here are the ordering: the gate of a
//! zone that HAS the feature never speaks for the request's own faults.)
//!
//! Every test drives the service through the real router, using the SAME harness the sibling
//! hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a Route 53
//! client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::change_history::{
    CHANGE_HISTORY_DISABLED, CHANGE_HISTORY_ENABLED, OPERATION_CHANGE_RESOURCE_RECORD_SETS,
    OPERATION_CREATE_HOSTED_ZONE,
};
use service_com_amazonaws_route53_awsdnsv20130401::state::{
    HOSTED_ZONE_TIER_ADVANCED, HOSTED_ZONE_TIER_STANDARD,
};

use crate::hosted_zone_change_history::{get_batch, list_batches, list_changes, submit_change};
use crate::hosted_zone_records::{call, create_zone_body, router, Reply};
use crate::vpc_associations::{bare_zone_id, get_zone};

/// The comment the record-set batch of every row below is submitted with, which the batch
/// listing must report back for it.
const BATCH_COMMENT: &str = "the batch a record-set change submitted";

/// The whole sentence a read naming a change the zone's retained history does not hold is
/// refused with.
///
/// Written out here rather than taken from the service's own constant, so this suite pins the
/// WORDING instead of agreeing with whatever the service formats.
const NOT_RETAINED: &str =
    "The specified change is not in this hosted zone's retained change history.";

/// One create of the table: how it names a tier, and the tier the zone must then hold.
struct CreateRow {
    case: &'static str,
    apex: &'static str,
    /// The tier the create names, or `None` for a create that names none.
    named_tier: Option<&'static str>,
    /// The tier every projection of the zone must report — the one the create named, and the
    /// default one for a create that named none.
    reported_tier: &'static str,
}

/// The three ways a create can name a tier.
fn create_rows() -> [CreateRow; 3] {
    [
        CreateRow {
            case: "a create that names no tier",
            apex: "tier-at-create-default.example.com",
            named_tier: None,
            reported_tier: HOSTED_ZONE_TIER_STANDARD,
        },
        CreateRow {
            case: "a create that names the default tier",
            apex: "tier-at-create-standard.example.net",
            named_tier: Some(HOSTED_ZONE_TIER_STANDARD),
            reported_tier: HOSTED_ZONE_TIER_STANDARD,
        },
        CreateRow {
            case: "a create that names the tier including Change History",
            apex: "tier-at-create-advanced.example.org",
            named_tier: Some(HOSTED_ZONE_TIER_ADVANCED),
            reported_tier: HOSTED_ZONE_TIER_ADVANCED,
        },
    ]
}

impl CreateRow {
    /// The `HostedZoneConfig` this row's create carries.
    fn config(&self) -> String {
        match self.named_tier {
            None => String::new(),
            Some(tier) => format!(
                "<HostedZoneConfig><HostedZoneTier>{tier}</HostedZoneTier></HostedZoneConfig>"
            ),
        }
    }

    /// Whether the zone this row creates may have its change history read.
    fn history_readable(&self) -> bool {
        self.reported_tier == HOSTED_ZONE_TIER_ADVANCED
    }

    /// The Change History status every projection of this row's zone must report.
    fn change_history_status(&self) -> &'static str {
        if self.history_readable() {
            CHANGE_HISTORY_ENABLED
        } else {
            CHANGE_HISTORY_DISABLED
        }
    }
}

/// Create one row's zone and answer `(the bare zone id, the change id of the batch the create
/// itself submitted)`.
async fn create_zone(
    router: &MultiServiceRouter,
    row: &CreateRow,
    reference: &str,
) -> (String, String) {
    let created = call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(row.apex, reference, &row.config()),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
        row.case, created.status, created.body
    );
    assert_projection(row, "CreateHostedZone", &created);
    let change_id = created
        .first("ChangeInfo/Id")
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the create answers with the change it submitted; body {}",
                row.case, created.body
            )
        })
        .trim_start_matches("/change/")
        .to_string();
    (bare_zone_id(&created), change_id)
}

/// Assert one projection of one row's zone reports the tier the create named and the state of
/// the feature that tier decides.
fn assert_projection(row: &CreateRow, reader: &str, reply: &Reply) {
    let case = format!("{} projected by {reader}", row.case);
    let tier = reply.first("Config/HostedZoneTier");
    assert_eq!(
        tier,
        Some(row.reported_tier),
        "case {case:?}: expected Config/HostedZoneTier {:?}, got {tier:?} with body {}",
        row.reported_tier,
        reply.body
    );
    let status = reply.first("ChangeHistory/Status");
    assert_eq!(
        status,
        Some(row.change_history_status()),
        "case {case:?}: expected the Change History status {:?}, got {status:?} with body {}",
        row.change_history_status(),
        reply.body
    );
    let retention = reply.first("ChangeHistory/RetentionStartsAt");
    assert_eq!(
        retention.is_some(),
        row.history_readable(),
        "case {case:?}: the instant the history can be read from is reported exactly where the \
         feature is on, got {retention:?} with body {}",
        reply.body
    );
}

/// Assert `reply` is the refusal a change-history read of a zone whose tier does not include
/// the feature earns.
fn assert_feature_gate(case: &str, reply: &Reply) {
    assert_eq!(
        (reply.status, reply.error_code()),
        (403, "FeatureNotEnabled"),
        "case {case:?}: a history read of a zone whose tier does not include the feature is \
         refused; body {}",
        reply.body
    );
    let message = reply.first("Error/Message").unwrap_or_default();
    assert!(
        message.contains("Change History"),
        "case {case:?}: the refusal names the feature that is not turned on, got {message:?}"
    );
}

#[tokio::test]
async fn the_tier_a_create_names_decides_whether_the_zones_change_history_can_be_read() {
    // The rule: the tier the CREATE names is the tier the zone holds, and that tier decides
    // whether each of the three change-history reads is served — asserted over the three ways
    // a create can name a tier, with the zone's own read in between, because the tier is the
    // zone's own state rather than each reader's default.
    let router = router();
    for (index, row) in create_rows().iter().enumerate() {
        let (zone, create_batch) =
            create_zone(&router, row, &format!("tier-at-create-{index}")).await;

        // The zone reports the same tier when it is read back: the create's answer is not a
        // one-off rendering.
        assert_projection(row, "GetHostedZone", &get_zone(&router, &zone).await);

        // One record-set change, so the zone's history holds both kinds of batch: the one its
        // own create submitted and the one a change submitted. A change is accepted whatever
        // the zone's tier is — it is the READ of the history that the tier decides.
        let record_batch = submit_change(
            &router,
            &zone,
            "CREATE",
            &format!("a.{}", row.apex),
            "A",
            "192.0.2.10",
            Some(BATCH_COMMENT),
        )
        .await;

        let batches = list_batches(&router, &zone, "").await;
        let batch_read = get_batch(&router, &zone, &record_batch).await;
        let changes = list_changes(&router, &zone, "").await;

        if !row.history_readable() {
            for (read, reply) in [
                ("ListHostedZoneChangeBatches", &batches),
                ("GetHostedZoneChangeBatch", &batch_read),
                ("ListResourceRecordSetChanges", &changes),
            ] {
                assert_feature_gate(&format!("{}, read by {read}", row.case), reply);
            }
            continue;
        }

        // A zone created in the tier that includes the feature retains its history from the
        // create on, so BOTH batches are in it: the listing reports them newest first —
        // "DESCENDING – Newest first. This is the default"
        // (`ListHostedZoneChangeBatchesRequest$SortOrder`) — and in submission order for a
        // request that asks for it.
        assert_eq!(
            batches.status, 200,
            "case {:?}: expected 200 from ListHostedZoneChangeBatches, got {} with body {}",
            row.case, batches.status, batches.body
        );
        assert_eq!(
            batches.all("ChangeBatchSummary/ChangeId"),
            vec![record_batch.as_str(), create_batch.as_str()],
            "case {:?}: the readable history begins at the create, so it holds both batches, \
             newest first; body {}",
            row.case,
            batches.body
        );
        let oldest_first = list_batches(&router, &zone, "sortorder=ASCENDING").await;
        assert_eq!(
            oldest_first.all("ChangeBatchSummary/ChangeId"),
            vec![create_batch.as_str(), record_batch.as_str()],
            "case {:?}: the submission order reports the create's batch first; body {}",
            row.case,
            oldest_first.body
        );
        assert_eq!(
            oldest_first.all("ChangeBatchSummary/Operation"),
            vec![
                OPERATION_CREATE_HOSTED_ZONE,
                OPERATION_CHANGE_RESOURCE_RECORD_SETS
            ],
            "case {:?}: every batch reports the operation that submitted it; body {}",
            row.case,
            oldest_first.body
        );
        // "For CreateHostedZone, the value is 0" (`ChangeBatchSummary$ChangeCount`), and the
        // batch of a one-change request counts that one change.
        assert_eq!(
            oldest_first.all("ChangeBatchSummary/ChangeCount"),
            vec!["0", "1"],
            "case {:?}: every batch reports how many record-set changes it carried; body {}",
            row.case,
            oldest_first.body
        );
        assert_eq!(
            batches.all("ChangeBatchSummary/Comment"),
            vec![BATCH_COMMENT],
            "case {:?}: a batch reports the comment it was submitted with; body {}",
            row.case,
            batches.body
        );

        assert_eq!(
            batch_read.status, 200,
            "case {:?}: expected 200 from GetHostedZoneChangeBatch, got {} with body {}",
            row.case, batch_read.status, batch_read.body
        );
        assert_eq!(
            (
                batch_read.first("ChangeBatchSummary/ChangeId"),
                batch_read.all("Change/Action")
            ),
            (Some(record_batch.as_str()), vec!["CREATE"]),
            "case {:?}: the batch read reports the batch asked for and what it carried; body {}",
            row.case,
            batch_read.body
        );
        // The batch the create submitted changed no record set, and is read back by its own id.
        let created_batch_read = get_batch(&router, &zone, &create_batch).await;
        assert_eq!(
            (
                created_batch_read.status,
                created_batch_read.first("ChangeBatchSummary/Operation"),
                created_batch_read.all("Change/Action")
            ),
            (200, Some(OPERATION_CREATE_HOSTED_ZONE), Vec::new()),
            "case {:?}: the create's own batch is in the history and carries no record-set \
             change; body {}",
            row.case,
            created_batch_read.body
        );

        assert_eq!(
            changes.status, 200,
            "case {:?}: expected 200 from ListResourceRecordSetChanges, got {} with body {}",
            row.case, changes.status, changes.body
        );
        assert_eq!(
            (
                changes.all("ResourceRecordSetChange/ChangeId"),
                changes.all("ResourceRecordSetChange/Action"),
                changes.first("ResourceRecordSet/Name")
            ),
            (
                vec![record_batch.as_str()],
                vec!["CREATE"],
                Some(format!("a.{}.", row.apex).as_str())
            ),
            "case {:?}: the record-set change the batch carried is reported change by change; \
             body {}",
            row.case,
            changes.body
        );
    }
}

/// A `RecordName` the documented domain-name format does not admit: the case and the name,
/// which reaches the service as it is written here.
///
/// The rows break the two length rules of that format — "the maximum length of each label is
/// 63 characters" — in the leftmost and in an inner label; `change_listing_input_refusals`
/// spans the whole class.
fn unusable_record_names(apex: &str) -> Vec<(&'static str, String)> {
    let long_label = "a".repeat(64);
    vec![
        (
            "a leftmost label one octet past the label bound",
            format!("{long_label}.{apex}"),
        ),
        (
            "an inner label one octet past the label bound",
            format!("inner.{long_label}.{apex}"),
        ),
    ]
}

#[tokio::test]
async fn a_zone_created_in_the_tier_that_includes_the_feature_judges_each_reads_own_input() {
    // The same rule from the other side: once the zone HAS the feature, the gate is silent
    // and each read answers for the request itself — a change id outside the retained history
    // is a not-found, a name the format does not admit is an input refusal naming the member
    // and the value, and a filter that matches nothing is an empty page.
    let router = router();
    let row = &create_rows()[2];
    let (zone, create_batch) = create_zone(&router, row, "tier-at-create-input").await;
    submit_change(
        &router,
        &zone,
        "CREATE",
        &format!("a.{}", row.apex),
        "A",
        "192.0.2.10",
        Some(BATCH_COMMENT),
    )
    .await;

    // Two change ids this zone's retained history does not hold — one of the same length as
    // the ids this zone really mints, one longer — are both the not-found, in the fixed
    // sentence for the class, while the id the create really minted is served beside them.
    let held = get_batch(&router, &zone, &create_batch).await;
    assert_eq!(
        held.status, 200,
        "the id the create minted is in the retained history; body {}",
        held.body
    );
    for (case, change_id) in [
        (
            "a change id of the length this zone mints",
            "Z".repeat(create_batch.len()),
        ),
        (
            "a change id longer than the ones this zone mints",
            format!("C{}", "Z".repeat(create_batch.len())),
        ),
    ] {
        let reply = get_batch(&router, &zone, &change_id).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (404, "NoSuchChange"),
            "case {case:?}: a change outside the retained history is a not-found, not the \
             feature gate; body {}",
            reply.body
        );
        let message = reply.first("Error/Message").unwrap_or_default();
        assert_eq!(
            message, NOT_RETAINED,
            "case {case:?}: expected the message {NOT_RETAINED:?}, got {message:?}"
        );
    }

    // A name the format does not admit names no record set, and is refused as the caller's
    // own input fault rather than by the feature gate.
    for (case, name) in unusable_record_names(row.apex) {
        let reply = list_changes(&router, &zone, &format!("recordname={name}&recordtype=A")).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, "InvalidInput"),
            "case {case:?}: an unusable record name is an input refusal; body {}",
            reply.body
        );
        let expected = format!("RecordName {name} is not a valid DNS name.");
        let message = reply.first("Error/Message").unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?}"
        );
    }

    // A well-formed filter the history holds nothing for is a page with no changes in it —
    // the shape a paging client reads — rather than a refusal of any kind.
    for (case, query) in [
        (
            "a name of the zone nothing changed",
            format!("recordname=absent.{}&recordtype=A", row.apex),
        ),
        (
            "the changed name under a type nothing changed",
            format!("recordname=a.{}&recordtype=TXT", row.apex),
        ),
    ] {
        let reply = list_changes(&router, &zone, &query).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.all("ResourceRecordSetChange/ChangeId"),
            Vec::<&str>::new(),
            "case {case:?}: the filter matches nothing, so the page carries no change; body {}",
            reply.body
        );
        assert_eq!(
            reply.first("NextToken"),
            None,
            "case {case:?}: a page with nothing left over names no next page; body {}",
            reply.body
        );
    }
}
