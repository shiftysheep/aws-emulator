// SPDX-License-Identifier: CC0-1.0

//! Handing a spent promotional credit code BACK, the compensating half of a redemption.
//!
//! The RULE under test: a code this service issued is spent exactly once, and a redemption
//! that earned the account nothing has not spent it. The redeeming service mints the credit
//! a code earns in its OWN store, under its own guard and never while this one is held, so
//! a mint that cannot happen leaves a code to hand back — and a code handed back is
//! redeemable again on exactly the terms it carried. The hand-back reaches ONLY a code that
//! was spent by the account presenting it; anything else is left exactly as it stands.
//!
//! The rows span what the rule generalises over: the code's amount and validity period,
//! which catalog and which benefit allocation issued it, the account it was issued to, the
//! status the code carries when it is handed back, and a code text this service issued to
//! nobody.

use super::*;

/// The account the codes below are issued to: the one account this emulator presents.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// A second 12-digit account, for a code issued to somebody else.
const OTHER_ACCOUNT: &str = "210987654321";

/// Milliseconds in a day, for placing a validity period.
const DAY_MILLIS: i64 = 24 * 60 * 60 * 1000;

/// The instant every case below reads the registry at. Fixed, so what a case asserts is
/// decided by the record and not by when the test ran.
const NOW_MILLIS: i64 = 1_800_000_000_000;

/// One issued code, as the tables below name it.
struct Issued {
    /// Which catalog's benefit allocation issued it.
    catalog: &'static str,
    /// Which of that catalog's credit allocations issued it, so two rows can draw their
    /// promotion from different allocations.
    allocation_index: usize,
    /// The code's own text.
    code: &'static str,
    /// The account it was issued to, which is the account that can redeem it.
    account: &'static str,
    /// What it is worth, in minor units.
    minor_units: i64,
    /// The end of its validity period.
    expires_at_millis: i64,
}

/// The ids of the allocations of `catalog` that are fulfilled with credit codes — the
/// records a code can be issued against.
fn credit_allocation_ids(
    state: &ComAmazonawsPartnercentralbenefitsPartnercentralbenefitsserviceState,
    catalog: &str,
) -> Vec<String> {
    state
        .catalogs
        .get(catalog)
        .unwrap_or_else(|| panic!("a catalog this service seeds, got {catalog:?}"))
        .allocations
        .values()
        .filter(|allocation| {
            matches!(
                allocation.fulfillment,
                Some(AllocationFulfillment::Credits { .. })
            )
        })
        .map(|allocation| allocation.id.clone())
        .collect()
}

/// A registry holding `issued`, each code issued against a benefit allocation the way this
/// service's own fulfillment workflow issues one.
fn registry(issued: &[Issued]) -> ComAmazonawsPartnercentralbenefitsPartnercentralbenefitsserviceState
{
    let mut state = ComAmazonawsPartnercentralbenefitsPartnercentralbenefitsserviceState::default();
    for issue in issued {
        let allocation_id = credit_allocation_ids(&state, issue.catalog)
            .get(issue.allocation_index)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: this service must seed at least {} credit allocations in {:?}",
                    issue.code,
                    issue.allocation_index + 1,
                    issue.catalog
                )
            })
            .clone();
        let allocation = state
            .catalogs
            .get_mut(issue.catalog)
            .expect("a catalog this service seeds")
            .allocations
            .get_mut(&allocation_id)
            .expect("an allocation this service seeds");
        let Some(AllocationFulfillment::Credits { codes, .. }) = allocation.fulfillment.as_mut()
        else {
            panic!("a credit allocation is fulfilled with credit codes");
        };
        codes.push(AllocatedCreditCode {
            aws_account_id: issue.account.to_string(),
            code: issue.code.to_string(),
            value: Money::new(issue.minor_units),
            status: ALLOCATION_STATUS_ACTIVE.to_string(),
            issued_at_millis: NOW_MILLIS - DAY_MILLIS,
            expires_at_millis: issue.expires_at_millis,
        });
    }
    state
}

/// The status the registry holds for the code `code`, whichever catalog and allocation
/// issued it, or `None` when it holds no such code.
fn status_of(
    state: &ComAmazonawsPartnercentralbenefitsPartnercentralbenefitsserviceState,
    code: &str,
) -> Option<String> {
    state
        .catalogs
        .values()
        .flat_map(|catalog| catalog.allocations.values())
        .filter_map(|allocation| match allocation.fulfillment.as_ref() {
            Some(AllocationFulfillment::Credits { codes, .. }) => Some(codes),
            _ => None,
        })
        .flatten()
        .find(|issued| issued.code == code)
        .map(|issued| issued.status.clone())
}

/// The codes the round trip below spends and hands back: two amounts, two validity periods,
/// and two benefit allocations of two catalogs.
fn round_trip_rows() -> Vec<Issued> {
    vec![
        Issued {
            catalog: "AWS",
            allocation_index: 0,
            code: "PROMOHANDBACKONE",
            account: ACCOUNT,
            minor_units: 1,
            expires_at_millis: NOW_MILLIS + DAY_MILLIS,
        },
        Issued {
            catalog: "AWS",
            allocation_index: 1,
            code: "PROMOHANDBACKTWO",
            account: ACCOUNT,
            minor_units: 2_500_000,
            expires_at_millis: NOW_MILLIS + 3650 * DAY_MILLIS,
        },
        Issued {
            catalog: "Sandbox",
            allocation_index: 0,
            code: "PROMOHANDBACKTHREE",
            account: ACCOUNT,
            minor_units: 12_345,
            expires_at_millis: NOW_MILLIS + 30 * DAY_MILLIS,
        },
    ]
}

/// A code handed back is redeemable again on exactly the terms it carried: the spend, the
/// hand-back and the second spend answer the same promotion, and the registry reports the
/// code as redeemable in between.
#[test]
fn a_code_handed_back_is_redeemable_again_on_the_same_terms() {
    let rows = round_trip_rows();
    let mut state = registry(&rows);

    for row in &rows {
        let case = row.code;
        let spent = state
            .redeem_credit_code(row.code, row.account, NOW_MILLIS)
            .unwrap_or_else(|defect| {
                panic!("case {case:?}: an issued code must be redeemable, got {defect:?}")
            });
        assert_eq!(
            status_of(&state, row.code).as_deref(),
            Some(ALLOCATION_STATUS_FULFILLED),
            "case {case:?}: a spent code must be reported as redeemed"
        );

        let returned = state.restore_redeemed_credit_code(row.code, row.account);
        assert!(
            returned,
            "case {case:?}: the code the redemption spent must be the one it hands back"
        );
        assert_eq!(
            status_of(&state, row.code).as_deref(),
            Some(ALLOCATION_STATUS_ACTIVE),
            "case {case:?}: a code handed back must be reported as redeemable again"
        );

        let again = state
            .redeem_credit_code(row.code, row.account, NOW_MILLIS)
            .unwrap_or_else(|defect| {
                panic!("case {case:?}: a code handed back must redeem again, got {defect:?}")
            });
        assert_eq!(
            (
                again.aws_account_id.as_str(),
                again.value.minor_units(),
                again.value.currency_code.as_str(),
                again.expires_at_millis,
                again.description.as_str(),
            ),
            (
                spent.aws_account_id.as_str(),
                spent.value.minor_units(),
                spent.value.currency_code.as_str(),
                spent.expires_at_millis,
                spent.description.as_str(),
            ),
            "case {case:?}: a code handed back must redeem on the terms it carried, got \
             {again:?} against {spent:?}"
        );
        assert_eq!(
            status_of(&state, row.code).as_deref(),
            Some(ALLOCATION_STATUS_FULFILLED),
            "case {case:?}: the second redemption must spend the code again"
        );
    }
}

/// A hand-back reaches only a code that WAS spent by the account presenting it: every other
/// presentation finds nothing and leaves the registry exactly as it stands.
#[test]
fn a_hand_back_reaches_only_a_code_that_account_spent() {
    // A code of this account, a code of another account, and one whose validity period has
    // closed — none of which this account has spent.
    let rows = vec![
        Issued {
            catalog: "AWS",
            allocation_index: 0,
            code: "PROMOUNSPENT",
            account: ACCOUNT,
            minor_units: 100_000,
            expires_at_millis: NOW_MILLIS + DAY_MILLIS,
        },
        Issued {
            catalog: "AWS",
            allocation_index: 1,
            code: "PROMOSOMEBODYELSES",
            account: OTHER_ACCOUNT,
            minor_units: 100_000,
            expires_at_millis: NOW_MILLIS + DAY_MILLIS,
        },
        Issued {
            catalog: "AWS",
            allocation_index: 0,
            code: "PROMOCLOSED",
            account: ACCOUNT,
            minor_units: 100_000,
            expires_at_millis: NOW_MILLIS - DAY_MILLIS,
        },
    ];
    let mut state = registry(&rows);
    // The other account's code IS spent — by that account — so what the rows below assert
    // is that this account's hand-back does not reach it.
    state
        .redeem_credit_code("PROMOSOMEBODYELSES", OTHER_ACCOUNT, NOW_MILLIS)
        .expect("a code issued to the other account is redeemable by it");
    // And the closed one is read once, so the expiry the clock has made due is materialised
    // the way a redemption of it would materialise it.
    state.expire_allocations_due("AWS", NOW_MILLIS);

    // (presented code, presented account, the status the registry must still report)
    let presentations: &[(&str, &str, &str, Option<&str>)] = &[
        (
            "a code this account never spent",
            "PROMOUNSPENT",
            ACCOUNT,
            Some(ALLOCATION_STATUS_ACTIVE),
        ),
        (
            "another account's spent code",
            "PROMOSOMEBODYELSES",
            ACCOUNT,
            Some(ALLOCATION_STATUS_FULFILLED),
        ),
        (
            "a code whose validity period has closed",
            "PROMOCLOSED",
            ACCOUNT,
            Some(ALLOCATION_STATUS_INACTIVE),
        ),
        ("a code issued to nobody", "PROMONOTHINGISSUED", ACCOUNT, None),
    ];

    for (case, code, account, expected) in presentations {
        let returned = state.restore_redeemed_credit_code(code, account);
        assert!(
            !returned,
            "case {case:?}: a hand-back must reach no code the account presenting it did not \
             spend, got {returned} for {code:?}"
        );
        assert_eq!(
            status_of(&state, code).as_deref(),
            *expected,
            "case {case:?}: the registry must report {expected:?} for {code:?} still"
        );
    }
}
