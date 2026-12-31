// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of ONE rule about the `ALIAS_TARGET_CHECK` guardrail: what an alias
//! points to is a NAME AND TYPE, not one record set, so the guardrail refuses only the delete
//! that would leave that name and type with NO record set at all.
//!
//! `ChangeGuardrail$Name` states what the guardrail does — "this guardrail rejects deleting a
//! record that an alias record in the same hosted zone points to" — and an alias routes to
//! "the value of the `Name` element for a resource record set in the current hosted zone"
//! (`AliasTarget$DNSName`). Several record sets may answer at one name and type, told apart
//! by their `SetIdentifier`, which "differentiates among multiple resource record sets that
//! have the same combination of name and type" — so removing one member of a group an alias
//! fronts leaves the alias still routing to the name, and is served; removing the LAST member
//! is what the guardrail refuses, and the refusal names the blocked record set by its own
//! set identifier as well as by its name and type, so a client can tell WHICH member of the
//! group blocked the batch.
//!
//! The rows span what the rule generalises over: the size of the group the alias fronts (two
//! members and three), the order the members are removed in, the record type the alias and
//! its target carry, and the three ways the delete can be unblocked (the alias removed first,
//! the alias and the member removed in ONE batch, the guardrail turned off).
//!
//! Every test drives the service through the real router, using the same harness the sibling
//! guardrail suites use.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::{
    CHANGE_GUARDRAIL_DISABLED, CHANGE_GUARDRAIL_ENABLED, HOSTED_ZONE_TIER_ADVANCED,
};

use crate::hosted_zone_change_guardrails::{guardrails_block, update_guardrails};
use crate::hosted_zone_records::{call, change_batch_body, create_zone_body, router, Reply};
use crate::refusal_message_rules::message_of;

/// The guardrail under test.
const ALIAS_TARGET_CHECK: &str = "ALIAS_TARGET_CHECK";

/// The zone every row below writes its record sets in.
const ZONE: &str = "alias-members.example.net";

/// The canonical apex of [`ZONE`].
const APEX: &str = "alias-members.example.net.";

/// A zone in the tier that carries [`ALIAS_TARGET_CHECK`], with that guardrail turned on.
async fn guarded_zone(router: &MultiServiceRouter, reference: &str) -> String {
    let created = call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(
            ZONE,
            reference,
            &format!(
                "<HostedZoneConfig><HostedZoneTier>{HOSTED_ZONE_TIER_ADVANCED}</HostedZoneTier>\
                 </HostedZoneConfig>{}",
                guardrails_block(&[(ALIAS_TARGET_CHECK, CHANGE_GUARDRAIL_ENABLED)])
            ),
        ),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateHostedZone, got {} with body {}",
        created.status, created.body
    );
    created
        .first("HostedZone/Id")
        .unwrap_or_else(|| panic!("the create must answer the zone's Id; body {}", created.body))
        .trim_start_matches("/hostedzone/")
        .to_string()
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

/// A `<Change>` over one member of the weighted group at `name`.
fn member_change(
    action: &str,
    name: &str,
    rr_type: &str,
    identifier: &str,
    weight: i64,
    value: &str,
) -> String {
    format!(
        "<Change><Action>{action}</Action><ResourceRecordSet><Name>{name}</Name>\
         <Type>{rr_type}</Type><SetIdentifier>{identifier}</SetIdentifier>\
         <Weight>{weight}</Weight><TTL>60</TTL><ResourceRecords>\
         <ResourceRecord><Value>{value}</Value></ResourceRecord></ResourceRecords>\
         </ResourceRecordSet></Change>"
    )
}

/// A `<Change>` over the alias record set at `name` that routes to `target` in the same zone.
fn alias_change(action: &str, name: &str, rr_type: &str, zone_id: &str, target: &str) -> String {
    format!(
        "<Change><Action>{action}</Action><ResourceRecordSet><Name>{name}</Name>\
         <Type>{rr_type}</Type><AliasTarget><HostedZoneId>{zone_id}</HostedZoneId>\
         <DNSName>{target}</DNSName>\
         <EvaluateTargetHealth>false</EvaluateTargetHealth></AliasTarget>\
         </ResourceRecordSet></Change>"
    )
}

/// How the guardrail words the refusal of the delete that would leave the alias routing
/// nowhere: the blocked record set — its name, its type and, for a member of a group, its set
/// identifier — the guardrail that refused it, and the three ways to unblock it.
fn refusal(name: &str, rr_type: &str, identifier: Option<&str>, alias: &str) -> String {
    let identifier = identifier
        .map(|id| format!(", SetIdentifier {id}"))
        .unwrap_or_default();
    format!(
        "[RRSet with DNS name {name}, type {rr_type}{identifier}. {ALIAS_TARGET_CHECK}: The \
         requested change cannot be completed because it would delete a record that is still \
         referenced by alias record '{alias}'. Remove or retarget the referencing alias \
         record(s), or delete them in the same batch, before deleting this record.]"
    )
}

/// One group of weighted members an alias fronts: the labels of its members and the type the
/// group and the alias carry.
struct Group {
    case: &'static str,
    /// The label the group stands at, inside [`ZONE`].
    label: &'static str,
    /// The label the alias record set stands at.
    alias_label: &'static str,
    rr_type: &'static str,
    /// The members, as `(set identifier, weight, value)`, in the order the test removes them.
    members: &'static [(&'static str, i64, &'static str)],
}

/// The groups the table spans: two members and three, over an `A` and an `AAAA` alias.
const GROUPS: &[Group] = &[
    Group {
        case: "a two-member weighted pool behind an A alias",
        label: "pool",
        alias_label: "front",
        rr_type: "A",
        members: &[("blue", 10, "192.0.2.10"), ("green", 20, "192.0.2.11")],
    },
    Group {
        case: "a three-member weighted pool behind an AAAA alias",
        label: "pool6",
        alias_label: "front6",
        rr_type: "AAAA",
        members: &[
            ("one", 1, "2001:db8::1"),
            ("two", 2, "2001:db8::2"),
            ("three", 3, "2001:db8::3"),
        ],
    },
];

#[tokio::test]
async fn deleting_all_but_the_last_member_of_an_aliased_group_is_served() {
    // The rule: the alias still routes to the name while ANY record set of that name and type
    // survives, so every delete but the last one is served — and the last is refused, naming
    // the member that blocked it.
    let router = router();
    let zone_id = guarded_zone(&router, "alias-members-groups").await;
    for group in GROUPS {
        let case = group.case;
        let name = format!("{}.{ZONE}", group.label);
        let alias = format!("{}.{ZONE}", group.alias_label);
        let seeded: String = group
            .members
            .iter()
            .map(|(identifier, weight, value)| {
                member_change("CREATE", &name, group.rr_type, identifier, *weight, value)
            })
            .chain(std::iter::once(alias_change(
                "CREATE",
                &alias,
                group.rr_type,
                &zone_id,
                &name,
            )))
            .collect();
        let written = submit(&router, &zone_id, &seeded).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: expected 200 seeding the group and its alias, got {} with body {}",
            written.status, written.body
        );

        // Every member but the last: the delete is SERVED, a sibling remaining.
        let (last, shrinking) = group
            .members
            .split_last()
            .unwrap_or_else(|| panic!("case {case:?}: a group has at least one member"));
        for (identifier, weight, value) in shrinking {
            let served = submit(
                &router,
                &zone_id,
                &member_change("DELETE", &name, group.rr_type, identifier, *weight, value),
            )
            .await;
            assert_eq!(
                served.status, 200,
                "case {case:?}: deleting the member {identifier:?} leaves a sibling the alias \
                 still routes to, so it is served; got {} with body {}",
                served.status, served.body
            );
        }

        // The LAST member: the delete is refused, and the refusal names that member.
        let (identifier, weight, value) = last;
        let refused = submit(
            &router,
            &zone_id,
            &member_change("DELETE", &name, group.rr_type, identifier, *weight, value),
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: deleting the last member leaves the alias routing nowhere, so it is \
             refused; got {} with body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "InvalidChangeBatch",
            "case {case:?}: expected InvalidChangeBatch, got {:?} with body {}",
            refused.error_code(),
            refused.body
        );
        let expected = refusal(
            &format!("{}.{APEX}", group.label),
            group.rr_type,
            Some(identifier),
            &format!("{}.{APEX}", group.alias_label),
        );
        let got = message_of(&refused, case);
        assert_eq!(
            got, expected,
            "case {case:?}: expected the refusal {expected:?}, got {got:?}"
        );

        // The remedies the sentence names are served: the member and the alias removed in ONE
        // batch.
        let together = submit(
            &router,
            &zone_id,
            &format!(
                "{}{}",
                alias_change("DELETE", &alias, group.rr_type, &zone_id, &name),
                member_change("DELETE", &name, group.rr_type, identifier, *weight, value),
            ),
        )
        .await;
        assert_eq!(
            together.status, 200,
            "case {case:?}: deleting the alias in the same batch is served, got {} with body {}",
            together.status, together.body
        );
    }
}

#[tokio::test]
async fn the_simple_record_set_an_alias_fronts_is_still_refused_without_a_set_identifier() {
    // Where the SetIdentifier clause stops: a record set that carries no identifier is named
    // by its name and type alone, there being nothing else to tell it from — and turning the
    // guardrail off is the other remedy, which is what makes the refusal the guardrail's.
    let router = router();
    let zone_id = guarded_zone(&router, "alias-members-simple").await;
    let name = format!("origin.{ZONE}");
    let alias = format!("www.{ZONE}");
    let seeded = format!(
        "<Change><Action>CREATE</Action><ResourceRecordSet><Name>{name}</Name><Type>A</Type>\
         <TTL>60</TTL><ResourceRecords><ResourceRecord><Value>192.0.2.20</Value>\
         </ResourceRecord></ResourceRecords></ResourceRecordSet></Change>{}",
        alias_change("CREATE", &alias, "A", &zone_id, &name)
    );
    let written = submit(&router, &zone_id, &seeded).await;
    assert_eq!(
        written.status, 200,
        "expected 200 seeding the record set and its alias, got {} with body {}",
        written.status, written.body
    );

    let delete = format!(
        "<Change><Action>DELETE</Action><ResourceRecordSet><Name>{name}</Name><Type>A</Type>\
         <TTL>60</TTL><ResourceRecords><ResourceRecord><Value>192.0.2.20</Value>\
         </ResourceRecord></ResourceRecords></ResourceRecordSet></Change>"
    );
    let refused = submit(&router, &zone_id, &delete).await;
    assert_eq!(
        refused.status, 400,
        "expected HTTP 400 deleting the record set the alias fronts, got {} with body {}",
        refused.status, refused.body
    );
    let expected = refusal(
        &format!("origin.{APEX}"),
        "A",
        None,
        &format!("www.{APEX}"),
    );
    let got = message_of(&refused, "the simple record set an alias fronts");
    assert_eq!(
        got, expected,
        "expected the refusal {expected:?}, got {got:?}"
    );

    // Turned OFF, the same delete is served: what refused it is the guardrail.
    let turned_off = update_guardrails(
        &router,
        &zone_id,
        &[(ALIAS_TARGET_CHECK, CHANGE_GUARDRAIL_DISABLED)],
    )
    .await;
    assert_eq!(
        turned_off.status, 200,
        "expected 200 turning the guardrail off, got {} with body {}",
        turned_off.status, turned_off.body
    );
    let served = submit(&router, &zone_id, &delete).await;
    assert_eq!(
        served.status, 200,
        "expected 200 for the same delete with the guardrail off, got {} with body {}",
        served.status, served.body
    );
}
