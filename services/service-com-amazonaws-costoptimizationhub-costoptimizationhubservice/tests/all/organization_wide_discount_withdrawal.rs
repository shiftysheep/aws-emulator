// SPDX-License-Identifier: CC0-1.0

//! Withdrawing the organization-wide member-account discount visibility while
//! an account of the organization is under the discount-adjusted savings
//! estimation mode, driven end-to-end over the wire (`awsJson1_0`) through the
//! same multi-service router the emulator boots.
//!
//! The rule under test: the discount-adjusted mode (`savingsEstimationMode` =
//! `AfterDiscounts`) reports figures net of the organization's member-account
//! discounts, so the service refuses the `UpdatePreferences` request whose
//! record would pair `memberAccountDiscountVisibility` other than `All` with
//! that mode in effect. The visibility is ONE setting of the whole organization
//! while the mode is stored per account, so the mode half of the pair is the
//! mode of ANY account of the organization — the caller's as the request would
//! leave it, and every other account's as it stands — and not of the calling
//! account alone. The refusal names the member of the request the rule stops,
//! so a request that carries neither of the two members, moving neither half of
//! the pair, is never refused on this ground.
//!
//! Which accounts an organization has is an Organizations fact this emulator
//! records none of, and the emulator presents one calling account, so the other
//! accounts' preference records are recorded in the store the way the other
//! suites record what no operation of this service creates; every request under
//! test is a wire call.
//!
//! `preference_state_consistency` owns the rule for the calling account's own
//! record; this suite is about the accounts BESIDE it.

use serde_json::{json, Value};
use service_com_amazonaws_costoptimizationhub_costoptimizationhubservice as cost_optimization_hub;

use cost_optimization_hub::ops::types::shared_types::{PAYMENT_OPTION_VALUES, TERM_VALUES};
use cost_optimization_hub::state::{
    caller_account_id, Preferences, AFTER_DISCOUNTS, BEFORE_DISCOUNTS, DEFAULT_SAVINGS_ESTIMATION_MODE,
    DISCOUNT_VISIBILITY_NONE,
};

use crate::cost_optimization_hub::{
    assert_stated_rule_refusal, call, management_account_router_with_store, ok, preferences_record,
    router_with_store, Store, DISCOUNT_VISIBILITY_ALL, MODE_MEMBER, OTHER_MANAGEMENT_ACCOUNT,
    VISIBILITY_MEMBER,
};

/// A preference record holding nothing but a savings estimation mode, which is
/// how another account of the organization is recorded as being under one —
/// `None` for an account that stated no mode and is therefore served under the
/// service's default.
fn preferences_with_mode(mode: Option<&str>) -> Preferences {
    Preferences {
        savings_estimation_mode: mode.map(str::to_string),
        ..Preferences::default()
    }
}

/// The savings estimation mode the store holds for `account`, as the record
/// itself reports it.
fn stored_mode(store: &Store, account: &str) -> String {
    store
        .lock()
        .preferences
        .get(account)
        .map_or_else(
            || DEFAULT_SAVINGS_ESTIMATION_MODE.to_string(),
            |preferences| preferences.effective_savings_estimation_mode().to_string(),
        )
}

/// The member a refusal of the discount rule names, or `None` where the rule
/// accepts the request: the record the request leaves is forbidden when the
/// organization-wide visibility it leaves is anything but `All` while any
/// account is left under the discount-adjusted mode, and the refusal names the
/// member of THIS request that moves one half of that pair — the mode where the
/// request asks for it, the visibility where the request withdraws it.
fn refusal_by_the_rule(
    request: &Value,
    stored_visibility: &str,
    stored_caller_mode: &str,
    another_account_is_discounted: bool,
) -> Option<&'static str> {
    let visibility = request[VISIBILITY_MEMBER]
        .as_str()
        .unwrap_or(stored_visibility);
    if visibility == DISCOUNT_VISIBILITY_ALL {
        return None;
    }
    let caller_mode = request[MODE_MEMBER].as_str().unwrap_or(stored_caller_mode);
    if request[MODE_MEMBER].is_string() && caller_mode == AFTER_DISCOUNTS {
        return Some(MODE_MEMBER);
    }
    if request[VISIBILITY_MEMBER].is_string()
        && (caller_mode == AFTER_DISCOUNTS || another_account_is_discounted)
    {
        return Some(VISIBILITY_MEMBER);
    }
    None
}

/// One row: the organization the request is sent to, and the request.
struct Case {
    name: &'static str,
    /// The other accounts of the organization and the savings estimation mode
    /// each has stored (`None` for an account that stated none).
    others: Vec<(&'static str, Option<&'static str>)>,
    /// Whether the calling account — the organization's management account, and
    /// so the owner of the organization-wide preference — is itself moved to
    /// the discount-adjusted mode before the request under test.
    owner_discounted: bool,
    request: Value,
}

/// The organization-wide visibility cannot be withdrawn out from under ANY
/// account's discount-adjusted mode, whether that account is the caller or
/// another account of the organization — and a request that carries neither of
/// the two members the pair is made of is accepted whatever the other accounts
/// hold.
///
/// The rows differ in which accounts are under the mode and how many, the value
/// each other account stored, which of the two members the request carries and
/// with what value, and what it carries them beside; each row's verdict is
/// derived from the rule by [`refusal_by_the_rule`], so the table carries inputs
/// only.
#[tokio::test]
async fn the_discount_visibility_is_judged_against_every_accounts_mode() {
    let cases: Vec<Case> = vec![
        Case {
            name: "hide the discounts with no account under the discounted mode",
            others: vec![("111122223333", Some(BEFORE_DISCOUNTS))],
            owner_discounted: false,
            request: json!({VISIBILITY_MEMBER: DISCOUNT_VISIBILITY_NONE}),
        },
        Case {
            name: "hide the discounts with another account under the discounted mode",
            others: vec![("111122223333", Some(AFTER_DISCOUNTS))],
            owner_discounted: false,
            request: json!({VISIBILITY_MEMBER: DISCOUNT_VISIBILITY_NONE}),
        },
        Case {
            name: "hide the discounts with one of three other accounts under the mode",
            others: vec![
                ("111122223333", Some(BEFORE_DISCOUNTS)),
                ("222233334444", Some(AFTER_DISCOUNTS)),
                ("333344445555", None),
            ],
            owner_discounted: false,
            request: json!({VISIBILITY_MEMBER: DISCOUNT_VISIBILITY_NONE}),
        },
        Case {
            name: "hide the discounts with another account on the service's default mode",
            others: vec![("111122223333", None)],
            owner_discounted: false,
            request: json!({VISIBILITY_MEMBER: DISCOUNT_VISIBILITY_NONE}),
        },
        Case {
            name: "hide the discounts under the caller's own discounted mode",
            others: vec![],
            owner_discounted: true,
            request: json!({VISIBILITY_MEMBER: DISCOUNT_VISIBILITY_NONE}),
        },
        Case {
            name: "hide the discounts beside the commitment, another account under the mode",
            others: vec![("111122223333", Some(AFTER_DISCOUNTS))],
            owner_discounted: false,
            request: json!({
                VISIBILITY_MEMBER: DISCOUNT_VISIBILITY_NONE,
                "preferredCommitment": {"term": TERM_VALUES[0]},
            }),
        },
        Case {
            name: "hide the discounts and leave the caller's mode, another account under it",
            others: vec![("111122223333", Some(AFTER_DISCOUNTS))],
            owner_discounted: true,
            request: json!({
                VISIBILITY_MEMBER: DISCOUNT_VISIBILITY_NONE,
                MODE_MEMBER: BEFORE_DISCOUNTS,
            }),
        },
        Case {
            name: "hide the discounts and ask for the caller's discounted mode",
            others: vec![("111122223333", Some(AFTER_DISCOUNTS))],
            owner_discounted: false,
            request: json!({
                VISIBILITY_MEMBER: DISCOUNT_VISIBILITY_NONE,
                MODE_MEMBER: AFTER_DISCOUNTS,
            }),
        },
        Case {
            name: "hide the discounts once no account is under the mode any more",
            others: vec![
                ("111122223333", Some(BEFORE_DISCOUNTS)),
                ("222233334444", Some(BEFORE_DISCOUNTS)),
            ],
            owner_discounted: true,
            request: json!({
                VISIBILITY_MEMBER: DISCOUNT_VISIBILITY_NONE,
                MODE_MEMBER: BEFORE_DISCOUNTS,
            }),
        },
        Case {
            name: "restate the visibility the discounted modes need",
            others: vec![("111122223333", Some(AFTER_DISCOUNTS))],
            owner_discounted: true,
            request: json!({VISIBILITY_MEMBER: DISCOUNT_VISIBILITY_ALL}),
        },
        Case {
            name: "the commitment alone while another account is under the mode",
            others: vec![("111122223333", Some(AFTER_DISCOUNTS))],
            owner_discounted: false,
            request: json!({"preferredCommitment": {
                "term": TERM_VALUES[1],
                "paymentOption": PAYMENT_OPTION_VALUES[1],
            }}),
        },
        Case {
            name: "the empty request while another account is under the mode",
            others: vec![("111122223333", Some(AFTER_DISCOUNTS))],
            owner_discounted: false,
            request: json!({}),
        },
    ];

    for case in &cases {
        let Case {
            name,
            others,
            owner_discounted,
            request,
        } = case;

        // A fresh organization per row, with the caller recorded as its
        // management account, so the organization-wide member is its to set,
        // and with the other accounts' preference records beside it.
        let (router, store) = management_account_router_with_store();
        {
            let mut state = store.lock();
            for (account, mode) in others {
                state
                    .preferences
                    .insert((*account).to_string(), preferences_with_mode(*mode));
            }
        }

        // The state the rule can be left unsatisfied from, established over the
        // wire: the organization's discounts visible, and — where the row asks
        // for it — the caller itself under the discount-adjusted mode.
        ok(
            &router,
            "UpdatePreferences",
            &json!({VISIBILITY_MEMBER: DISCOUNT_VISIBILITY_ALL}),
        )
        .await;
        if *owner_discounted {
            ok(
                &router,
                "UpdatePreferences",
                &json!({MODE_MEMBER: AFTER_DISCOUNTS}),
            )
            .await;
        }

        let before = preferences_record(&router).await;
        let stored_caller_mode = before[MODE_MEMBER]
            .as_str()
            .unwrap_or(DEFAULT_SAVINGS_ESTIMATION_MODE)
            .to_string();
        let another_account_is_discounted = others
            .iter()
            .any(|(_, mode)| mode.unwrap_or(DEFAULT_SAVINGS_ESTIMATION_MODE) == AFTER_DISCOUNTS);
        let expected_refusal = refusal_by_the_rule(
            request,
            DISCOUNT_VISIBILITY_ALL,
            &stored_caller_mode,
            another_account_is_discounted,
        );

        let (status, payload) = call(&router, "UpdatePreferences", request).await;
        let expected_status = if expected_refusal.is_some() { 400 } else { 200 };
        assert_eq!(
            status, expected_status,
            "case {name:?}: {request} sent to an organization holding {others:?} beside \
             {before}, so expected HTTP {expected_status}, got {status} with {payload}"
        );

        match expected_refusal {
            Some(member) => {
                assert_stated_rule_refusal(&payload, name, member);
                let after = preferences_record(&router).await;
                assert_eq!(
                    after, before,
                    "case {name:?}: a refused write must leave the record at {before}, got {after}"
                );
            }
            None => {
                let after = preferences_record(&router).await;
                let expected_visibility = request[VISIBILITY_MEMBER]
                    .as_str()
                    .unwrap_or(DISCOUNT_VISIBILITY_ALL);
                assert_eq!(
                    after[VISIBILITY_MEMBER].as_str(),
                    Some(expected_visibility),
                    "case {name:?}: expected the accepted write to leave the visibility \
                     {expected_visibility:?}, got {after}"
                );
                assert_eq!(
                    after, payload,
                    "case {name:?}: expected the write's answer to be the record a read \
                     reports, got {after} after {payload}"
                );
            }
        }

        // Whatever the verdict, one account's write never rewrites another
        // account's stored mode.
        for (account, mode) in others {
            let expected = mode.unwrap_or(DEFAULT_SAVINGS_ESTIMATION_MODE);
            let held = stored_mode(&store, account);
            assert_eq!(
                held, expected,
                "case {name:?}: expected account {account} left under {expected:?}, got {held:?}"
            );
        }
    }
}

/// A request that carries neither of the two members the pair is made of is not
/// refused by the discount rule, even where the record it is applied to already
/// holds the pair the rule forbids: it moves neither half, so there is nothing
/// of it for the rule to stop, and blaming it on the organization-wide member
/// would name a member the request never carried — one this very caller, which
/// manages no organization, may not set at all.
///
/// The rows differ in which commitment members the request carries and in their
/// values, the empty request included.
#[tokio::test]
async fn a_request_carrying_neither_gated_member_is_not_refused_by_the_discount_rule() {
    // (case, the request) — every row carries neither the mode nor the
    // visibility.
    let cases: Vec<(&str, Value)> = vec![
        ("the empty request", json!({})),
        (
            "the commitment term alone",
            json!({"preferredCommitment": {"term": TERM_VALUES[0]}}),
        ),
        (
            "the commitment payment option alone",
            json!({"preferredCommitment": {"paymentOption": PAYMENT_OPTION_VALUES[1]}}),
        ),
        (
            "both commitment members",
            json!({"preferredCommitment": {
                "term": TERM_VALUES[1],
                "paymentOption": PAYMENT_OPTION_VALUES[2],
            }}),
        ),
    ];

    for (case, request) in &cases {
        // The record the rule forbids, recorded directly: the caller is a
        // member of an organization ANOTHER account manages, holds the
        // discount-adjusted mode, and that organization shows its member
        // accounts none of its discounts.
        let (router, store) = router_with_store();
        {
            let mut state = store.lock();
            state.organization_management_account_id = Some(OTHER_MANAGEMENT_ACCOUNT.to_string());
            state.preferences.insert(
                caller_account_id().to_string(),
                preferences_with_mode(Some(AFTER_DISCOUNTS)),
            );
            state.preferences.insert(
                OTHER_MANAGEMENT_ACCOUNT.to_string(),
                Preferences {
                    member_account_discount_visibility: Some(
                        DISCOUNT_VISIBILITY_NONE.to_string(),
                    ),
                    ..Preferences::default()
                },
            );
        }

        let (status, payload) = call(&router, "UpdatePreferences", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {request} carries neither member the discount rule is about, \
             so expected HTTP 200, got {status} with {payload}"
        );
        assert_eq!(
            payload[MODE_MEMBER].as_str(),
            Some(AFTER_DISCOUNTS),
            "case {case:?}: expected the stored mode the request did not touch, got {payload}"
        );
        assert!(
            payload[VISIBILITY_MEMBER].is_null(),
            "case {case:?}: expected the organization's own preference left out of the \
             answer to an account that does not own it, got {payload}"
        );
        let fetched = preferences_record(&router).await;
        assert_eq!(
            fetched, payload,
            "case {case:?}: expected the write's answer to be the record a read reports, \
             got {fetched} after {payload}"
        );
        for member in ["term", "paymentOption"] {
            if let Some(asked) = request["preferredCommitment"][member].as_str() {
                assert_eq!(
                    fetched["preferredCommitment"][member].as_str(),
                    Some(asked),
                    "case {case:?}: expected the commitment member {member} stored as \
                     {asked:?}, got {fetched}"
                );
            }
        }

        // And the member the rule DOES stop is still refused for that caller:
        // asking for the discount-adjusted mode while the organization shows
        // its member accounts no discounts names the mode the request carries.
        let (status, refused) = call(
            &router,
            "UpdatePreferences",
            &json!({MODE_MEMBER: AFTER_DISCOUNTS}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the discounted mode refused while the discounts are \
             hidden, got HTTP {status} with {refused}"
        );
        assert_stated_rule_refusal(&refused, case, MODE_MEMBER);
    }
}
