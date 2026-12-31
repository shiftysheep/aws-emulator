// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule about what a change batch does with the record set a
//! change NAMES: a change is held against the record set the zone HOLDS at that name, type
//! and set identifier, value by value.
//!
//! Two faces of that one rule, both read off `ChangeResourceRecordSets`'s own documentation:
//!
//! * "To delete a resource record set, you must specify all the same values that you
//!   specified when you created it" — so a `DELETE` removes the record set only when it
//!   RESTATES every value that record set carries: its record data, its cache lifetime, and
//!   the member that gives it its routing policy together with what that member carries. A
//!   `DELETE` naming any of them differently names a record set the zone does not hold, and
//!   the whole batch is refused with the sentence about the values, both siblings surviving.
//! * "UPSERT: If a resource set doesn't exist, Route 53 creates it. If a resource set exists
//!   Route 53 updates it with the values in the request" — so an `UPSERT` that restates the
//!   stored record set UPDATES it to what it already is: it creates, updates and deletes
//!   nothing, which is what a record-set PROTECTION rejects ("Route 53 rejects
//!   ChangeResourceRecordSets requests that create, update, or delete those resource record
//!   sets", `ResourceRecordSetProtection`) — so such a batch is served and the protected
//!   record set is left exactly as it stands, while an `UPSERT` that alters any value of it
//!   is refused.
//!
//! And, where a protection DOES refuse a change, the refusal names the record set it is
//! about by its set identifier as well, "SetIdentifier" being what "differentiates among
//! multiple resource record sets that have the same combination of name and type"
//! (`ResourceRecordSet$SetIdentifier`): a batch blocked over two members of one protected
//! name and type reads as two distinguishable sentences.
//!
//! Where the no-op reading STOPS is asserted beside it: the `SOA` and `NS` record sets at the
//! zone's own apex are the SERVICE's — `DeleteHostedZone` calls them "the default SOA and NS
//! records" and the create writes them with the zone — so an `UPSERT` of one rewrites the
//! zone's own authority data whatever values it carries, and a protection on that name and
//! type rejects it.
//!
//! The rows span what the rules generalise over: the VALUE that differs (record data, TTL,
//! weight, Region, failover role, the geolocation a member answers for, an alias target's
//! own members), the routing policy of the record set, the record type, and the action the
//! change carries.
//!
//! Every test drives the service through the real router, using the same harness the other
//! record-set suites use, so what is asserted is the HTTP/restXml behaviour a Route 53
//! client sees.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{call, change_batch_body, create_zone_ok, router, Reply};
use crate::refusal_message_rules::message_of;

/// The zone every row below writes its record sets in.
const ZONE: &str = "value-match.example.com";

/// The canonical form of [`ZONE`], the form every name this service reports is in.
const APEX: &str = "value-match.example.com.";

/// One record set, as a change batch states it.
#[derive(Debug, Clone, Copy)]
struct Rrset {
    name: &'static str,
    rr_type: &'static str,
    /// `SetIdentifier`, for a member of a routing group.
    identifier: Option<&'static str>,
    /// The routing element itself, already rendered (`<Weight>`, `<Region>`, …).
    routing: &'static str,
    ttl: i64,
    values: &'static [&'static str],
}

impl Rrset {
    /// The `<ResourceRecordSet>` element this record set is stated as.
    fn element(&self) -> String {
        let identifier = self
            .identifier
            .map(|id| format!("<SetIdentifier>{id}</SetIdentifier>"))
            .unwrap_or_default();
        let records: String = self
            .values
            .iter()
            .map(|value| format!("<ResourceRecord><Value>{value}</Value></ResourceRecord>"))
            .collect();
        format!(
            "<ResourceRecordSet><Name>{}</Name><Type>{}</Type>{identifier}{}<TTL>{}</TTL>\
             <ResourceRecords>{records}</ResourceRecords></ResourceRecordSet>",
            self.name, self.rr_type, self.routing, self.ttl
        )
    }

    /// The `<Change>` element applying this record set under `action`.
    fn change(&self, action: &str) -> String {
        format!(
            "<Change><Action>{action}</Action>{}</Change>",
            self.element()
        )
    }

    /// How a refusal names this record set: `[name='…', type='…']`, with
    /// `set-identifier='…'` as well for a member of a routing group.
    fn label(&self) -> String {
        let identifier = self
            .identifier
            .map(|id| format!(", set-identifier='{id}'"))
            .unwrap_or_default();
        format!(
            "[name='{}.', type='{}'{identifier}]",
            self.name.trim_end_matches('.'),
            self.rr_type
        )
    }
}

/// Submit one batch of already-rendered `<Change>` elements against `zone_id`.
async fn submit(router: &MultiServiceRouter, zone_id: &str, changes: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(changes, None),
    )
    .await
}

/// Every record set the zone holds at `name`, as `(set identifier, TTL, values)` read back
/// through `ListResourceRecordSets`.
async fn held_at(router: &MultiServiceRouter, zone_id: &str, name: &str) -> Vec<String> {
    let listed = call(
        router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        "",
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListResourceRecordSets, got {} with body {}",
        listed.status, listed.body
    );
    let canonical = format!("{}.", name.trim_end_matches('.'));
    listed
        .body
        .split("<ResourceRecordSet>")
        .skip(1)
        .filter(|block| block.contains(&format!("<Name>{canonical}</Name>")))
        .map(|block| {
            block
                .split("</ResourceRecordSet>")
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The weighted group two rows below shrink and delete from.
const POOL: &str = "pool.value-match.example.com";

#[tokio::test]
async fn a_delete_removes_a_record_set_only_when_it_restates_every_value_of_it() {
    // The rule: a DELETE names the record set it removes BY ITS VALUES, so one naming a
    // value the stored record set does not carry removes nothing and the whole batch is
    // refused. The rows differ along WHICH value the delete misstates — the weight of a
    // weighted member, the Region of a latency one, the failover role, the TTL, the record
    // data — and each is followed by the delete that does restate the record set, which is
    // served.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "value-match-delete").await;

    // (case, the record set as stored, the record set as a mismatched delete names it)
    let rows: &[(&str, Rrset, Rrset)] = &[
        (
            "a weighted member deleted with another weight",
            Rrset {
                name: POOL,
                rr_type: "A",
                identifier: Some("north"),
                routing: "<Weight>70</Weight>",
                ttl: 60,
                values: &["192.0.2.10"],
            },
            Rrset {
                name: POOL,
                rr_type: "A",
                identifier: Some("north"),
                routing: "<Weight>30</Weight>",
                ttl: 60,
                values: &["192.0.2.10"],
            },
        ),
        (
            "a latency member deleted with another Region",
            Rrset {
                name: "latency.value-match.example.com",
                rr_type: "A",
                identifier: Some("oregon"),
                routing: "<Region>us-west-2</Region>",
                ttl: 60,
                values: &["192.0.2.11"],
            },
            Rrset {
                name: "latency.value-match.example.com",
                rr_type: "A",
                identifier: Some("oregon"),
                routing: "<Region>eu-west-1</Region>",
                ttl: 60,
                values: &["192.0.2.11"],
            },
        ),
        (
            "a failover member deleted with the other role",
            Rrset {
                name: "failover.value-match.example.com",
                rr_type: "A",
                identifier: Some("main"),
                routing: "<Failover>SECONDARY</Failover>",
                ttl: 60,
                values: &["192.0.2.12"],
            },
            Rrset {
                name: "failover.value-match.example.com",
                rr_type: "A",
                identifier: Some("main"),
                routing: "<Failover>PRIMARY</Failover>",
                ttl: 60,
                values: &["192.0.2.12"],
            },
        ),
        (
            "a simple record set deleted with another TTL",
            Rrset {
                name: "plain.value-match.example.com",
                rr_type: "TXT",
                identifier: None,
                routing: "",
                ttl: 300,
                values: &["\"held\""],
            },
            Rrset {
                name: "plain.value-match.example.com",
                rr_type: "TXT",
                identifier: None,
                routing: "",
                ttl: 301,
                values: &["\"held\""],
            },
        ),
        (
            "a geolocation member deleted with another location",
            Rrset {
                name: "geo.value-match.example.com",
                rr_type: "AAAA",
                identifier: Some("nl"),
                routing: "<GeoLocation><CountryCode>NL</CountryCode></GeoLocation>",
                ttl: 120,
                values: &["2001:db8::1"],
            },
            Rrset {
                name: "geo.value-match.example.com",
                rr_type: "AAAA",
                identifier: Some("nl"),
                routing: "<GeoLocation><CountryCode>JP</CountryCode></GeoLocation>",
                ttl: 120,
                values: &["2001:db8::1"],
            },
        ),
        (
            "a simple record set deleted with other record data",
            Rrset {
                name: "data.value-match.example.com",
                rr_type: "A",
                identifier: None,
                routing: "",
                ttl: 60,
                values: &["192.0.2.13", "192.0.2.14"],
            },
            Rrset {
                name: "data.value-match.example.com",
                rr_type: "A",
                identifier: None,
                routing: "",
                ttl: 60,
                values: &["192.0.2.13", "192.0.2.15"],
            },
        ),
    ];

    for (case, stored, mismatched) in rows {
        let seeded = submit(&router, &zone_id, &stored.change("CREATE")).await;
        assert_eq!(
            seeded.status, 200,
            "case {case:?}: expected 200 seeding the record set, got {} with body {}",
            seeded.status, seeded.body
        );

        let refused = submit(&router, &zone_id, &mismatched.change("DELETE")).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 for a DELETE that misstates a value, got {} \
             with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidChangeBatch",
            "case {case:?}: expected InvalidChangeBatch, got {:?} with body {}",
            refused.error_code(),
            refused.body
        );
        let expected = format!(
            "[Tried to delete resource record set {} but the values provided do not match the \
             current values]",
            mismatched.label()
        );
        let got = message_of(&refused, case);
        assert_eq!(
            got, expected,
            "case {case:?}: expected the refusal {expected:?}, got {got:?}"
        );

        // The refused batch removed nothing: the record set is still there.
        let held = held_at(&router, &zone_id, stored.name).await;
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: the refused delete must leave the record set, got {held:?}"
        );

        // And the delete that DOES restate the record set removes it, which is what makes
        // the refusal above about the value rather than about the delete.
        let removed = submit(&router, &zone_id, &stored.change("DELETE")).await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: expected 200 for the delete that restates the record set, got {} \
             with body {}",
            removed.status, removed.body
        );
        let held = held_at(&router, &zone_id, stored.name).await;
        assert!(
            held.is_empty(),
            "case {case:?}: the record set must be gone after the matching delete, got {held:?}"
        );
    }
}

#[tokio::test]
async fn a_mismatched_delete_of_one_member_keeps_every_sibling_of_the_group() {
    // The rule holds per BATCH: "change batches are considered transactional changes", so a
    // delete refused over its values removes neither the member it named nor any sibling —
    // and the delete that restates the member removes exactly that one.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "value-match-siblings").await;
    let north = Rrset {
        name: POOL,
        rr_type: "A",
        identifier: Some("north"),
        routing: "<Weight>70</Weight>",
        ttl: 60,
        values: &["192.0.2.20"],
    };
    let south = Rrset {
        name: POOL,
        rr_type: "A",
        identifier: Some("south"),
        routing: "<Weight>30</Weight>",
        ttl: 60,
        values: &["192.0.2.21"],
    };
    let seeded = submit(
        &router,
        &zone_id,
        &format!("{}{}", north.change("CREATE"), south.change("CREATE")),
    )
    .await;
    assert_eq!(
        seeded.status, 200,
        "expected 200 seeding the weighted group, got {} with body {}",
        seeded.status, seeded.body
    );

    let stale = Rrset {
        routing: "<Weight>30</Weight>",
        ..north
    };
    let refused = submit(&router, &zone_id, &stale.change("DELETE")).await;
    assert_eq!(
        refused.status, 400,
        "expected HTTP 400 for the stale delete, got {} with body {}",
        refused.status, refused.body
    );
    let held = held_at(&router, &zone_id, POOL).await;
    assert_eq!(
        held.len(),
        2,
        "both members must survive the refused delete, got {held:?}"
    );

    let removed = submit(&router, &zone_id, &north.change("DELETE")).await;
    assert_eq!(
        removed.status, 200,
        "expected 200 for the delete that restates the member, got {} with body {}",
        removed.status, removed.body
    );
    let held = held_at(&router, &zone_id, POOL).await;
    assert_eq!(
        held.len(),
        1,
        "exactly the named member must be gone, got {held:?}"
    );
    assert!(
        held[0].contains("<SetIdentifier>south</SetIdentifier>"),
        "the sibling that was not named must remain, got {held:?}"
    );
}

/// `CreateResourceRecordSetProtections` for one (name, type) pair, with an optional comment.
async fn protect(
    router: &MultiServiceRouter,
    zone_id: &str,
    record_name: &str,
    rr_type: &str,
    comment: Option<&str>,
) -> Reply {
    let comment = comment
        .map(|text| format!("<Comment>{text}</Comment>"))
        .unwrap_or_default();
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrsetprotection"),
        &format!(
            "<CreateResourceRecordSetProtectionsRequest \
             xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\"><Protections>\
             <ResourceRecordSetProtectionConfig><RecordName>{record_name}</RecordName>\
             <RecordType>{rr_type}</RecordType>{comment}\
             </ResourceRecordSetProtectionConfig></Protections>\
             </CreateResourceRecordSetProtectionsRequest>"
        ),
    )
    .await
}

#[tokio::test]
async fn an_upsert_that_restates_a_protected_record_set_is_served_and_changes_nothing() {
    // The rule: a protection rejects a request that CREATES, UPDATES or DELETES the record
    // sets it pins — and an UPSERT restating the stored record set does none of the three,
    // so it is served and the record set is left as it stands. The rows differ along the
    // record type, the number of values and the routing policy of the protected set.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "value-match-protection").await;

    // (case, the protected record set, the protection's comment)
    let rows: &[(&str, Rrset, Option<&str>)] = &[
        (
            "a protected MX set",
            Rrset {
                name: "mail.value-match.example.com",
                rr_type: "MX",
                identifier: None,
                routing: "",
                ttl: 300,
                values: &["10 mx1.value-match.example.net."],
            },
            Some("mail routing"),
        ),
        (
            "a protected TXT set of two values, with no comment",
            Rrset {
                name: "note.value-match.example.com",
                rr_type: "TXT",
                identifier: None,
                routing: "",
                ttl: 60,
                values: &["\"first\"", "\"second\""],
            },
            None,
        ),
        (
            "a protected weighted member",
            Rrset {
                name: "guard.value-match.example.com",
                rr_type: "A",
                identifier: Some("blue"),
                routing: "<Weight>10</Weight>",
                ttl: 30,
                values: &["192.0.2.30"],
            },
            Some("reviewed pool"),
        ),
    ];

    for (case, record, comment) in rows {
        let seeded = submit(&router, &zone_id, &record.change("CREATE")).await;
        assert_eq!(
            seeded.status, 200,
            "case {case:?}: expected 200 seeding the record set, got {} with body {}",
            seeded.status, seeded.body
        );
        let protected = protect(&router, &zone_id, record.name, record.rr_type, *comment).await;
        assert_eq!(
            protected.status, 200,
            "case {case:?}: expected 200 creating the protection, got {} with body {}",
            protected.status, protected.body
        );
        let before = held_at(&router, &zone_id, record.name).await;

        // The UNCHANGED upsert is served, and the record set is exactly what it was.
        let served = submit(&router, &zone_id, &record.change("UPSERT")).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected 200 for an UPSERT restating the protected record set, \
             got {} with body {}",
            served.status, served.body
        );
        let status = served.first("ChangeInfo/Status").unwrap_or_default();
        assert!(
            matches!(status, "PENDING" | "INSYNC"),
            "case {case:?}: expected the change reported PENDING or INSYNC, got {status:?} \
             with body {}",
            served.body
        );
        let after = held_at(&router, &zone_id, record.name).await;
        assert_eq!(
            after, before,
            "case {case:?}: the served UPSERT must leave the record set as it was"
        );

        // An UPSERT that ALTERS the protected record set is refused, which is what makes
        // the one above about the values rather than about the protection being absent.
        let altered = Rrset {
            ttl: record.ttl + 1,
            ..*record
        };
        let refused = submit(&router, &zone_id, &altered.change("UPSERT")).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 for an UPSERT that alters the protected record \
             set, got {} with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidChangeBatch",
            "case {case:?}: expected InvalidChangeBatch, got {:?} with body {}",
            refused.error_code(),
            refused.body
        );
        let identifier = record
            .identifier
            .map(|id| format!(", SetIdentifier {id}"))
            .unwrap_or_default();
        let comment_clause = comment
            .map(|text| format!(" Protection comment: \"{text}\"."))
            .unwrap_or_default();
        let expected = format!(
            "[RRSet with DNS name {}., type {}{identifier} is protected and cannot be \
             changed.{comment_clause} Call DeleteResourceRecordSetProtections for this record \
             set before changing it.]",
            record.name.trim_end_matches('.'),
            record.rr_type
        );
        let got = message_of(&refused, case);
        assert_eq!(
            got, expected,
            "case {case:?}: expected the refusal {expected:?}, got {got:?}"
        );
        let after = held_at(&router, &zone_id, record.name).await;
        assert_eq!(
            after, before,
            "case {case:?}: the refused UPSERT must leave the record set as it was"
        );
    }
}

#[tokio::test]
async fn an_upsert_of_a_protected_apex_record_of_the_zone_is_refused_however_it_restates_it() {
    // Where the no-op rule STOPS: the `SOA` and `NS` record sets at the zone's own apex are
    // the service's — `DeleteHostedZone` calls them "the default SOA and NS records" and the
    // create writes them with the zone — so an UPSERT of one rewrites the zone's own
    // authority data whatever values it carries, which is a change the protection on that
    // name and type rejects. The rows span the two record types the apex holds for the zone
    // and the spellings of the apex.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "value-match-apex").await;

    // The zone's own apex records, as the listing reports them: the values and TTL an
    // "identical" UPSERT would restate.
    let listed = call(
        &router,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        "",
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListResourceRecordSets, got {} with body {}",
        listed.status, listed.body
    );

    for rr_type in ["SOA", "NS"] {
        let block = listed
            .body
            .split("<ResourceRecordSet>")
            .skip(1)
            .find(|block| {
                block.contains(&format!("<Name>{APEX}</Name>"))
                    && block.contains(&format!("<Type>{rr_type}</Type>"))
            })
            .unwrap_or_else(|| {
                panic!("the zone must hold its own apex {rr_type}; body {}", listed.body)
            });
        let records = block
            .split("<ResourceRecords>")
            .nth(1)
            .and_then(|rest| rest.split("</ResourceRecords>").next())
            .unwrap_or_else(|| panic!("the apex {rr_type} must carry its values; block {block:?}"));
        let ttl = block
            .split("<TTL>")
            .nth(1)
            .and_then(|rest| rest.split("</TTL>").next())
            .unwrap_or_else(|| panic!("the apex {rr_type} must carry its TTL; block {block:?}"));

        let protected = protect(&router, &zone_id, ZONE, rr_type, Some("apex records")).await;
        assert_eq!(
            protected.status, 200,
            "expected 200 protecting the apex {rr_type}, got {} with body {}",
            protected.status, protected.body
        );

        for spelling in [ZONE, APEX] {
            let case = format!("an UPSERT of the protected apex {rr_type} spelled {spelling:?}");
            let change = format!(
                "<Change><Action>UPSERT</Action><ResourceRecordSet><Name>{spelling}</Name>\
                 <Type>{rr_type}</Type><TTL>{ttl}</TTL><ResourceRecords>{records}\
                 </ResourceRecords></ResourceRecordSet></Change>"
            );
            let refused = submit(&router, &zone_id, &change).await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected HTTP 400, got {} with body {}",
                refused.status, refused.body
            );
            let expected = format!(
                "[RRSet with DNS name {APEX}, type {rr_type} is protected and cannot be changed. \
                 Protection comment: \"apex records\". Call DeleteResourceRecordSetProtections \
                 for this record set before changing it.]"
            );
            let got = message_of(&refused, &case);
            assert_eq!(
                got, expected,
                "case {case:?}: expected the refusal {expected:?}, got {got:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_protection_refusal_names_each_blocked_member_by_its_set_identifier() {
    // The rule: a protection pins a NAME AND TYPE, so a batch may be blocked over several
    // members of one protected group — and each blocked change is named by the identifier
    // that tells it from its siblings, so the sentences are distinguishable.
    let router = router();
    let zone_id = create_zone_ok(&router, ZONE, "value-match-protection-group").await;
    let blue = Rrset {
        name: "members.value-match.example.com",
        rr_type: "A",
        identifier: Some("blue"),
        routing: "<Weight>10</Weight>",
        ttl: 60,
        values: &["192.0.2.40"],
    };
    let green = Rrset {
        identifier: Some("green"),
        routing: "<Weight>20</Weight>",
        values: &["192.0.2.41"],
        ..blue
    };
    let seeded = submit(
        &router,
        &zone_id,
        &format!("{}{}", blue.change("CREATE"), green.change("CREATE")),
    )
    .await;
    assert_eq!(
        seeded.status, 200,
        "expected 200 seeding the weighted group, got {} with body {}",
        seeded.status, seeded.body
    );
    let protected = protect(&router, &zone_id, blue.name, blue.rr_type, None).await;
    assert_eq!(
        protected.status, 200,
        "expected 200 creating the protection, got {} with body {}",
        protected.status, protected.body
    );

    // Both changes ALTER their member (each carries another weight), so both are blocked.
    let altered_blue = Rrset {
        routing: "<Weight>11</Weight>",
        ..blue
    };
    let altered_green = Rrset {
        routing: "<Weight>21</Weight>",
        ..green
    };
    let refused = submit(
        &router,
        &zone_id,
        &format!(
            "{}{}",
            altered_blue.change("UPSERT"),
            altered_green.change("UPSERT")
        ),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "expected HTTP 400 for the batch over two protected members, got {} with body {}",
        refused.status, refused.body
    );
    let blocked = |identifier: &str| {
        format!(
            "RRSet with DNS name {}., type A, SetIdentifier {identifier} is protected and cannot \
             be changed. Call DeleteResourceRecordSetProtections for this record set before \
             changing it.",
            blue.name.trim_end_matches('.')
        )
    };
    let expected = format!("[{}, {}]", blocked("blue"), blocked("green"));
    let got = message_of(&refused, "two protected members in one batch");
    assert_eq!(
        got, expected,
        "expected the refusal {expected:?}, got {got:?}"
    );
}
