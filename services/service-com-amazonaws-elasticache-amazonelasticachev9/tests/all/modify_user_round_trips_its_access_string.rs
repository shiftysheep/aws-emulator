// SPDX-License-Identifier: CC0-1.0

//! What `ModifyUser` reports back for the rule list a request STATED.
//!
//! The rule under test: `ModifyUser`'s answer is the `User` the call left behind, so the
//! `AccessString` it reports carries every term the stated list named, in the order it
//! named them — the user-state term (`on` / `off`) among them, since that term is one rule
//! of the list and not a property the service keeps beside it. The only terms the reported
//! list may carry beyond the ones the request named are the defaults a list left unstated
//! (which [`crate::access_string_user_state_term`] pins the exact form of); nothing the
//! request DID name may be dropped, rewritten or reordered, and the string the answer
//! reports is the one every later read reports.
//!
//! This is the ROUND-TRIP half of the rule, asserted as an invariant over the terms rather
//! than against written-out strings: a list that states its user state is reported with
//! that state, whatever else the list says. It is driven two ways —
//!
//! * a TABLE whose rows differ along what the rule generalises over: whether the list
//!   states its user state and WHERE it states it, whether it states its command baseline,
//!   how many rules it carries, and which kinds of rule they are (keywords, key patterns,
//!   channel patterns, command and category rules, a selector);
//! * a PROPERTY case over rule lists DRAWN from the engine's rule grammar, so the invariant
//!   is asserted over combinations no row writes out.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts, and each accepted list is read back through `DescribeUsers` twice — so a value
//! the answer reports but the store never took, or one a read moves, cannot pass.

use crate::harness::{params, Emulator, Reply};

/// How many drawn rule lists [`a_drawn_access_string_round_trips_through_modify_user`]
/// asserts the invariant over. Bounded: every case drives four calls over the wire.
const DRAWN_LISTS: usize = 16;

/// The generator's seed, fixed and stated here so a failing case is reproducible; it is
/// printed by every assertion message of the drawn case.
const ACCESS_STRING_SEED: &str = "elasticache-modify-user-access-0";

/// The rule list every row's user is created with, before the row's own list replaces it.
///
/// It states both defaults and names a key pattern of its own, so a term the answer reports
/// cannot have come from the list the user already held.
const SEEDED_ACCESS_STRING: &str = "on ~seed:* +@all";

/// The key pattern only [`SEEDED_ACCESS_STRING`] carries.
const SEEDED_KEY_PATTERN: &str = "~seed:*";

/// The two rules a Valkey / Redis OSS access string states the USER STATE with — whether
/// the user may be authenticated at all.
///
/// Source: the engine's own ACL rule grammar (`ACL SETUSER` on Valkey / Redis OSS), which
/// is the grammar `User$AccessString` ("Access permissions string used for this user") is
/// written in; the model constrains that member with `@pattern "\S"` alone
/// (`smithy_query(query="operation",operation="ModifyUser")`), so the grammar is the
/// service's.
const USER_STATE_TERMS: [&str; 2] = ["on", "off"];

/// One row of the stated-list table: the case name and the rule list the request states.
type StatedListCase = (&'static str, &'static str);

/// The stated-list table. Each row says something different about the user state and the
/// command baseline, with a different number and kind of rule around them.
const STATED_LISTS: &[StatedListCase] = &[
    // The shape a client disabling a user sends: the state term and the command baseline,
    // with no other rule to carry the answer.
    ("a disabling list of the two baseline terms", "off -@all"),
    ("an enabling list of the two baseline terms", "on +@all"),
    ("the user-state term alone", "off"),
    ("an enabling state term alone", "on"),
    (
        "a disabling list with key, channel and category rules",
        "off ~app:* &news:* +@read",
    ),
    (
        "an enabling list with a selector",
        "on ~* +@all (+get ~key1)",
    ),
    ("a list that states its state last", "~orders:* +@read off"),
    (
        "a list that states its state between its rules",
        "~orders:* off +@read",
    ),
    (
        "a list that states no user state at all",
        "~metrics:* +@read",
    ),
    (
        "a long list of every kind of rule",
        "off allkeys allchannels -@all +@read -@admin +get %RW~audit:* &alerts:* (+@write ~job:*)",
    ),
];

/// The terms of a rule list, in the order it names them.
fn terms(access_string: &str) -> Vec<&str> {
    access_string.split_whitespace().collect()
}

/// Whether every term of `sent` appears in `reported` in the same order, with any number of
/// other terms between them.
fn is_ordered_subsequence(sent: &[&str], reported: &[&str]) -> bool {
    let mut reported = reported.iter();
    sent.iter()
        .all(|term| reported.any(|candidate| candidate == term))
}

/// The user-state terms of a rule list, in order — see [`USER_STATE_TERMS`].
fn state_terms(access_string: &str) -> Vec<&str> {
    terms(access_string)
        .into_iter()
        .filter(|term| USER_STATE_TERMS.contains(term))
        .collect()
}

/// Assert the invariant: `reported` carries every term of `sent`, in order, and says about
/// the user state exactly what `sent` said.
fn assert_round_trips(case: &str, sent: &str, reported: &str) {
    assert!(
        is_ordered_subsequence(&terms(sent), &terms(reported)),
        "case {case:?}: every term of the stated list {sent:?} must survive into the \
         reported access string, in order, got {reported:?}"
    );
    let stated = state_terms(sent);
    if stated.is_empty() {
        // A list that states no user state leaves it at the engine's own starting point for
        // a user a whole rule list has just been applied to, so the reported list states it
        // once and the caller is told which state the user is in either way.
        assert_eq!(
            state_terms(reported).len(),
            1,
            "case {case:?}: a list stating no user state must be reported with the state the \
             engine starts such a user in, got {reported:?}"
        );
    } else {
        assert_eq!(
            state_terms(reported),
            stated,
            "case {case:?}: the user-state terms of the stated list {sent:?} must be reported \
             unchanged, got {reported:?}"
        );
    }
}

/// `CreateUser` for `id` with [`SEEDED_ACCESS_STRING`], asserting the create succeeded.
async fn seed_user(emulator: &Emulator, case: &str, id: &str) {
    let created = emulator
        .call(
            "CreateUser",
            &params(&[
                ("UserId", id),
                ("UserName", id),
                ("Engine", "redis"),
                ("AccessString", SEEDED_ACCESS_STRING),
                ("NoPasswordRequired", "true"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateUser must answer 200, got {} {}",
        created.status, created.body
    );
}

/// `ModifyUser` for `id`, stating `access_string` as the whole rule list.
async fn modify_access_string(emulator: &Emulator, id: &str, access_string: &str) -> Reply {
    emulator
        .call(
            "ModifyUser",
            &params(&[("UserId", id), ("AccessString", access_string)]),
        )
        .await
}

/// The `AccessString` `DescribeUsers` reports for `id`, asserting the read succeeded.
async fn described_access_string(emulator: &Emulator, case: &str, id: &str) -> String {
    let described = emulator
        .call("DescribeUsers", &params(&[("UserId", id)]))
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeUsers must answer 200, got {} {}",
        described.status, described.body
    );
    described
        .text("AccessString")
        .unwrap_or_else(|| {
            panic!("case {case:?}: DescribeUsers must report an AccessString, got {}", described.body)
        })
        .to_string()
}

/// Drive one rule list through `ModifyUser` on its own user and assert the invariant on the
/// answer and on both reads that follow.
async fn assert_one_list(emulator: &Emulator, case: &str, id: &str, sent: &str) {
    seed_user(emulator, case, id).await;
    let modified = modify_access_string(emulator, id, sent).await;
    assert_eq!(
        modified.status, 200,
        "case {case:?}: ModifyUser must answer 200 for the rule list {sent:?}, got {} {}",
        modified.status, modified.body
    );
    let echoed = modified
        .text("AccessString")
        .unwrap_or_else(|| {
            panic!("case {case:?}: ModifyUser must report an AccessString, got {}", modified.body)
        })
        .to_string();
    assert_round_trips(case, sent, &echoed);
    // The member states the WHOLE list, so nothing of the list the user held survives it.
    assert!(
        !terms(&echoed).contains(&SEEDED_KEY_PATTERN),
        "case {case:?}: a stated list replaces the one the user held, got {echoed:?}"
    );

    // The answer is the stored list, and a read does not move it: the same string twice.
    let described = described_access_string(emulator, case, id).await;
    assert_eq!(
        described, echoed,
        "case {case:?}: the stored access string must be the one the answer reported \
         ({echoed:?}), got {described:?}"
    );
    let again = described_access_string(emulator, case, id).await;
    assert_eq!(
        again, echoed,
        "case {case:?}: a second read must report {echoed:?} too, got {again:?}"
    );
}

#[tokio::test]
async fn modify_user_reports_every_term_of_the_access_string_it_set() {
    let emulator = Emulator::new();
    for (index, (case, sent)) in STATED_LISTS.iter().enumerate() {
        // One user per row, so each reads back its own stored list.
        let id = format!("round-trip-{index}");
        assert_one_list(&emulator, case, &id, sent).await;
    }
}

/// The rules a drawn list is built from: one of each kind the engine's ACL grammar admits.
///
/// Source: the engine's own ACL rule grammar (`ACL SETUSER` on Valkey / Redis OSS) — the
/// user-state rules, the command-baseline rules, the keyword rules, key and channel
/// patterns, a read/write-qualified key pattern, command and category rules, and a
/// selector. The category names are ones the service's published catalog holds
/// (`src/service/access_string_categories.rs`), so every drawn list is one the service
/// accepts.
fn drawn_rule_pool() -> Vec<&'static str> {
    vec![
        "on",
        "off",
        "+@all",
        "-@all",
        "allkeys",
        "allchannels",
        "~app:*",
        "~metrics:*",
        "&news:*",
        "%RW~audit:*",
        "+get",
        "-@admin",
        "+@read",
        "(+get ~key1)",
    ]
}

/// The drawn cases: for each one, which pool rules the stated list names, in order.
///
/// Nothing is written to disk — failure persistence is off and a drawn case is a plain
/// vector of pool indices. Rules are drawn WITH repetition and in any order, so the cases
/// cover lists that state the user state first, last, in the middle, twice or not at all.
fn drawn_rule_lists() -> Vec<Vec<usize>> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        ACCESS_STRING_SEED.len(),
        32,
        "seed {ACCESS_STRING_SEED:?}: the generator's seed is 32 bytes, got {}",
        ACCESS_STRING_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The case count is the caller's below, which draws one value tree per case;
            // what this configuration contributes is that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, ACCESS_STRING_SEED.as_bytes()),
    );

    let indices: Vec<usize> = (0..drawn_rule_pool().len()).collect();
    // A stated list names at least one rule: one naming none is a list of its own, pinned
    // by `crate::access_string_user_state_term`.
    let strategy = proptest::collection::vec(proptest::sample::select(indices), 1..=5);
    (0..DRAWN_LISTS)
        .map(|case| {
            strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {ACCESS_STRING_SEED:?}: case {case} could not be generated: {error}")
                })
                .current()
        })
        .collect()
}

#[tokio::test]
async fn a_drawn_access_string_round_trips_through_modify_user() {
    let emulator = Emulator::new();
    let pool = drawn_rule_pool();
    for (case_index, drawn) in drawn_rule_lists().into_iter().enumerate() {
        let sent = drawn
            .iter()
            .map(|index| pool[*index])
            .collect::<Vec<&str>>()
            .join(" ");
        let case = format!("seed {ACCESS_STRING_SEED:?} case {case_index} (rules {drawn:?})");
        let id = format!("drawn-round-trip-{case_index}");
        assert_one_list(&emulator, &case, &id, &sent).await;
    }
}
