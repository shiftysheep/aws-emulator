// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the USER-STATE term of a stored `User$AccessString`.
//!
//! The rule under test: the access string ElastiCache stores and reports states the
//! user's own state — whether it may be authenticated at all — outright, exactly as it
//! states the command baseline. A rule list that names neither `on` nor `off` leaves that
//! state at the engine's own starting point for a user a whole rule list has just been
//! applied to — disabled — so the stored form carries `off` in front of the rules the list
//! named. A list that states the state keeps the one it stated, wherever in the list it
//! wrote it.
//!
//! The rule holds of every write path that stores a WHOLE rule list — `CreateUser`'s
//! `AccessString` and `ModifyUser`'s — so each row is driven through both, and the rules an
//! `AppendAccessString` adds join a list that already states its state, which is why an
//! append never introduces one.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts, and each accepted row is read back through `DescribeUsers`, so a value the
//! answer reports but the store never took cannot pass.
//!
//! The rows are a table whose axis is what the submitted list says about the state: it
//! says `on`, it says `off`, it says neither (a list of key, channel, command and selector
//! rules), and it says it somewhere other than first. The list that names no rule at all
//! is one the member stating the WHOLE list may carry, so it is driven through that member
//! on its own below.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{params, Emulator, Reply};

/// One row: the case name, the rule list as sent, and the EXPANDED list the service must
/// store and report for it.
type StateTermCase = (&'static str, &'static str, &'static str);

/// The user-state table.
///
/// The expanded forms below carry BOTH defaults the engine holds one for — the state term
/// and the command baseline — because a list that leaves one to the engine usually leaves
/// the other too.
const STATE_TERM_CASES: &[StateTermCase] = &[
    (
        "a list that enables the user",
        "on ~app:* +@read",
        "on ~app:* -@all +@read",
    ),
    (
        "a list that disables the user",
        "off ~app:* +@read",
        "off ~app:* -@all +@read",
    ),
    (
        "a list of rules alone, saying nothing about the state",
        "~app:* +@read",
        "off ~app:* -@all +@read",
    ),
    (
        "a list of one command rule alone",
        "+@all",
        "off +@all",
    ),
    (
        "a list that states its command baseline but not its state",
        "~* -@all +get",
        "off ~* -@all +get",
    ),
    (
        "a list of a channel pattern and a selector",
        "&news:* (+get ~key1)",
        "off &news:* (+get ~key1) -@all",
    ),
    (
        "a list that states the state after its rules",
        "~* +@all off",
        "~* +@all off",
    ),
];

/// `CreateUser` for `id` with `access_string` as the whole rule list.
async fn create_user(emulator: &Emulator, id: &str, access_string: &str) -> Reply {
    emulator
        .call(
            "CreateUser",
            &params(&[
                ("UserId", id),
                ("UserName", id),
                ("Engine", "redis"),
                ("AccessString", access_string),
                ("NoPasswordRequired", "true"),
            ]),
        )
        .await
}

/// Read one user back by id, asserting the describe itself succeeded.
async fn describe_user(emulator: &Emulator, case: &str, id: &str) -> Reply {
    let described = emulator
        .call("DescribeUsers", &params(&[("UserId", id)]))
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeUsers must answer 200, got {} {}",
        described.status, described.body
    );
    described
}

#[tokio::test]
async fn a_stored_access_string_states_the_user_state() {
    let emulator = Emulator::new();
    for (index, (case, sent, expanded)) in STATE_TERM_CASES.iter().enumerate() {
        // One user per row and per write path, so each reads back its own stored list.
        let created_id = format!("state-term-created-{index}");
        let created = create_user(&emulator, &created_id, sent).await;
        assert_eq!(
            (created.status, created.text("AccessString")),
            (200, Some(*expanded)),
            "case {case:?} through CreateUser: expected 200 with {expanded:?}, got {} {}",
            created.status,
            created.body
        );
        let read_back = describe_user(&emulator, case, &created_id).await;
        assert_eq!(
            read_back.text("AccessString"),
            Some(*expanded),
            "case {case:?}: the created user must report {expanded:?}, got {:?}",
            read_back.text("AccessString")
        );

        // The same list through the member that STATES the whole list on a user that
        // already has one: the replacement is what the list says, including its state
        // term, and nothing of the list the user held survives.
        let modified_id = format!("state-term-modified-{index}");
        let seeded = create_user(&emulator, &modified_id, "on ~* &* +@all").await;
        assert_eq!(
            (seeded.status, seeded.text("AccessString")),
            (200, Some("on ~* &* +@all")),
            "case {case:?}: seeding the modify row must answer 200, got {} {}",
            seeded.status,
            seeded.body
        );
        let modified = emulator
            .call(
                "ModifyUser",
                &params(&[("UserId", modified_id.as_str()), ("AccessString", sent)]),
            )
            .await;
        assert_eq!(
            (modified.status, modified.text("AccessString")),
            (200, Some(*expanded)),
            "case {case:?} through ModifyUser: expected 200 with {expanded:?}, got {} {}",
            modified.status,
            modified.body
        );
        let read_back = describe_user(&emulator, case, &modified_id).await;
        assert_eq!(
            read_back.text("AccessString"),
            Some(*expanded),
            "case {case:?}: the modified user must report {expanded:?}, got {:?}",
            read_back.text("AccessString")
        );
    }

    // A stated list that names NO rule leaves both defaults to the engine, so it is stored
    // as the two terms alone: the user is disabled with every command denied.
    let empty_id = "state-term-empty";
    let seeded = create_user(&emulator, empty_id, "on ~* &* +@all").await;
    assert_eq!(
        seeded.status, 200,
        "seeding the empty-list row must answer 200, got {} {}",
        seeded.status, seeded.body
    );
    let emptied = emulator
        .call(
            "ModifyUser",
            &params(&[("UserId", empty_id), ("AccessString", "   ")]),
        )
        .await;
    let empty_list = format!(
        "{} {}",
        state::ACCESS_STRING_DISABLED,
        state::ACCESS_STRING_DENY_ALL
    );
    assert_eq!(
        (emptied.status, emptied.text("AccessString")),
        (200, Some(empty_list.as_str())),
        "a stated list naming no rule must be stored as {empty_list:?}, got {} {}",
        emptied.status,
        emptied.body
    );
    let read_back = describe_user(&emulator, "a stated list naming no rule", empty_id).await;
    assert_eq!(
        read_back.text("AccessString"),
        Some(empty_list.as_str()),
        "the stored list must be {empty_list:?}, got {:?}",
        read_back.text("AccessString")
    );
}

/// The rules an `AppendAccessString` adds join a list that already states its state, so an
/// append neither adds a second state term nor changes the one the list carries — while the
/// member that states the WHOLE list does replace it.
#[tokio::test]
async fn an_append_joins_a_list_that_already_states_its_state() {
    let emulator = Emulator::new();
    // `(case, the list the user is created with, the rules appended, the list afterwards)`:
    // the axis is which state the list being appended to carries.
    for (index, (case, created_with, appended, expected)) in [
        (
            "appending to an enabled user",
            "on ~app:* +@read",
            "+@write",
            "on ~app:* -@all +@read +@write",
        ),
        (
            "appending to a disabled user",
            "off ~app:* +@read",
            "+@write",
            "off ~app:* -@all +@read +@write",
        ),
        (
            "appending to a list that stated no state of its own",
            "~app:* +@read",
            "~audit:*",
            "off ~app:* -@all +@read ~audit:*",
        ),
        (
            "appending a state term of its own",
            "off ~app:* +@read",
            "on",
            "off ~app:* -@all +@read on",
        ),
    ]
    .iter()
    .enumerate()
    {
        let id = format!("appended-state-{index}");
        let created = create_user(&emulator, &id, created_with).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateUser must answer 200, got {} {}",
            created.status, created.body
        );
        let modified = emulator
            .call(
                "ModifyUser",
                &params(&[("UserId", id.as_str()), ("AppendAccessString", appended)]),
            )
            .await;
        assert_eq!(
            (modified.status, modified.text("AccessString")),
            (200, Some(*expected)),
            "case {case:?}: expected 200 with {expected:?}, got {} {}",
            modified.status,
            modified.body
        );
        let read_back = describe_user(&emulator, case, &id).await;
        assert_eq!(
            read_back.text("AccessString"),
            Some(*expected),
            "case {case:?}: the stored list must be {expected:?}, got {:?}",
            read_back.text("AccessString")
        );
    }

    // The built-in user every account has states its own state, so the rule leaves it
    // exactly as the service ships it.
    let built_in = describe_user(&emulator, "the built-in user", state::DEFAULT_USER_ID).await;
    assert_eq!(
        built_in.text("AccessString"),
        Some(state::DEFAULT_USER_ACCESS_STRING),
        "the built-in user must keep the access string it ships with, got {}",
        built_in.body
    );
}
