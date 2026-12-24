// SPDX-License-Identifier: CC0-1.0

//! How `GetHostedZoneChangeBatch` answers the two halves of the address it reads a batch by:
//! `(HostedZoneId, ChangeId)`, the labels of its modelled route
//! (`GET /2013-04-01/hostedzone/{HostedZoneId}/changebatches/{ChangeId}`,
//! `smithy_query(query="operation",operation="GetHostedZoneChangeBatch")`).
//!
//! RULE 1 — the zone is the half RESOLVED FIRST: a read naming a zone this account does not
//! hold is answered `NoSuchHostedZone` (HTTP 404, `No hosted zone found with ID: <zone id>`)
//! whatever the change id looks like, because the change id is the value the batch lookup
//! matches against rather than a field the request's shape is refused on. Only once the zone
//! resolves does the change id's own facet decide the answer.
//!
//! RULE 2 — a refusal of the change id names the INPUT MEMBER the value arrived in: a change
//! id past its modelled `@length` maximum is refused `InvalidInput` (HTTP 400) stating
//! `1 validation error detected: Value '<value>' at 'changeId' failed to satisfy constraint:
//! Member must have length less than or equal to 32`. Both labels target `ResourceId`
//! (`smithy_query(query="shape",shape="ResourceId")`), and the member name is the only part
//! of the sentence that tells a caller WHICH of the two labels was wrong — so the zone half,
//! which addresses a hosted zone, keeps the validation field this service publishes for that
//! resource (`resourceId`), and the change half is stated at its own name.
//!
//! The rows span what the rules generalise over rather than the one request that exposed
//! them: a change id inside the facet and past it by one character and by far more, a zone
//! that exists and one that does not, a zone id inside its own facet and past it, both halves
//! broken at once, and the two 404s this read distinguishes — a missing zone and a change the
//! zone's retained history does not hold.
//!
//! The harness (`router`, `call`, `Reply`) comes from `hosted_zone_records`, so every request
//! goes through the same router a socket-served request goes through.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::HOSTED_ZONE_TIER_ADVANCED;

use crate::hosted_zone_change_history::update_tier_ok;
use crate::hosted_zone_records::{call, create_zone_ok, router, Reply};
use crate::record_set_validation::{change, submit, Rrset};

/// The zone the rows that address an existing zone read the history of.
const APEX: &str = "batch-address.example.com";

/// The one input error this service's model declares for an input it cannot use
/// (`smithy_query(query="operation",operation="GetHostedZoneChangeBatch")`: `InvalidInput`,
/// HTTP 400).
const INVALID_INPUT: &str = "InvalidInput";

/// The error a read of a zone this account does not hold is refused with (HTTP 404).
const NO_SUCH_HOSTED_ZONE: &str = "NoSuchHostedZone";

/// The error a read naming a change the zone's retained history does not hold is refused with
/// (HTTP 404).
const NO_SUCH_CHANGE: &str = "NoSuchChange";

/// The greatest length `ResourceId` admits, the facet both labels of this route target
/// (`smithy_query(query="shape",shape="ResourceId")`: `@length(min: 0, max: 32)`).
const MAX_RESOURCE_ID_LENGTH: usize = 32;

/// The sentence a read naming a change the zone's retained history does not hold is answered
/// with: it states that one fact and interpolates nothing.
const NOT_RETAINED: &str = "The specified change is not in this hosted zone's retained change history.";

/// `GetHostedZoneChangeBatch` for one address.
async fn get_batch(router: &MultiServiceRouter, zone_id: &str, change_id: &str) -> Reply {
    call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/changebatches/{change_id}"),
        "",
    )
    .await
}

/// An id of `length` characters, spelled as an id of this API is: a letter and a run of
/// upper-case alphanumerics.
fn filler(prefix: char, length: usize) -> String {
    format!("{prefix}{}", "A".repeat(length - 1))
}

/// The whole message a refusal of `clauses` states: the count of violations, then the clauses
/// in the order the service states them.
fn envelope(clauses: &[String]) -> String {
    let detected = if clauses.len() == 1 {
        "1 validation error detected: ".to_string()
    } else {
        format!("{} validation errors detected: ", clauses.len())
    };
    format!("{detected}{}", clauses.join("; "))
}

/// One clause about a value past the `@length` maximum of the shape its member targets.
fn over_length_clause(value: &str, field: &str) -> String {
    format!(
        "Value '{value}' at '{field}' failed to satisfy constraint: Member must have length \
         less than or equal to {MAX_RESOURCE_ID_LENGTH}"
    )
}

/// What a row expects: the status, the error code and the message the read is answered with.
struct Refused {
    status: u16,
    code: &'static str,
    message: String,
}

/// One change-batch read: the address it names and the answer it earns.
struct Row {
    case: &'static str,
    zone_id: String,
    change_id: String,
    refused: Refused,
}

#[tokio::test]
async fn the_zone_half_of_a_batchs_address_is_resolved_before_the_change_ids_facet() {
    let router = router();

    // A zone in the tier that includes Change History, holding one batch its history retains:
    // the row that reads it back proves the seam below refuses nothing it should serve.
    let zone = create_zone_ok(&router, APEX, "batch-address-zone").await;
    update_tier_ok(&router, "the move to ADVANCED", &zone, HOSTED_ZONE_TIER_ADVANCED).await;
    let submitted = submit(
        &router,
        &zone,
        &change(
            "CREATE",
            &Rrset::new(&format!("www.{APEX}"), "A")
                .ttl(300)
                .values(&["192.0.2.1"]),
        ),
    )
    .await;
    assert_eq!(
        submitted.status, 200,
        "expected 200 from ChangeResourceRecordSets, got {} with body {}",
        submitted.status, submitted.body
    );
    let recorded = submitted
        .first("ChangeInfo/Id")
        .unwrap_or_else(|| panic!("the reply must carry ChangeInfo/Id; body {}", submitted.body))
        .trim_start_matches("/change/")
        .to_string();

    // The batch the zone's history holds is served, address and all.
    let read = get_batch(&router, &zone, &recorded).await;
    assert_eq!(
        read.status, 200,
        "the batch the zone's history holds is read back: expected 200, got {} with body {}",
        read.status, read.body
    );
    assert_eq!(
        read.first("ChangeBatchSummary/ChangeId"),
        Some(recorded.as_str()),
        "the read reports the batch it was addressed at; body {}",
        read.body
    );

    // A zone id inside its own facet that names no zone of this account, and one past it.
    let missing_zone = filler('Z', MAX_RESOURCE_ID_LENGTH);
    let over_long_zone = filler('Z', MAX_RESOURCE_ID_LENGTH + 1);
    // A change id inside the facet that names no batch, one past it by a single character,
    // and one far past it.
    let unknown_change = filler('C', MAX_RESOURCE_ID_LENGTH);
    let over_long_change = filler('C', MAX_RESOURCE_ID_LENGTH + 1);
    let far_over_long_change = filler('C', MAX_RESOURCE_ID_LENGTH * 2);

    let rows = vec![
        Row {
            case: "a change id inside the facet that the zone's history does not hold",
            zone_id: zone.clone(),
            change_id: unknown_change.clone(),
            refused: Refused {
                status: 404,
                code: NO_SUCH_CHANGE,
                message: NOT_RETAINED.to_string(),
            },
        },
        Row {
            case: "a change id one character past the facet, on a zone that exists",
            zone_id: zone.clone(),
            change_id: over_long_change.clone(),
            refused: Refused {
                status: 400,
                code: INVALID_INPUT,
                message: envelope(&[over_length_clause(&over_long_change, "changeId")]),
            },
        },
        Row {
            case: "a change id far past the facet, on a zone that exists",
            zone_id: zone.clone(),
            change_id: far_over_long_change.clone(),
            refused: Refused {
                status: 400,
                code: INVALID_INPUT,
                message: envelope(&[over_length_clause(&far_over_long_change, "changeId")]),
            },
        },
        Row {
            case: "a change id inside the facet, on a zone that does not exist",
            zone_id: missing_zone.clone(),
            change_id: unknown_change.clone(),
            refused: Refused {
                status: 404,
                code: NO_SUCH_HOSTED_ZONE,
                message: format!("No hosted zone found with ID: {missing_zone}"),
            },
        },
        Row {
            case: "a change id past the facet, on a zone that does not exist",
            zone_id: missing_zone.clone(),
            change_id: over_long_change.clone(),
            refused: Refused {
                status: 404,
                code: NO_SUCH_HOSTED_ZONE,
                message: format!("No hosted zone found with ID: {missing_zone}"),
            },
        },
        Row {
            case: "a zone id past its own facet, which is a fault of the request itself",
            zone_id: over_long_zone.clone(),
            change_id: unknown_change.clone(),
            refused: Refused {
                status: 400,
                code: INVALID_INPUT,
                message: envelope(&[over_length_clause(&over_long_zone, "resourceId")]),
            },
        },
        Row {
            case: "both halves of the address past their facets",
            zone_id: over_long_zone.clone(),
            change_id: over_long_change.clone(),
            refused: Refused {
                status: 400,
                code: INVALID_INPUT,
                message: envelope(&[
                    over_length_clause(&over_long_zone, "resourceId"),
                    over_length_clause(&over_long_change, "changeId"),
                ]),
            },
        },
    ];

    for row in &rows {
        let reply = get_batch(&router, &row.zone_id, &row.change_id).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (row.refused.status, row.refused.code),
            "case {:?}: expected {} {}, got {} with body {}",
            row.case,
            row.refused.status,
            row.refused.code,
            reply.status,
            reply.body
        );
        assert_eq!(
            reply.first("Error/Message"),
            Some(row.refused.message.as_str()),
            "case {:?}: expected {:?}, got {:?}",
            row.case,
            row.refused.message,
            reply.first("Error/Message")
        );
    }
}

#[tokio::test]
async fn a_history_read_of_a_zone_without_the_feature_states_the_feature() {
    // The gate the read passes through once the zone resolves: `FeatureNotEnabled` (HTTP 403)
    // "explains which feature isn't turned on" (`FeatureNotEnabled$message`) — a WHOLLY FIXED
    // sentence, since which feature that is does not depend on the request, so nothing of the
    // request, the zone it addressed included, is interpolated into it.
    const NOT_ENABLED: &str = "Change History is not enabled for the specified hosted zone.";

    let router = router();
    // Two zones in the tier that does NOT include Change History — "if you don't specify a
    // tier when you create a hosted zone, Route 53 uses STANDARD" — so the sentence is shown
    // to carry nothing of the zone it was asked about.
    let first = create_zone_ok(&router, APEX, "feature-gate-zone-one").await;
    let second = create_zone_ok(&router, "other.example.com", "feature-gate-zone-two").await;

    for (case, zone) in [("the first zone", &first), ("the second zone", &second)] {
        let reply = get_batch(&router, zone, &filler('C', MAX_RESOURCE_ID_LENGTH)).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (403, "FeatureNotEnabled"),
            "case {case:?}: expected 403 FeatureNotEnabled, got {} with body {}",
            reply.status,
            reply.body
        );
        assert_eq!(
            reply.first("Error/Message"),
            Some(NOT_ENABLED),
            "case {case:?}: expected {NOT_ENABLED:?}, got {:?}",
            reply.first("Error/Message")
        );
    }
}
