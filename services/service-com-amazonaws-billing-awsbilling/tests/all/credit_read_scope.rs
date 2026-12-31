// SPDX-License-Identifier: CC0-1.0

//! Which credits a `GetCredits` read is scoped to, end to end over the awsJson1_0
//! wire.
//!
//! The RULE, and the one these assertions pin: the scope of a credit read is
//! decided per request by whether the WIDENING is in effect. With it — the flag
//! set by a caller that pays the consolidated billing family's bill — the answer
//! is the credits of that family's accounts, the payer's own and its members',
//! whichever account the request names, and nothing beyond the family. Without
//! it, ownership alone decides: the answer is exactly the credits the named
//! account owns, whether or not the store holds a family record for that account.
//!
//! From `smithy_query(query="doc",shape="GetCreditsRequest",member="payerAccountFlag")`:
//! "When true and the caller is the management account, the response aggregates
//! credits across the entire consolidated billing family. When false or omitted,
//! returns only credits for the specified accountId."
//!
//! The table spans what the rule generalises over: the family standing of the
//! account asked about (the payer itself, a member, and accounts the store holds
//! no family record for at all), every value the flag can take (absent, false,
//! true), and who pays the family's bill (the caller, or a third account) —
//! `tests/all/credits.rs` asserts the same rule over the credits' own periods.

use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;

use crate::billing_views::{call, standalone_emulator_with_engine, ACCOUNT_ID};
use crate::credits::{credit, credit_ids, request, seed};

/// A second 12-digit account, recorded as a MEMBER of the caller's consolidated
/// billing family.
const MEMBER_ACCOUNT_ID: &str = "210987654321";

/// A 12-digit account the store holds no family record for.
const OUTSIDE_ACCOUNT_ID: &str = "999999999999";

/// A second such account, so the un-widened read is exercised on more than one
/// account that is outside the family.
const OTHER_OUTSIDE_ACCOUNT_ID: &str = "123456789012";

/// The period every seeded credit (which starts 30 days ago and never ends)
/// overlaps, as the request `GetCredits` is asked with.
const LOOKBACK_DAYS: u64 = 60;

/// The credit each seeded account owns: one per account, so the `creditId`s an
/// answer lists say exactly which accounts it was scoped to.
const SEEDED: &[(&str, &str)] = &[
    ("41", ACCOUNT_ID),
    ("42", MEMBER_ACCOUNT_ID),
    ("43", OUTSIDE_ACCOUNT_ID),
    ("44", OTHER_OUTSIDE_ACCOUNT_ID),
];

/// One row of the scope table.
struct ScopeCase {
    case: &'static str,
    /// Which account pays the family's bill. The caller is always
    /// [`ACCOUNT_ID`], so any other value is a caller that pays for nobody.
    payer_account_id: &'static str,
    /// The members the store records for the family, beside the payer.
    family_members: &'static [&'static str],
    /// The account the request asks about.
    account_id: &'static str,
    /// `payerAccountFlag`, absent when the row omits the member.
    flag: Option<bool>,
    /// The `creditId`s the answer must carry, in the order it reports them.
    expected: &'static [&'static str],
}

/// A store holding one credit per account of [`SEEDED`], the family managed by
/// `payer_account_id` with `family_members` recorded as its members, and the
/// router that reads it.
async fn scoped_read(case: &ScopeCase) -> Vec<String> {
    let (router, engine) = standalone_emulator_with_engine();
    seed(
        &engine,
        SEEDED
            .iter()
            .map(|(credit_id, account_id)| credit(credit_id, account_id))
            .collect(),
    );
    {
        let store = engine.state::<ComAmazonawsBillingAwsbillingState>();
        let mut store = store.lock();
        store.billing_family_management_account_id = case.payer_account_id.to_string();
        store.consolidated_billing_family.clear();
        for member in case.family_members {
            store
                .consolidated_billing_family
                .insert((*member).to_string(), format!("member {member}"));
        }
    }

    let mut body = request(case.account_id, LOOKBACK_DAYS);
    if let Some(flag) = case.flag {
        body["payerAccountFlag"] = serde_json::json!(flag);
    }
    let (status, got) = call(&router, "GetCredits", &body).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected 200, got {status} {got:?}",
        case.case
    );
    credit_ids(&got)
}

/// The caller's own family: it is the management account, one member is
/// recorded, and two accounts are outside it.
const FAMILY: &[&str] = &[MEMBER_ACCOUNT_ID];

#[tokio::test]
async fn a_credit_read_is_scoped_by_the_widening_and_otherwise_by_ownership() {
    let cases: &[ScopeCase] = &[
        // Without the widening, ownership alone decides — for a member of the
        // family and for an account the store holds no family record for alike.
        ScopeCase {
            case: "no widening, the payer's own account, flag omitted",
            payer_account_id: ACCOUNT_ID,
            family_members: FAMILY,
            account_id: ACCOUNT_ID,
            flag: None,
            expected: &["41"],
        },
        ScopeCase {
            case: "no widening, a family member, flag false",
            payer_account_id: ACCOUNT_ID,
            family_members: FAMILY,
            account_id: MEMBER_ACCOUNT_ID,
            flag: Some(false),
            expected: &["42"],
        },
        ScopeCase {
            case: "no widening, an account with no family record, flag omitted",
            payer_account_id: ACCOUNT_ID,
            family_members: FAMILY,
            account_id: OUTSIDE_ACCOUNT_ID,
            flag: None,
            expected: &["43"],
        },
        ScopeCase {
            case: "no widening, an account with no family record, flag false",
            payer_account_id: ACCOUNT_ID,
            family_members: FAMILY,
            account_id: OUTSIDE_ACCOUNT_ID,
            flag: Some(false),
            expected: &["43"],
        },
        ScopeCase {
            case: "no widening, a second account with no family record, flag omitted",
            payer_account_id: ACCOUNT_ID,
            family_members: FAMILY,
            account_id: OTHER_OUTSIDE_ACCOUNT_ID,
            flag: None,
            expected: &["44"],
        },
        ScopeCase {
            case: "no widening, an account outside a family of the payer alone",
            payer_account_id: ACCOUNT_ID,
            family_members: &[],
            account_id: OTHER_OUTSIDE_ACCOUNT_ID,
            flag: None,
            expected: &["44"],
        },
        // The flag widens only for the caller that pays the family's bill: a
        // caller that pays for nobody reads the named account's credits, whatever
        // that account's standing in the family.
        ScopeCase {
            case: "non-paying caller, flag true, a family member",
            payer_account_id: OUTSIDE_ACCOUNT_ID,
            family_members: FAMILY,
            account_id: MEMBER_ACCOUNT_ID,
            flag: Some(true),
            expected: &["42"],
        },
        ScopeCase {
            case: "non-paying caller, flag true, an account with no family record",
            payer_account_id: OUTSIDE_ACCOUNT_ID,
            family_members: FAMILY,
            account_id: OTHER_OUTSIDE_ACCOUNT_ID,
            flag: Some(true),
            expected: &["44"],
        },
        // With the widening in effect the answer is the FAMILY's credits —
        // the payer's own and its members' — whichever account was named, and
        // nothing outside the family.
        ScopeCase {
            case: "widened, the payer's own account",
            payer_account_id: ACCOUNT_ID,
            family_members: FAMILY,
            account_id: ACCOUNT_ID,
            flag: Some(true),
            expected: &["41", "42"],
        },
        ScopeCase {
            case: "widened, a family member",
            payer_account_id: ACCOUNT_ID,
            family_members: FAMILY,
            account_id: MEMBER_ACCOUNT_ID,
            flag: Some(true),
            expected: &["41", "42"],
        },
        ScopeCase {
            case: "widened, an account with no family record",
            payer_account_id: ACCOUNT_ID,
            family_members: FAMILY,
            account_id: OUTSIDE_ACCOUNT_ID,
            flag: Some(true),
            expected: &["41", "42"],
        },
        ScopeCase {
            case: "widened, a second account with no family record",
            payer_account_id: ACCOUNT_ID,
            family_members: FAMILY,
            account_id: OTHER_OUTSIDE_ACCOUNT_ID,
            flag: Some(true),
            expected: &["41", "42"],
        },
        ScopeCase {
            case: "widened over a family of the payer alone",
            payer_account_id: ACCOUNT_ID,
            family_members: &[],
            account_id: OUTSIDE_ACCOUNT_ID,
            flag: Some(true),
            expected: &["41"],
        },
        ScopeCase {
            case: "widened over a family every seeded account belongs to",
            payer_account_id: ACCOUNT_ID,
            family_members: &[
                MEMBER_ACCOUNT_ID,
                OUTSIDE_ACCOUNT_ID,
                OTHER_OUTSIDE_ACCOUNT_ID,
            ],
            account_id: ACCOUNT_ID,
            flag: Some(true),
            expected: &["41", "42", "43", "44"],
        },
    ];

    for case in cases {
        let got = scoped_read(case).await;
        assert_eq!(
            got,
            case.expected
                .iter()
                .map(|id| (*id).to_string())
                .collect::<Vec<_>>(),
            "case {:?}: expected {:?}, got {got:?}",
            case.case,
            case.expected
        );
    }
}

#[tokio::test]
async fn joining_the_family_changes_only_the_widened_answer() {
    // The family record is what the WIDENING reads, and nothing else: recording
    // an account as a member adds its credit to the aggregated answer, while the
    // un-widened answer for that account — and for the account still outside —
    // is the same credit it was before.
    let before_widened = scoped_read(&ScopeCase {
        case: "before joining, widened",
        payer_account_id: ACCOUNT_ID,
        family_members: FAMILY,
        account_id: ACCOUNT_ID,
        flag: Some(true),
        expected: &[],
    })
    .await;
    let after_widened = scoped_read(&ScopeCase {
        case: "after joining, widened",
        payer_account_id: ACCOUNT_ID,
        family_members: &[MEMBER_ACCOUNT_ID, OUTSIDE_ACCOUNT_ID],
        account_id: ACCOUNT_ID,
        flag: Some(true),
        expected: &[],
    })
    .await;
    assert_eq!(
        (before_widened.clone(), after_widened.clone()),
        (
            vec!["41".to_string(), "42".to_string()],
            vec!["41".to_string(), "42".to_string(), "43".to_string()]
        ),
        "case \"a member joins the family\": expected the widened answer to gain the \
         joining account's credit, got {before_widened:?} then {after_widened:?}"
    );

    for (case, family_members, account_id, expected) in [
        (
            "before joining, un-widened",
            FAMILY,
            OUTSIDE_ACCOUNT_ID,
            "43",
        ),
        (
            "after joining, un-widened",
            &[MEMBER_ACCOUNT_ID, OUTSIDE_ACCOUNT_ID][..],
            OUTSIDE_ACCOUNT_ID,
            "43",
        ),
        (
            "still outside, un-widened",
            &[MEMBER_ACCOUNT_ID, OUTSIDE_ACCOUNT_ID][..],
            OTHER_OUTSIDE_ACCOUNT_ID,
            "44",
        ),
    ] {
        let got = scoped_read(&ScopeCase {
            case,
            payer_account_id: ACCOUNT_ID,
            family_members,
            account_id,
            flag: None,
            expected: &[],
        })
        .await;
        assert_eq!(
            got,
            vec![expected.to_string()],
            "case {case:?}: expected [{expected:?}], got {got:?}"
        );
    }
}
