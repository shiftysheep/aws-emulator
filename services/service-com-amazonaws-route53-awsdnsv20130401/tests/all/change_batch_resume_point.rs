// SPDX-License-Identifier: CC0-1.0

//! How `ListHostedZoneChangeBatches` refuses a `StartAfterChangeId` that names no batch of the
//! zone's retained change history.
//!
//! The rule under test: **a listing asked to resume AFTER a change the addressed zone's
//! retained history does not hold is refused `InvalidInput` (HTTP 400) with the sentence that
//! names the INPUT MEMBER the value arrived in — "The specified StartAfterChangeId does not
//! exist in this hosted zone's retained change history." — whichever way the id came to be
//! absent.** The member name is the only part of the sentence that tells a caller which
//! parameter to correct, and the rest is fixed text for the class: nothing of the request is
//! interpolated into it.
//!
//! Smithy carries the class alone (`ListHostedZoneChangeBatches`,
//! `GET /2013-04-01/hostedzone/{HostedZoneId}/changebatches`, `StartAfterChangeId` ->
//! `ResourceId` as `httpQuery startafterchangeid`, errors {FeatureNotEnabled 403,
//! InvalidInput 400, InvalidPaginationToken 400, NoSuchHostedZone 404}); the wording is
//! recorded behaviour.
//!
//! The rows differ along HOW the id fails to stand in this zone's listing: an id nothing ever
//! minted, an id a DIFFERENT hosted zone's batch carries, an id this zone itself submitted
//! before a tier downgrade dropped it from retention, and an id whose spelling differs only in
//! case from one the zone does hold. A batch the zone DOES retain is the control row: it
//! resumes rather than refusing.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::change_history::resume_point_not_retained_message;
use service_com_amazonaws_route53_awsdnsv20130401::state::{
    HOSTED_ZONE_TIER_ADVANCED, HOSTED_ZONE_TIER_STANDARD,
};

use crate::hosted_zone_change_history::update_tier_ok;
use crate::hosted_zone_records::{call, change_batch_body, create_zone_ok, router, Reply};

/// The input member the refusal names.
const MEMBER: &str = "StartAfterChangeId";

/// Submit one record-set change and answer the BARE change id the batch was given.
async fn submit_change(router: &MultiServiceRouter, zone_id: &str, name: &str, value: &str) -> String {
    let change = format!(
        "<Change><Action>CREATE</Action><ResourceRecordSet><Name>{name}</Name><Type>A</Type>\
         <TTL>300</TTL><ResourceRecords><ResourceRecord><Value>{value}</Value></ResourceRecord>\
         </ResourceRecords></ResourceRecordSet></Change>"
    );
    let reply = call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(&change, None),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "expected 200 from ChangeResourceRecordSets, got {} with body {}",
        reply.status, reply.body
    );
    reply
        .first("ChangeInfo/Id")
        .unwrap_or_else(|| panic!("the reply must carry ChangeInfo/Id; body {}", reply.body))
        .trim_start_matches("/change/")
        .to_string()
}

/// `ListHostedZoneChangeBatches` resuming after `change_id`.
async fn resume_after(router: &MultiServiceRouter, zone_id: &str, change_id: &str) -> Reply {
    call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/changebatches?startafterchangeid={change_id}"),
        "",
    )
    .await
}

#[tokio::test]
async fn a_resume_point_outside_the_zones_retained_history_names_the_member_it_arrived_in() {
    let router = router();
    // The zone the listing is asked of, in the tier that includes Change History.
    let zone = create_zone_ok(&router, "resume.example.com", "resume-point-zone").await;
    update_tier_ok(&router, "the move to ADVANCED", &zone, HOSTED_ZONE_TIER_ADVANCED).await;
    let held = submit_change(&router, &zone, "www.resume.example.com", "192.0.2.31").await;

    // A second zone of the same account, whose own batch id is a change this zone never saw.
    let other = create_zone_ok(&router, "other-resume.example.com", "resume-point-other").await;
    update_tier_ok(&router, "the other zone's move", &other, HOSTED_ZONE_TIER_ADVANCED).await;
    let elsewhere = submit_change(&router, &other, "www.other-resume.example.com", "192.0.2.32").await;

    // A change THIS zone submitted and then lost to a tier downgrade: leaving the tier turns
    // Change History off and the batches it retained go with it, so coming back leaves the id
    // standing at no position in the listing.
    let dropped = submit_change(&router, &zone, "lost.resume.example.com", "192.0.2.33").await;
    update_tier_ok(&router, "the downgrade", &zone, HOSTED_ZONE_TIER_STANDARD).await;
    update_tier_ok(&router, "the move back", &zone, HOSTED_ZONE_TIER_ADVANCED).await;

    // (case, the id the listing is asked to resume after)
    let rows: [(&str, String); 4] = [
        ("an id nothing ever minted", "C0000000000000000000000".to_string()),
        ("a batch of a different hosted zone", elsewhere),
        ("a batch this zone lost to a tier downgrade", dropped.clone()),
        (
            "an id differing only in case from one the zone holds",
            held.to_ascii_lowercase(),
        ),
    ];
    let expected = resume_point_not_retained_message(MEMBER);
    assert_eq!(
        expected,
        "The specified StartAfterChangeId does not exist in this hosted zone's retained change \
         history.",
        "the refusal states the member the value arrived in"
    );
    for (case, change_id) in rows {
        let refused = resume_after(&router, &zone, &change_id).await;
        let message = refused.first("Error/Message").unwrap_or_default();
        assert_eq!(
            (refused.status, refused.error_code(), message),
            (400, "InvalidInput", expected.as_str()),
            "case {case:?}: expected 400 InvalidInput {expected:?}, got {} / {:?} / {message:?}",
            refused.status,
            refused.error_code()
        );
    }

    // The control: a batch the zone DOES retain is a position in the listing, so resuming
    // after it is served rather than refused.
    let after = submit_change(&router, &zone, "later.resume.example.com", "192.0.2.34").await;
    let served = resume_after(&router, &zone, &after).await;
    assert_eq!(
        served.status, 200,
        "a batch the zone retains resumes the listing, got {} with body {}",
        served.status, served.body
    );
}
