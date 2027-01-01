// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `DisassociateIpamByoasn`, driven over `ec2Query` (README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! The rule under test: removing the association between an ASN the account has brought to IPAM
//! and one of its BYOIP address ranges STARTS that removal rather than completing it — the
//! association is answered in the non-terminal `pending-disassociation` state with the clock
//! owing it `disassociated`, on the range where `DescribeByoipCidrs` reports it, and no other
//! association of that range is touched.
//!
//! The refusals, which are the other end of `AssociateIpamByoasn`'s: an address range IPAM does
//! not manage is `InvalidCidr.NotFound`, an ASN the account has not brought to IPAM is
//! `InvalidAsn.NotFound`, a pair the account holds no association between is
//! `InvalidAsn.NotAssociated`, a value that is no ASN or no address range at all is refused
//! before anything is looked up, and a `DryRun` request writes nothing — none of them a server
//! fault.
//!
//! Each table row is a distinct input along what the rule generalises over: the ASN's width,
//! which address family and prefix length the range has, whether the `Cidr` is written in
//! canonical form, and which `AsnAssociationState` the existing association sits in. The ASNs are
//! from the blocks RFC 5398 sets aside for documentation and the ranges from RFC 5737, RFC 3849
//! and the RFC 2544 benchmarking block, so no row names an ASN or a range that belongs to
//! anybody.
//!
//! The store is seeded directly, as `ipam_byoasn_associations` seeds its own: these rows need an
//! ASN sitting in a chosen `AsnState` and an association sitting in a chosen
//! `AsnAssociationState`, and `ProvisionIpamByoasn` — the operation that brings an ASN to IPAM —
//! is still a scaffold, so the API has no path to either.

use std::time::Instant;

use ec2::ops::types::ASN_ASSOCIATION_STATE_VALUES;
use ec2::state::{
    BYOIP_CIDR_STATE_PROVISIONED, ByoasnRecord, ByoipCidrRecord,
    ComAmazonawsEc2Amazonec2State as Ec2State, canonical_byoip_cidr,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{POLL_INTERVAL, call, element, emulator, error_code, poll_deadline};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The IPAM pool a seeded range is managed by — `ByoipCidr$IpamPoolId` is what says IPAM manages
/// a range.
const POOL_ID: &str = "ipam-pool-00000000000000001";

/// The IPAM a seeded ASN was brought to (`Byoasn$IpamId`).
const IPAM_ID: &str = "ipam-00000000000000001";

/// The `AsnState` of an ASN IPAM has finished bringing to the account.
const PROVISIONED: &str = "provisioned";

/// The `AsnAssociationState` an association in force sits in, the one a removal answers with, and
/// the one the clock then owes it. Spelled out here rather than imported, so the service cannot
/// make this suite pass by agreeing with itself.
const ASSOCIATED: &str = "associated";
const PENDING_DISASSOCIATION: &str = "pending-disassociation";
const DISASSOCIATED: &str = "disassociated";

/// EC2's code for an address range the request named that IPAM does not manage.
const CIDR_NOT_FOUND: &str = "InvalidCidr.NotFound";

/// EC2's code for an ASN the account has not brought to IPAM.
const BYOASN_NOT_FOUND: &str = "InvalidAsn.NotFound";

/// EC2's code for a pair the account holds no association between.
const NOT_ASSOCIATED: &str = "InvalidAsn.NotAssociated";

/// EC2's code for a parameter value the service cannot read, and for one left empty.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";
const MISSING_PARAMETER: &str = "MissingParameter";

/// EC2's code for a `DryRun` request that would otherwise have been served, and the status this
/// emulator answers it with.
const DRY_RUN_OPERATION: &str = "DryRunOperation";
const DRY_RUN_STATUS: u16 = 412;

/// A `(key, value)` request parameter.
fn p(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// One `DisassociateIpamByoasn` call for `asn` and `cidr`, with `extra` form fields.
async fn disassociate(
    router: &MultiServiceRouter,
    asn: &str,
    cidr: &str,
    extra: &[(String, String)],
) -> (u16, String) {
    let mut params = vec![p("Asn", asn), p("Cidr", cidr)];
    params.extend(extra.iter().cloned());
    call(router, REGION, "DisassociateIpamByoasn", &params).await
}

/// Seed one BYOIP range the account holds, managed by IPAM when `in_ipam`, and answer its
/// canonical CIDR.
fn seed_range(engine: &engine::InMemoryEngine, cidr: &str, in_ipam: bool) -> String {
    let mut record = ByoipCidrRecord::in_state(cidr, BYOIP_CIDR_STATE_PROVISIONED);
    if in_ipam {
        record.byoip_cidr.ipam_pool_id = Some(POOL_ID.to_string());
    }
    assert!(
        engine.state::<Ec2State>().lock().insert_byoip_cidr(record),
        "the store has room for the seeded range {cidr}"
    );
    canonical_byoip_cidr(cidr).unwrap_or_else(|_| panic!("{cidr} is an address range"))
}

/// Seed one ASN the account has brought to IPAM, sitting in `state`.
fn seed_asn(engine: &engine::InMemoryEngine, asn: &str, state: &str) {
    assert!(
        engine
            .state::<Ec2State>()
            .lock()
            .insert_byoasn(ByoasnRecord::in_state(asn, IPAM_ID, state)),
        "the store has room for the seeded ASN {asn}"
    );
}

/// Put `associations` — `(asn, state)` pairs — on the seeded range `cidr`.
fn seed_associations(engine: &engine::InMemoryEngine, cidr: &str, associations: &[(&str, &str)]) {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    let mut record = guard
        .byoip_cidrs
        .get(cidr)
        .cloned()
        .expect("the range was just seeded");
    record.byoip_cidr.asn_associations = Some(
        associations
            .iter()
            .map(|(asn, state)| ec2::ops::types::AsnAssociation {
                asn: Some((*asn).to_string()),
                cidr: Some(cidr.to_string()),
                state: Some((*state).to_string()),
                status_message: None,
            })
            .collect(),
    );
    assert!(
        guard.insert_byoip_cidr(record),
        "the seeded range {cidr} is already a key, so it must be stored"
    );
}

/// The `AsnAssociationState` the STORE holds for the pair, read straight out of it.
fn stored_state(engine: &engine::InMemoryEngine, cidr: &str, asn: &str) -> Option<String> {
    engine
        .state::<Ec2State>()
        .lock()
        .asn_association(cidr, asn)
        .and_then(|association| association.state.clone())
}

/// Every `(asn, state)` pair `DescribeByoipCidrs` REPORTS for the range — the reader
/// `AssociateIpamByoasn`'s own documentation points at.
async fn described_associations(
    case: &str,
    router: &MultiServiceRouter,
) -> Vec<(String, String)> {
    let (status, body) = call(
        router,
        REGION,
        "DescribeByoipCidrs",
        &[p("MaxResults", "100")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the describe to be served, got {status} with body {body}"
    );
    let document = roxmltree::Document::parse(&body)
        .unwrap_or_else(|error| panic!("case {case:?}: {body} is not XML: {error}"));
    document
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "asnAssociationSet")
        .flat_map(|set| set.children().filter(roxmltree::Node::is_element))
        .map(|item| {
            let text = |name: &str| {
                item.children()
                    .find(|child| child.is_element() && child.tag_name().name() == name)
                    .and_then(|child| child.text())
                    .unwrap_or_default()
                    .to_string()
            };
            (text("asn"), text("state"))
        })
        .collect()
}

/// Look again until the stored association reports `wanted`, or [`poll_deadline`] passes: what is
/// waited on is the STATE the report carries, never a span of time.
async fn poll_until_association_state(
    case: &str,
    router: &MultiServiceRouter,
    asn: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let reported = described_associations(case, router).await;
        if reported
            .iter()
            .any(|(held, state)| held == asn && state == wanted)
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the association of {asn} never reached {wanted:?}, last reported \
             {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The state words this suite asserts on are the model's own, so a row cannot pin a word the API
/// does not have.
#[test]
fn the_asserted_state_words_are_the_models_own() {
    for word in [ASSOCIATED, PENDING_DISASSOCIATION, DISASSOCIATED] {
        assert!(
            ASN_ASSOCIATION_STATE_VALUES.contains(&word),
            "expected {word:?} to be a member of the modelled catalog, which carries {catalog:?}",
            catalog = ASN_ASSOCIATION_STATE_VALUES
        );
    }
}

/// Removing an association answers it in `pending-disassociation`, the clock then owes it
/// `disassociated`, and no other association of the range is touched.
#[tokio::test]
async fn a_held_association_is_removed() {
    // `(case, the Asn, the Cidr as sent, the range the association is on, the state it sits in)`.
    // The ASNs are documentation ASNs of both widths; the ranges span both families, three prefix
    // lengths and a block written with its host bits set; and the association sits in each of the
    // two states a range still HOLDS one in.
    let rows: &[(&str, &str, &str, &str, &str)] = &[
        (
            "a 2-byte ASN, an ipv4 /24, an association in force",
            "64496",
            "192.0.2.0/24",
            "192.0.2.0/24",
            ASSOCIATED,
        ),
        (
            "an association still coming into force",
            "64511",
            "198.51.100.0/24",
            "198.51.100.0/24",
            "pending-association",
        ),
        (
            "a 4-byte ASN and an ipv6 /32",
            "65536",
            "2001:db8::/32",
            "2001:db8::/32",
            ASSOCIATED,
        ),
        (
            "a Cidr written with host bits set, over an ipv4 /15",
            "65551",
            "198.18.0.5/15",
            "198.18.0.0/15",
            ASSOCIATED,
        ),
    ];

    // The ASN every row keeps beside the one it removes, so each removal is checked to touch only
    // the pair it names.
    let control_asn = "64500";

    for (case, asn, sent, canonical, held) in rows {
        let (router, engine) = emulator();
        let stored_cidr = seed_range(&engine, sent, true);
        assert_eq!(
            stored_cidr, *canonical,
            "case {case:?}: the store keys {sent} under {canonical}, got {stored_cidr}"
        );
        seed_asn(&engine, asn, PROVISIONED);
        seed_asn(&engine, control_asn, PROVISIONED);
        seed_associations(
            &engine,
            canonical,
            &[(asn, held), (control_asn, ASSOCIATED)],
        );

        let (status, body) = disassociate(&router, asn, sent, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );
        assert_eq!(
            (
                element(&body, "asn").as_deref(),
                element(&body, "cidr").as_deref(),
                element(&body, "state").as_deref(),
            ),
            (Some(*asn), Some(*canonical), Some(PENDING_DISASSOCIATION)),
            "case {case:?}: the removal answers the pair in the transient state, got body {body}"
        );
        assert_eq!(
            stored_state(&engine, canonical, asn).as_deref(),
            Some(PENDING_DISASSOCIATION),
            "case {case:?}: the store holds the association in the state the call answered"
        );
        assert_eq!(
            stored_state(&engine, canonical, control_asn).as_deref(),
            Some(ASSOCIATED),
            "case {case:?}: the other association of the range is untouched"
        );

        poll_until_association_state(case, &router, asn, DISASSOCIATED).await;
        assert_eq!(
            stored_state(&engine, canonical, control_asn).as_deref(),
            Some(ASSOCIATED),
            "case {case:?}: the clock settles only the association that was removed"
        );
    }
}

/// What the removal refuses, and that it writes nothing when it does.
#[tokio::test]
async fn the_removal_refuses_what_it_cannot_end() {
    /// One refusal row: what the request names and the code it earns.
    struct Row {
        case: &'static str,
        asn: &'static str,
        cidr: &'static str,
        dry_run: bool,
        status: u16,
        code: &'static str,
    }
    // The range and the ASN every row is asserted against: a range IPAM manages holding an
    // association for one ASN, a range the account brought but never moved to IPAM, and a second
    // provisioned ASN the range holds no association for.
    const IN_IPAM: &str = "192.0.2.0/24";
    const OUTSIDE_IPAM: &str = "203.0.113.0/24";
    const ASSOCIATED_ASN: &str = "64496";
    const UNASSOCIATED_ASN: &str = "64497";

    let rows = [
        Row {
            case: "an address range IPAM does not manage",
            asn: ASSOCIATED_ASN,
            cidr: OUTSIDE_IPAM,
            dry_run: false,
            status: 400,
            code: CIDR_NOT_FOUND,
        },
        Row {
            case: "an address range the account never brought at all",
            asn: ASSOCIATED_ASN,
            cidr: "198.18.0.0/15",
            dry_run: false,
            status: 400,
            code: CIDR_NOT_FOUND,
        },
        Row {
            case: "an ASN the account has not brought to IPAM",
            asn: "65000",
            cidr: IN_IPAM,
            dry_run: false,
            status: 400,
            code: BYOASN_NOT_FOUND,
        },
        Row {
            case: "a pair the account holds no association between",
            asn: UNASSOCIATED_ASN,
            cidr: IN_IPAM,
            dry_run: false,
            status: 400,
            code: NOT_ASSOCIATED,
        },
        Row {
            case: "a value that is no ASN at all",
            asn: "sixty-four-thousand",
            cidr: IN_IPAM,
            dry_run: false,
            status: 400,
            code: INVALID_PARAMETER_VALUE,
        },
        Row {
            case: "an Asn left empty",
            asn: "",
            cidr: IN_IPAM,
            dry_run: false,
            status: 400,
            code: MISSING_PARAMETER,
        },
        Row {
            case: "a Cidr that is no address range at all",
            asn: ASSOCIATED_ASN,
            cidr: "not-a-range",
            dry_run: false,
            status: 400,
            code: INVALID_PARAMETER_VALUE,
        },
        Row {
            case: "a Cidr left empty",
            asn: ASSOCIATED_ASN,
            cidr: "",
            dry_run: false,
            status: 400,
            code: MISSING_PARAMETER,
        },
        Row {
            case: "a dry run of a removal that would have been served",
            asn: ASSOCIATED_ASN,
            cidr: IN_IPAM,
            dry_run: true,
            status: DRY_RUN_STATUS,
            code: DRY_RUN_OPERATION,
        },
    ];

    for row in rows {
        let case = row.case;
        let (router, engine) = emulator();
        seed_range(&engine, IN_IPAM, true);
        seed_range(&engine, OUTSIDE_IPAM, false);
        seed_asn(&engine, ASSOCIATED_ASN, PROVISIONED);
        seed_asn(&engine, UNASSOCIATED_ASN, PROVISIONED);
        seed_associations(&engine, IN_IPAM, &[(ASSOCIATED_ASN, ASSOCIATED)]);

        let extra: Vec<(String, String)> = if row.dry_run {
            vec![p("DryRun", "true")]
        } else {
            Vec::new()
        };
        let (status, body) = disassociate(&router, row.asn, row.cidr, &extra).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (row.status, row.code),
            "case {case:?}: expected HTTP {status} {code}, got {status_got} with body {body}",
            status = row.status,
            code = row.code,
            status_got = status
        );
        assert_eq!(
            stored_state(&engine, IN_IPAM, ASSOCIATED_ASN).as_deref(),
            Some(ASSOCIATED),
            "case {case:?}: a refused removal writes nothing"
        );
    }
}

/// A pair whose removal has already finished holds no association, so a second removal of it is
/// refused rather than served twice.
#[tokio::test]
async fn a_removal_that_has_finished_cannot_be_asked_again() {
    for (case, held) in [
        ("an association whose removal has finished", DISASSOCIATED),
        ("an association that never took", "failed-association"),
    ] {
        let (router, engine) = emulator();
        let cidr = seed_range(&engine, "192.0.2.0/24", true);
        seed_asn(&engine, "64496", PROVISIONED);
        seed_associations(&engine, &cidr, &[("64496", held)]);

        let (status, body) = disassociate(&router, "64496", &cidr, &[]).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, NOT_ASSOCIATED),
            "case {case:?}: expected HTTP 400 {NOT_ASSOCIATED}, got {status} with body {body}"
        );
        assert_eq!(
            stored_state(&engine, &cidr, "64496").as_deref(),
            Some(held),
            "case {case:?}: the refused removal leaves the association as it was"
        );
    }
}
