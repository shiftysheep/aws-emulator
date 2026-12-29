// SPDX-License-Identifier: CC0-1.0

//! What the store's `idempotency` map holds, counted against the resources that are live.
//!
//! RULE pinned here: every create of this service that records a `ClientRequestToken` —
//! `CreateAppInstance`, `CreateAppInstanceUser` and `CreateAppInstanceBot`, one per term
//! of `MAX_IDEMPOTENCY_TOKENS`' expression — leaves exactly ONE entry per resource it
//! minted while that resource is live, and releases the entry when the resource is
//! deleted, whether by the resource's own delete or by the cascade of its `AppInstance`'s.
//!
//! The tables span what the rule generalises over: which create recorded the entry, how
//! many resources of each kind one store holds, and which delete releases it.

use serde_json::Value;

use service_com_amazonaws_chimesdkidentity_chimeidentityservice::state::{
    ComAmazonawsChimesdkidentityChimeidentityserviceState, MAX_IDEMPOTENCY_TOKENS,
};

use crate::app_instance_bots::bot;
use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// How many resources of this service are live, and how many idempotency entries the
/// store holds — neither of which any response of this service reports, so the invariant
/// is only assertable against the store the harness shares with the service.
fn live_and_recorded(emulator: &Emulator) -> (usize, usize) {
    let state = emulator
        .engine()
        .state::<ComAmazonawsChimesdkidentityChimeidentityserviceState>();
    let store = state.lock();
    let instances = store.app_instances.len();
    let users: usize = store
        .app_instances
        .values()
        .map(|instance| instance.users.len())
        .sum();
    let bots: usize = store
        .app_instances
        .values()
        .map(|instance| instance.bots.len())
        .sum();
    (instances + users + bots, store.idempotency.len())
}

/// `DELETE /{collection}/{arn}`, the delete of whichever resource kind `collection` is the
/// mount of.
async fn delete(emulator: &Emulator, collection: &str, arn: &str) -> (u16, Value) {
    emulator
        .call(
            "DELETE",
            &format!("/{collection}/{}", uri_encode(arn)),
            None,
        )
        .await
}

/// One `AppInstance` holding `users` users and `bots` bots, each minted by its own
/// `ClientRequestToken`. The `label` keeps one row's resources and tokens its own.
async fn populated_instance(emulator: &Emulator, label: &str, users: usize, bots: usize) -> String {
    let instance = emulator
        .app_instance(&format!("app-{label}"), &format!("tok-app-{label}"))
        .await;
    for n in 0..users {
        emulator
            .user(
                &instance,
                &format!("user-{label}-{n}"),
                &format!("tok-user-{label}-{n}"),
            )
            .await;
    }
    for n in 0..bots {
        bot(
            emulator,
            &instance,
            &format!("tok-bot-{label}-{n}"),
            &format!("bot-{label}-{n}"),
        )
        .await;
    }
    instance
}

/// RULE: the `idempotency` map holds one entry per LIVE resource, whichever of the three
/// token-recording creates minted it — so its size is the instance count plus the users
/// and bots those instances hold, and never more than the structural ceiling.
#[tokio::test]
async fn one_entry_per_live_resource_across_every_token_recording_create() {
    // Rows span how many resources of each kind one store holds: an instance on its own,
    // one kind of child only, both kinds together, and several instances each holding
    // both — so a map that counted only two of the three creates cannot pass.
    let rows = [
        ("a bare instance", 1usize, 0usize, 0usize),
        ("users only", 1, 3, 0),
        ("bots only", 1, 0, 2),
        ("both kinds under one instance", 1, 2, 3),
        ("several instances, both kinds each", 3, 1, 2),
    ];

    for (case, instances, users_per, bots_per) in rows {
        let emulator = Emulator::new();
        for n in 0..instances {
            populated_instance(&emulator, &format!("{n}"), users_per, bots_per).await;
        }

        let expected = instances * (1 + users_per + bots_per);
        let (live, recorded) = live_and_recorded(&emulator);
        assert_eq!(
            (live, recorded),
            (expected, expected),
            "case {case:?}: expected {expected} live resource(s), each with one \
             idempotency entry, got {live} live and {recorded} recorded"
        );
        assert!(
            recorded <= MAX_IDEMPOTENCY_TOKENS,
            "case {case:?}: expected at most {MAX_IDEMPOTENCY_TOKENS} idempotency \
             entries, got {recorded}"
        );
    }
}

/// RULE: a create presented again with the token and the request it already made mints
/// nothing and records nothing more — so one live resource can never collect a second
/// idempotency entry, whichever create minted it.
#[tokio::test]
async fn a_replayed_create_token_records_no_second_entry() {
    let emulator = Emulator::new();
    let instance = populated_instance(&emulator, "replay", 0, 0).await;
    let user = emulator
        .user(&instance, "replayed-user", "tok-replay-user")
        .await;
    let bot_arn = bot(&emulator, &instance, "tok-replay-bot", "replayed-bot").await;

    let before = live_and_recorded(&emulator);
    assert_eq!(
        before,
        (3, 3),
        "expected an instance, a user and a bot with one idempotency entry each, got \
         {before:?}"
    );

    // Rows: each of the three creates that record a token, replayed as the request it
    // already served.
    let instance_again = populated_instance(&emulator, "replay", 0, 0).await;
    let user_again = emulator
        .user(&instance, "replayed-user", "tok-replay-user")
        .await;
    let bot_again = bot(&emulator, &instance, "tok-replay-bot", "replayed-bot").await;
    for (case, first, again) in [
        ("CreateAppInstance", &instance, &instance_again),
        ("CreateAppInstanceUser", &user, &user_again),
        ("CreateAppInstanceBot", &bot_arn, &bot_again),
    ] {
        assert_eq!(
            first, again,
            "case {case:?}: a replayed token must answer with the ARN it already minted, \
             got {again:?} against {first:?}"
        );
    }

    let after = live_and_recorded(&emulator);
    assert_eq!(
        after, before,
        "replaying all three creates must leave the live resources and the idempotency \
         entries exactly as they were, got {after:?} against {before:?}"
    );
}

/// RULE: a resource's idempotency entry is released with the resource — by the delete of
/// the resource itself for a user or a bot, and by the cascade of the instance's delete
/// for everything that hung off it — and the released token then mints a new resource.
#[tokio::test]
async fn a_delete_releases_exactly_the_entries_of_what_it_removed() {
    // Rows: each resource kind that carries an entry, deleted through its own mount, and
    // the instance whose delete cascades to both kinds of child at once.
    let rows = [
        ("a bot", "app-instance-bots", 1usize),
        ("a user", "app-instance-users", 1),
        ("the parent instance", "app-instances", 3),
    ];

    for (case, collection, released) in rows {
        let emulator = Emulator::new();
        let instance = populated_instance(&emulator, "release", 1, 1).await;
        let before = live_and_recorded(&emulator);
        assert_eq!(
            before,
            (3, 3),
            "case {case:?}: expected three live resources with one entry each, got \
             {before:?}"
        );

        let target = match collection {
            "app-instance-bots" => bot_arn_of(&emulator, &instance),
            "app-instance-users" => user_arn_of(&emulator, &instance),
            _ => instance.clone(),
        };
        let (status, body) = delete(&emulator, collection, &target).await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected the delete to answer 204, got {status} {body:?}"
        );

        let expected = 3 - released;
        let (live, recorded) = live_and_recorded(&emulator);
        assert_eq!(
            (live, recorded),
            (expected, expected),
            "case {case:?}: expected the delete to leave {expected} live resource(s) with \
             one entry each, got {live} live and {recorded} recorded"
        );

        // Re-running the very same creates mints exactly what the delete removed — a
        // released token mints again rather than replaying an ARN that no longer
        // resolves, while a token whose resource is still live replays it — so the store
        // is back to three live resources with one entry each either way.
        let remade = populated_instance(&emulator, "release", 1, 1).await;
        let (live, recorded) = live_and_recorded(&emulator);
        assert_eq!(
            (live, recorded),
            (3, 3),
            "case {case:?}: expected the re-run creates to restore three live resources \
             with one entry each, got {live} live and {recorded} recorded"
        );
        if collection == "app-instances" {
            assert_ne!(
                remade, instance,
                "case {case:?}: expected the released instance token to mint a new ARN"
            );
        }
    }
}

/// The ARN of the one bot `instance` holds, read from the store the harness shares with
/// the service (a bot ARN is not derivable: its id is a freshly minted uuid).
fn bot_arn_of(emulator: &Emulator, instance_arn: &str) -> String {
    let state = emulator
        .engine()
        .state::<ComAmazonawsChimesdkidentityChimeidentityserviceState>();
    let store = state.lock();
    store
        .app_instances
        .get(instance_arn)
        .and_then(|instance| instance.bots.keys().next().cloned())
        .unwrap_or_else(|| panic!("the store holds no bot under {instance_arn}"))
}

/// The ARN of the one user `instance` holds, read the same way.
fn user_arn_of(emulator: &Emulator, instance_arn: &str) -> String {
    let state = emulator
        .engine()
        .state::<ComAmazonawsChimesdkidentityChimeidentityserviceState>();
    let store = state.lock();
    store
        .app_instances
        .get(instance_arn)
        .and_then(|instance| instance.users.keys().next().cloned())
        .unwrap_or_else(|| panic!("the store holds no user under {instance_arn}"))
}
