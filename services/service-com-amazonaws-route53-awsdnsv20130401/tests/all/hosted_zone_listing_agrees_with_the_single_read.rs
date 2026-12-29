// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule: a hosted zone has ONE representation, whichever read
//! answers it.
//!
//! `ListHostedZones` returns `HostedZones`, a list of `HostedZone`, and `GetHostedZone`
//! returns `HostedZone` — the SAME shape
//! (`smithy_query(query="operation",operation="ListHostedZones,GetHostedZone")`). The model
//! declares no abridged row of that shape and no member only one of the two reads carries,
//! so for one zone every member both reads describe it by — `CallerReference`, `Config`,
//! `Features`, `Id`, `LinkedService`, `Name` and `ResourceRecordSetCount` — carries the
//! same value in the account-wide listing as in the zone's own read. A client that
//! enumerates the account and compares what it read against a later single-zone read must
//! see no drift.
//!
//! One zone read by the two operations is ONE row of that class, so the table below spans
//! what the rule generalises over: public and private zones, with and without a comment,
//! both tiers of `HostedZoneTier` (reached at create and by moving the zone afterwards), a
//! zone holding added record sets and one holding none, a private zone with public DNS
//! fallback turned on and one with it off, and a zone whose accelerated-recovery setting an
//! accepted features update has turned on — the states that make the two containers differ
//! at all. The listing is walked whole and ONE ROW AT A TIME, so a row's projection is the
//! same whichever page serves it.
//!
//! Every test drives the service through the real router, using the SAME harness the
//! sibling hosted-zone suites use, so what is asserted is the HTTP/restXml behaviour a
//! Route 53 client sees.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    ACCELERATED_RECOVERY_ENABLED, HOSTED_ZONE_TIER_ADVANCED, HOSTED_ZONE_TIER_STANDARD,
};

use crate::hosted_zone_features::poll_until_status;
use crate::hosted_zone_features_envelope::{hosted_zone_blocks, update_features};
use crate::hosted_zone_records::{
    call, change_batch_body, change_element, create_zone_body, router, RecordRow, Reply,
};
use crate::vpc_associations::{bare_zone_id, get_zone};

/// What one zone of the table is created as and what is done to it afterwards.
struct ZoneRow {
    case: &'static str,
    name: &'static str,
    /// The `HostedZoneConfig`, `VPC` and fallback elements the create carries.
    extra: &'static str,
    /// The record sets a change batch adds to the zone before it is read, which move its
    /// `ResourceRecordSetCount`.
    records: &'static [RecordRow],
    /// The tier the zone is MOVED to after it is created, where the row moves it.
    move_to: Option<&'static str>,
    /// Whether an accepted `UpdateHostedZoneFeatures` turns accelerated recovery on for
    /// the zone before it is read.
    enable_accelerated_recovery: bool,
}

/// The record sets the row holding records adds.
const ADDED_RECORDS: &[RecordRow] = &[
    RecordRow {
        name: "text.listed-records.example.com",
        rr_type: "TXT",
        ttl: 300,
        values: &["\"listed\""],
    },
    RecordRow {
        name: "host.listed-records.example.com",
        rr_type: "A",
        ttl: 60,
        values: &["192.0.2.10"],
    },
];

/// The zones the table spans.
fn zone_rows() -> [ZoneRow; 7] {
    [
        ZoneRow {
            case: "a public zone created with no HostedZoneConfig",
            name: "listed-plain.example.com",
            extra: "",
            records: &[],
            move_to: None,
            enable_accelerated_recovery: false,
        },
        ZoneRow {
            case: "a public zone with a comment",
            name: "zone.sub.listed-commented.example.net",
            extra: "<HostedZoneConfig><Comment>commented</Comment></HostedZoneConfig>",
            records: &[],
            move_to: None,
            enable_accelerated_recovery: false,
        },
        ZoneRow {
            case: "a public zone holding added record sets",
            name: "listed-records.example.com",
            extra: "",
            records: ADDED_RECORDS,
            move_to: None,
            enable_accelerated_recovery: false,
        },
        ZoneRow {
            case: "a public zone created in the richer tier",
            name: "listed-advanced.example.org.",
            extra: "<HostedZoneConfig><HostedZoneTier>ADVANCED</HostedZoneTier>\
                    </HostedZoneConfig>",
            records: &[],
            move_to: None,
            enable_accelerated_recovery: false,
        },
        ZoneRow {
            case: "a public zone moved to the richer tier after it was created",
            name: "listed-moved.example.com",
            extra: "",
            records: &[],
            move_to: Some(HOSTED_ZONE_TIER_ADVANCED),
            enable_accelerated_recovery: true,
        },
        ZoneRow {
            case: "a private zone with one VPC",
            name: "listed-private.example.com",
            extra: "<HostedZoneConfig><PrivateZone>true</PrivateZone></HostedZoneConfig>\
                    <VPC><VPCRegion>us-east-1</VPCRegion><VPCId>vpc-1a2b3c4d</VPCId></VPC>",
            records: &[],
            move_to: None,
            enable_accelerated_recovery: false,
        },
        ZoneRow {
            case: "a private zone with a comment and public DNS fallback turned on",
            name: "listed-private-fallback.example.co.uk",
            extra: "<HostedZoneConfig><Comment>private</Comment>\
                    <PrivateZone>true</PrivateZone>\
                    <HostedZoneTier>ADVANCED</HostedZoneTier></HostedZoneConfig>\
                    <VPC><VPCRegion>eu-west-1</VPCRegion><VPCId>vpc-9f8e7d6c</VPCId></VPC>\
                    <EnablePublicDNSFallback>true</EnablePublicDNSFallback>",
            records: &[],
            move_to: None,
            enable_accelerated_recovery: false,
        },
    ]
}

/// `UpdateHostedZoneTier` moving one zone to `tier`.
async fn move_tier(router: &MultiServiceRouter, zone_id: &str, tier: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/tier"),
        &format!(
            "<UpdateHostedZoneTierRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <HostedZoneTier>{tier}</HostedZoneTier></UpdateHostedZoneTierRequest>"
        ),
    )
    .await
}

/// Create one row's zone, apply what the row does to it, and hand back its bare id.
async fn set_up(router: &MultiServiceRouter, row: &ZoneRow, reference: &str) -> String {
    let created = call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(row.name, reference, row.extra),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {:?}: expected 201 from CreateHostedZone, got {} with body {}",
        row.case, created.status, created.body
    );
    let zone_id = bare_zone_id(&created);

    if !row.records.is_empty() {
        let changes: String = row
            .records
            .iter()
            .map(|record| change_element("CREATE", record))
            .collect();
        let applied = call(
            router,
            "POST",
            &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
            &change_batch_body(&changes, None),
        )
        .await;
        assert_eq!(
            applied.status, 200,
            "case {:?}: expected 200 from ChangeResourceRecordSets, got {} with body {}",
            row.case, applied.status, applied.body
        );
    }

    if let Some(tier) = row.move_to {
        let moved = move_tier(router, &zone_id, tier).await;
        assert_eq!(
            moved.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneTier, got {} with body {}",
            row.case, moved.status, moved.body
        );
    }

    if row.enable_accelerated_recovery {
        let accepted = update_features(router, &zone_id, true).await;
        assert_eq!(
            accepted.status, 200,
            "case {:?}: expected 200 from UpdateHostedZoneFeatures, got {} with body {}",
            row.case, accepted.status, accepted.body
        );
        // Looked for until the setting has SETTLED, so the two reads below are taken of a
        // zone whose status is not still moving — the rule is about the two reads agreeing,
        // not about how fast this host runs.
        let (status, body) =
            poll_until_status(router, &zone_id, ACCELERATED_RECOVERY_ENABLED).await;
        assert_eq!(
            status.as_deref(),
            Some(ACCELERATED_RECOVERY_ENABLED),
            "case {:?}: the zone must reach {ACCELERATED_RECOVERY_ENABLED}, got {status:?}; \
             body {body}",
            row.case
        );
    }

    zone_id
}

/// The `HostedZone` element a reply projects for the zone at `/hostedzone/<bare id>`, as
/// the body spells it.
///
/// Read out of the RAW body through the reader the sibling suites share: comparing two
/// reads of one zone means comparing the whole projection, members and all, rather than a
/// member list this test would have to keep in step with the shape.
fn projection_of<'a>(case: &str, reader: &str, body: &'a str, zone_id: &str) -> &'a str {
    let id = format!("<Id>/hostedzone/{zone_id}</Id>");
    hosted_zone_blocks(body)
        .into_iter()
        .find(|block| block.contains(&id))
        .unwrap_or_else(|| {
            panic!("case {case:?}: {reader} must project the zone {zone_id}; body {body}")
        })
}

/// Walk the whole account-wide listing, `page_size` zones at a time (the whole listing when
/// `page_size` is `None`), and hand back every page's body.
async fn walk_listing(router: &MultiServiceRouter, page_size: Option<usize>) -> Vec<String> {
    let mut pages = Vec::new();
    let mut marker: Option<String> = None;
    loop {
        let mut query = Vec::new();
        if let Some(size) = page_size {
            query.push(format!("maxitems={size}"));
        }
        if let Some(from) = &marker {
            query.push(format!("marker={from}"));
        }
        let uri = if query.is_empty() {
            "/2013-04-01/hostedzone".to_string()
        } else {
            format!("/2013-04-01/hostedzone?{}", query.join("&"))
        };
        let page = call(router, "GET", &uri, "").await;
        assert_eq!(
            page.status, 200,
            "expected 200 from ListHostedZones at {uri}, got {} with body {}",
            page.status, page.body
        );
        marker = page.first("NextMarker").map(str::to_string);
        let truncated = page.first("IsTruncated") == Some("true");
        pages.push(page.body);
        if !truncated {
            return pages;
        }
        assert!(
            marker.is_some(),
            "a truncated page must name where the listing resumes; pages {pages:?}"
        );
    }
}

#[tokio::test]
async fn a_listing_row_is_the_same_hosted_zone_as_the_zones_own_read() {
    // The rule: one zone, one `HostedZone` — so the row the account-wide listing serves for
    // a zone is the projection that zone's own read answers with, member for member. The
    // rows span the zones; the listings span the whole account in one page and one zone per
    // page.
    let router = router();
    let rows = zone_rows();
    let mut zones = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        zones.push(set_up(&router, row, &format!("listing-agreement-{index}")).await);
    }

    for (pages_case, page_size) in [("the whole listing", None), ("one zone per page", Some(1))] {
        let pages = walk_listing(&router, page_size).await;
        let listing = pages.join("");
        for (row, zone_id) in rows.iter().zip(&zones) {
            let case = format!("{} read through {pages_case}", row.case);
            let read = get_zone(&router, zone_id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected 200 from GetHostedZone, got {} with body {}",
                read.status, read.body
            );
            let single = projection_of(&case, "GetHostedZone", &read.body, zone_id);
            let listed = projection_of(&case, "ListHostedZones", &listing, zone_id);
            assert_eq!(
                listed, single,
                "case {case:?}: the listing row and the zone's own read must be the same \
                 HostedZone, got {listed:?} from the listing and {single:?} from the read"
            );
            // And not by both reporting nothing: the projection the two agree on carries the
            // members the shape describes a zone by. The feature members are a PUBLIC zone's
            // — a private zone reports a feature only once something configures it on the
            // zone — so they are asserted on the rows that carry them.
            let private = row.extra.contains("<PrivateZone>true</PrivateZone>");
            let feature_members: &[&str] = if private {
                &[]
            } else {
                &["<ChangeHistory>", "<ChangeGuardrails>"]
            };
            for member in [
                "<Name>",
                "<CallerReference>",
                "<ResourceRecordSetCount>",
                "<HostedZoneTier>",
            ]
            .iter()
            .chain(feature_members)
            {
                assert!(
                    listed.contains(member),
                    "case {case:?}: the projection the two reads agree on must carry \
                     {member}, got {listed:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_listing_row_reports_the_tier_and_the_record_count_the_zone_holds() {
    // The half of the rule a client reads the listing FOR: the values a row carries are the
    // zone's own, so a row reports the tier the zone is in — "Route 53 always returns this
    // value" (`HostedZoneConfig$HostedZoneTier`) — and the number of record sets the zone
    // holds, both moving with the zone rather than being left out of the listing.
    let router = router();
    let plain = set_up(&router, &zone_rows()[0], "listing-values-plain").await;
    let with_records = set_up(&router, &zone_rows()[2], "listing-values-records").await;

    let listing = walk_listing(&router, None).await.join("");
    let before = projection_of("before the move", "ListHostedZones", &listing, &plain);
    assert!(
        before.contains(&format!("<HostedZoneTier>{HOSTED_ZONE_TIER_STANDARD}</HostedZoneTier>")),
        "a zone created in no tier is listed in the tier Route 53 uses for it, got {before:?}"
    );
    let counted = projection_of("the zone holding records", "ListHostedZones", &listing, &with_records);
    // The apex NS and SOA record sets a new zone is created with, plus the added ones.
    let expected_count = 2 + ADDED_RECORDS.len();
    assert!(
        counted.contains(&format!(
            "<ResourceRecordSetCount>{expected_count}</ResourceRecordSetCount>"
        )),
        "the row must report the record sets the zone holds ({expected_count}), got {counted:?}"
    );

    // Moving the zone moves what the LISTING reports, because the row is read off the zone.
    let moved = move_tier(&router, &plain, HOSTED_ZONE_TIER_ADVANCED).await;
    assert_eq!(
        moved.status, 200,
        "expected 200 from UpdateHostedZoneTier, got {} with body {}",
        moved.status, moved.body
    );
    let listing = walk_listing(&router, None).await.join("");
    let after = projection_of("after the move", "ListHostedZones", &listing, &plain);
    assert!(
        after.contains(&format!("<HostedZoneTier>{HOSTED_ZONE_TIER_ADVANCED}</HostedZoneTier>")),
        "the listing must report the tier the zone was moved to, got {after:?}"
    );
}
