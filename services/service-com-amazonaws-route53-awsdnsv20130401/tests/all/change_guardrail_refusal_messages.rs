// SPDX-License-Identifier: CC0-1.0

//! What a Change Guardrail's `InvalidChangeBatch` refusal SAYS, and which delegations the
//! delegation-authority guardrail is about at all.
//!
//! Two rules, both read off the refusals Route 53 answers (the model carries the class alone —
//! `InvalidChangeBatch`, HTTP 400 on `ChangeResourceRecordSets`,
//! `smithy_query(query="operation",operation="ChangeResourceRecordSets")` — and never the
//! wording):
//!
//! RULE 1 — a guardrail's refusal names WHAT IS WRONG and WHAT TO DO ABOUT IT, with the
//! offending values taken from the request and the zone's own state. Each of the three
//! guardrails whose subject is the delegation data or an alias of the zone states its own two
//! halves:
//!
//! * `ALIAS_TARGET_CHECK` — the refusal QUOTES the referencing alias record set's name (the
//!   only place the service says which alias is blocking the delete) and closes with the
//!   remediation sentence;
//! * `NS_FORMAT_CHECK` — it states the valid-format grammar
//!   (`state::name_server_form::VALID_FORMATS`) and the resubmit sentence, which are the
//!   actionable content of a format refusal;
//! * `NS_DELEGATION_AUTHORITY_CHECK` — it lists the `NS` values the change SUBMITTED, in the
//!   order it submitted them, and closes with the sentence naming the delegation set to point
//!   at.
//!
//! RULE 2 — a name server is AUTHORITATIVE for a delegated name when it belongs to the
//! delegation set of a hosted zone that serves that name: the zone standing at the delegated
//! name itself, or the zone the record is published IN, whose own delegation set answers for
//! every name inside it. So publishing a child delegation inside a zone, pointed at that
//! zone's own `DelegationSet.NameServers`, is served; pointing it at ANOTHER zone's delegation
//! set is the refusal rule 1 words.
//!
//! The rows differ along what the rules generalise over: the record type an alias routes to
//! and the name it stands at, the shape of the malformed name-server value, how many values a
//! delegation carries, and how deep inside the zone the delegated name stands.
//!
//! The harness is the sibling hosted-zone suites' router, so every request goes through the
//! same wire a client's does.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::name_server_form::VALID_FORMATS;
use service_com_amazonaws_route53_awsdnsv20130401::state::{
    CHANGE_GUARDRAIL_ENABLED, HOSTED_ZONE_TIER_ADVANCED,
};

use crate::hosted_zone_records::{
    call, change_batch_body, create_zone_body, create_zone_ok, router, Reply,
};
use crate::vpc_associations::{bare_zone_id, get_zone};

/// The error class every refusal below carries (HTTP 400).
const INVALID_CHANGE_BATCH: &str = "InvalidChangeBatch";

/// A `<Change>` element writing or removing `values` at one name and type.
fn change_of(action: &str, name: &str, rr_type: &str, values: &[&str]) -> String {
    let records: String = values
        .iter()
        .map(|value| format!("<ResourceRecord><Value>{value}</Value></ResourceRecord>"))
        .collect();
    format!(
        "<Change><Action>{action}</Action><ResourceRecordSet><Name>{name}</Name>\
         <Type>{rr_type}</Type><TTL>300</TTL><ResourceRecords>{records}</ResourceRecords>\
         </ResourceRecordSet></Change>"
    )
}

/// A `<Change>` element over an ALIAS record set of `rr_type` routing to `target` inside
/// `zone_id`.
fn alias_change_of(action: &str, name: &str, rr_type: &str, zone_id: &str, target: &str) -> String {
    format!(
        "<Change><Action>{action}</Action><ResourceRecordSet><Name>{name}</Name>\
         <Type>{rr_type}</Type><AliasTarget><HostedZoneId>{zone_id}</HostedZoneId>\
         <DNSName>{target}</DNSName><EvaluateTargetHealth>false</EvaluateTargetHealth>\
         </AliasTarget></ResourceRecordSet></Change>"
    )
}

/// Submit a batch of already-rendered `<Change>` elements to one zone.
async fn submit(router: &MultiServiceRouter, zone_id: &str, changes: &str) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        &change_batch_body(changes, None),
    )
    .await
}

/// The name servers a hosted zone is delegated to, as its own read reports them.
async fn name_servers(router: &MultiServiceRouter, zone_id: &str) -> Vec<String> {
    let reply = get_zone(router, zone_id).await;
    let servers: Vec<String> = reply
        .all("NameServers/NameServer")
        .into_iter()
        .map(str::to_string)
        .collect();
    assert!(
        servers.len() >= 4,
        "a hosted-zone read reports the four name servers the zone is delegated to; body {}",
        reply.body
    );
    servers
}

/// The whole message one refused change is stated in: the bracketed per-change list Route 53
/// answers an `InvalidChangeBatch` with, around the clause the guardrail states.
fn refusal(name: &str, rr_type: &str, guardrail: &str, clause: &str) -> String {
    format!("[RRSet with DNS name {name}, type {rr_type}. {guardrail}: {clause}]")
}

/// Assert one reply is the refusal `expected`, whole.
fn assert_refused(case: &str, reply: &Reply, expected: &str) {
    let actual = reply.first("Error/Message").unwrap_or_default();
    assert_eq!(
        (reply.status, reply.error_code(), actual),
        (400, INVALID_CHANGE_BATCH, expected),
        "case {case:?}: expected {expected:?}, got {} / {:?} / {actual:?}",
        reply.status,
        reply.error_code()
    );
}

/// A zone in the tier that offers `ALIAS_TARGET_CHECK`, with that guardrail turned on.
async fn zone_guarding_alias_targets(
    router: &MultiServiceRouter,
    apex: &str,
    reference: &str,
) -> String {
    let created = call(
        router,
        "POST",
        "/2013-04-01/hostedzone",
        &create_zone_body(
            apex,
            reference,
            &format!(
                "<HostedZoneConfig><HostedZoneTier>{HOSTED_ZONE_TIER_ADVANCED}</HostedZoneTier>\
                 </HostedZoneConfig><ChangeGuardrails><ChangeGuardrail>\
                 <Name>ALIAS_TARGET_CHECK</Name><Status>{CHANGE_GUARDRAIL_ENABLED}</Status>\
                 </ChangeGuardrail></ChangeGuardrails>"
            ),
        ),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateHostedZone, got {} with body {}",
        created.status, created.body
    );
    bare_zone_id(&created)
}

#[tokio::test]
async fn the_alias_target_refusal_quotes_the_alias_that_blocks_the_delete() {
    // RULE 1 over `ALIAS_TARGET_CHECK`: the refusal names the record set being deleted AND the
    // alias record set still routing to it, and closes with the remediation sentence. The rows
    // differ along the type the alias and its target carry and the names they stand at, which
    // is what the message interpolates.
    let router = router();
    let apex = "alias-refusal.example.net";
    let zone = zone_guarding_alias_targets(&router, apex, "alias-refusal-messages").await;

    // (case, the record type, the target's label, the alias's label, the target's value)
    let rows: [(&str, &str, &str, &str, &str); 3] = [
        ("an A target one alias routes to", "A", "origin", "www", "192.0.2.21"),
        (
            "an AAAA target one alias routes to",
            "AAAA",
            "origin6",
            "www6",
            "2001:db8::21",
        ),
        (
            "a target under a deeper name",
            "A",
            "eu.origin.edge",
            "shop",
            "192.0.2.23",
        ),
    ];
    for (case, rr_type, target_label, alias_label, value) in rows {
        let target = format!("{target_label}.{apex}");
        let alias = format!("{alias_label}.{apex}");
        let seeded = submit(
            &router,
            &zone,
            &format!(
                "{}{}",
                change_of("CREATE", &target, rr_type, &[value]),
                alias_change_of("CREATE", &alias, rr_type, &zone, &target),
            ),
        )
        .await;
        assert_eq!(
            seeded.status, 200,
            "case {case:?}: expected 200 seeding the zone, got {} with body {}",
            seeded.status, seeded.body
        );

        let refused = submit(&router, &zone, &change_of("DELETE", &target, rr_type, &[value])).await;
        assert_refused(
            case,
            &refused,
            &refusal(
                &format!("{target}."),
                rr_type,
                "ALIAS_TARGET_CHECK",
                &format!(
                    "The requested change cannot be completed because it would delete a record \
                     that is still referenced by alias record '{alias}.'. Remove or retarget the \
                     referencing alias record(s), or delete them in the same batch, before \
                     deleting this record."
                ),
            ),
        );

        // The remediation the sentence names is served, which is what makes it remediation.
        let together = submit(
            &router,
            &zone,
            &format!(
                "{}{}",
                alias_change_of("DELETE", &alias, rr_type, &zone, &target),
                change_of("DELETE", &target, rr_type, &[value]),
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
async fn the_ns_format_refusal_states_the_valid_formats_and_the_resubmit_sentence() {
    // RULE 1 over `NS_FORMAT_CHECK`: the refusal quotes the offending value and states the
    // grammar Route 53 publishes its name servers under, then what to do about it. The rows
    // differ along HOW the value breaks that grammar, and none of them is the value the
    // recorded refusal happens to carry alone.
    let router = router();
    let apex = "ns-format-refusal.example.com";
    let zone = create_zone_ok(&router, apex, "ns-format-refusal-messages").await;

    // (case, the offending NS value)
    let rows: [(&str, &str); 4] = [
        ("a host label that is not numbered", "nsone.awsdns-00.com."),
        ("a namespace label that is not numbered", "ns-1.awsdns-xx.com."),
        ("a namespace label with no number at all", "ns-1.awsdns.net."),
        (
            "a longer name standing under the namespace",
            "ns-1234.awsdns-56.org.example.com.",
        ),
    ];
    for (index, (case, value)) in rows.into_iter().enumerate() {
        let name = format!("sub{index}.{apex}");
        let refused = submit(&router, &zone, &change_of("CREATE", &name, "NS", &[value])).await;
        assert_refused(
            case,
            &refused,
            &refusal(
                &format!("{name}."),
                "NS",
                "NS_FORMAT_CHECK",
                &format!(
                    "The NS record value '{value}' looks like a Route 53 nameserver name with a \
                     format error. Valid formats: {VALID_FORMATS}. Resubmit with a Route 53 \
                     nameserver in the valid format."
                ),
            ),
        );
    }
}

#[tokio::test]
async fn the_delegation_authority_refusal_lists_the_submitted_nameservers() {
    // RULE 1 over `NS_DELEGATION_AUTHORITY_CHECK`: the refusal lists the values the change
    // submitted, in request order, and closes with the sentence naming the delegation set to
    // point at. RULE 2 is the other half of the same table: the zone's OWN delegation set is
    // authoritative for a name inside it, so the same change pointed there is served.
    let router = router();
    let apex = "delegation-refusal.example.com";
    let parent = create_zone_ok(&router, apex, "delegation-refusal-parent").await;
    // Another zone, whose own delegation set hosts ITS name and nothing of the parent's.
    let foreign = create_zone_ok(&router, "elsewhere.example.org", "delegation-refusal-foreign")
        .await;
    let theirs = name_servers(&router, &foreign).await;
    let ours = name_servers(&router, &parent).await;

    // (case, how many of the foreign name servers the change submits)
    let counts: [(&str, usize); 3] = [
        ("one foreign name server", 1),
        ("two of them", 2),
        ("the whole foreign delegation set", 4),
    ];
    for (index, (case, count)) in counts.into_iter().enumerate() {
        let values: Vec<&str> = theirs.iter().take(count).map(String::as_str).collect();
        let name = format!("stray{index}.{apex}");
        let refused = submit(&router, &parent, &change_of("CREATE", &name, "NS", &values)).await;
        assert_refused(
            case,
            &refused,
            &refusal(
                &format!("{name}."),
                "NS",
                "NS_DELEGATION_AUTHORITY_CHECK",
                &format!(
                    "The NS record delegates to Route 53 nameserver value(s) [{}], one or more \
                     of which are not authoritative for this domain. Verify the delegation set \
                     and point the delegation at the Route 53 nameservers assigned to the child \
                     hosted zone.",
                    values.join(", ")
                ),
            ),
        );
    }

    // RULE 2: a child delegation inside the zone, pointed at the zone's OWN delegation set, is
    // a delegation to name servers that DO host the name — at any depth inside the zone.
    let own: Vec<&str> = ours.iter().map(String::as_str).collect();
    for (case, label) in [
        ("a child of the apex", "child"),
        ("a name two labels in", "deep.child"),
    ] {
        let name = format!("{label}.{apex}");
        let served = submit(&router, &parent, &change_of("CREATE", &name, "NS", &own)).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: a delegation to the zone's own name servers is served, got {} with \
             body {}",
            served.status, served.body
        );
    }

    // And the zone whose delegation set it IS may delegate its own name to it, which is the
    // other zone that serves the delegated name.
    let delegated = format!("served.{apex}");
    let child = create_zone_ok(&router, &delegated, "delegation-refusal-child").await;
    let childs: Vec<String> = name_servers(&router, &child).await;
    let childs: Vec<&str> = childs.iter().map(String::as_str).collect();
    let served = submit(
        &router,
        &parent,
        &change_of("CREATE", &delegated, "NS", &childs),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "a delegation to the child zone's own name servers is served, got {} with body {}",
        served.status, served.body
    );
}
