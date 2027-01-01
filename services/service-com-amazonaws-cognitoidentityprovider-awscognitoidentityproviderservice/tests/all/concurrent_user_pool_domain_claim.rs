// SPDX-License-Identifier: CC0-1.0

//! Overlapping `CreateUserPoolDomain` calls for ONE domain name, driven through the
//! router exactly as an SDK drives them (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test, one level above the case it was reported for:
//!
//! > Claiming a user pool domain name is ATOMIC — of any number of overlapping
//! > `CreateUserPoolDomain` calls for one free name exactly one is granted it — and every
//! > call that finds the name taken is refused `400 InvalidParameterException` by WHOSE
//! > configuration holds the stored name, in one fixed sentence each: the pool the
//! > request itself names holds it (`Domain already exists.`) or a DIFFERENT pool of
//! > this emulator holds it (`Domain already associated with another user pool.`).
//! > Which of the two it is does not depend on how the name came to be taken, so a
//! > loser of a race reads the same sentence a plain re-create of a settled name reads.
//! > A refused create has no effect: the granted domain stays bound to the pool that
//! > won it, reaches `ACTIVE`, and every other name stays free.
//!
//! The discriminator matters because `InvalidParameterException` is one code shared by
//! this operation's refusals, so the message is the only signal a caller has: a losing
//! racer of one pool's own create has to read "this pool already has it" (benign — the
//! create landed) rather than "another pool owns this prefix" (unresolvable). Both
//! sentences are fixed text in full, which every row asserts by checking that neither
//! half of the request appears in them. The 400 and the error code come from the model
//! (`smithy_query(query="operation",operation="CreateUserPoolDomain")` lists
//! `InvalidParameterException` at HTTP 400); `InvalidParameterException` carries a
//! free-form `message` alone, so the wording is recorded behaviour.
//!
//! The rows span what the rule generalises over: HOW MANY calls overlap, HOW MANY pools
//! issue them, and which KIND of domain the name is claimed as — the prefix domain of a
//! request carrying no `CustomDomainConfig` and the custom domain of one that does
//! (`CreateUserPoolDomain.Domain`). The settled, non-overlapping rows of the same rule
//! are `domain_name_collision_and_removal_refusals.rs`; these rows add the overlapping
//! ones. The wire harness is the one `log_delivery_configuration.rs` already builds for
//! this service, reached through the test crate root rather than copied.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::log_delivery_configuration::{call, error_code, error_message, ok, router};

/// The error code the refusal carries, at HTTP 400.
const INVALID_PARAMETER_EXCEPTION: &str = "InvalidParameterException";

/// The sentence for a name the pool the request NAMES already holds.
const DOMAIN_ALREADY_EXISTS: &str = "Domain already exists.";

/// The sentence for a name ANOTHER pool of this emulator holds.
const DOMAIN_OF_ANOTHER_POOL: &str = "Domain already associated with another user pool.";

/// The `CustomDomainConfig` a custom-domain create carries: the one member
/// `CustomDomainConfigType` requires
/// (`smithy_query(query="shape",shape="CustomDomainConfigType")`).
const CERTIFICATE: &str =
    "arn:aws:acm:us-east-1:000000000000:certificate/11111111-2222-3333-4444-555555555555";

/// How long a wait for a domain to reach `ACTIVE` may take before this suite calls it
/// stuck. Generous: the span the emulator owes that transition is far shorter, and only
/// the CONDITION decides when a wait ends — the budget is here so a stalled activation
/// fails instead of hanging.
const ACTIVATION_BUDGET: Duration = Duration::from_secs(60);

/// How long a wait pauses before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// Create a pool named after `name` and answer its minted `UserPoolId`.
async fn pool(router: &MultiServiceRouter, name: &str) -> String {
    ok(router, "CreateUserPool", &json!({ "PoolName": name }))
        .await["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: a minted pool id"))
        .to_string()
}

/// A `CreateUserPoolDomain` body for a domain of either kind: a prefix when `custom` is
/// false, a custom domain (which carries the certificate configuration) when it is.
fn create_body(user_pool_id: &str, domain: &str, custom: bool) -> Value {
    let mut body = Map::new();
    body.insert("UserPoolId".to_string(), json!(user_pool_id));
    body.insert("Domain".to_string(), json!(domain));
    if custom {
        body.insert(
            "CustomDomainConfig".to_string(),
            json!({ "CertificateArn": CERTIFICATE }),
        );
    }
    Value::Object(body)
}

/// Dispatch every body in `bodies` to `CreateUserPoolDomain` AT ONCE and hand back what
/// each one answered, in the order the bodies were given.
///
/// Each call runs in its own spawned task against the ONE shared emulator, so on the
/// multi-thread runtime these tests declare the calls really do overlap.
async fn race(router: &Arc<MultiServiceRouter>, bodies: Vec<Value>) -> Vec<(usize, u16, Value)> {
    let mut tasks = Vec::new();
    for (index, body) in bodies.into_iter().enumerate() {
        let router = Arc::clone(router);
        tasks.push(tokio::spawn(async move {
            let (status, payload) = call(&router, "CreateUserPoolDomain", &body).await;
            (index, status, payload)
        }));
    }
    let mut answers = Vec::new();
    for task in tasks {
        answers.push(task.await.expect("a racing task must not panic"));
    }
    answers.sort_by_key(|(index, _, _)| *index);
    answers
}

/// Assert that `body` is refused `400 InvalidParameterException` saying `expected`, and
/// that the sentence echoes neither half of the request.
fn assert_refusal(case: &str, status: u16, payload: &Value, body: &Value, expected: &str) {
    assert_eq!(
        (status, error_code(payload), error_message(payload)),
        (400, INVALID_PARAMETER_EXCEPTION, expected),
        "case {case:?}: expected a 400 {INVALID_PARAMETER_EXCEPTION} saying {expected:?}, got \
         {status} with {payload}"
    );
    let message = error_message(payload).to_string();
    for member in ["UserPoolId", "Domain"] {
        let carried = body
            .get(member)
            .and_then(Value::as_str)
            .expect("the request names the pool and the domain");
        assert!(
            !message.contains(carried),
            "case {case:?}: the sentence names no {member} ({carried:?}), got {message:?}"
        );
    }
}

/// Look again until `DescribeUserPoolDomain` reports `domain` `ACTIVE`, and answer the
/// description it settled on. The wait ends on the CONDITION the clock owes rather than
/// on a duration, so no row's outcome depends on how fast the host runs.
async fn wait_until_active(router: &MultiServiceRouter, case: &str, domain: &str) -> Value {
    let deadline = Instant::now() + ACTIVATION_BUDGET;
    loop {
        let read = ok(
            router,
            "DescribeUserPoolDomain",
            &json!({ "Domain": domain }),
        )
        .await;
        if read["DomainDescription"]["Status"] == json!("ACTIVE") {
            return read["DomainDescription"].clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the domain {domain:?} never reached ACTIVE, last saw {read}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One row of overlapping creates of a single name.
struct Row {
    /// What the row is, for the assertion messages.
    case: &'static str,
    /// How many `CreateUserPoolDomain` calls overlap.
    racers: usize,
    /// How many pools issue them, round-robin over the racers.
    pools: usize,
    /// Whether the name is claimed as a custom domain rather than a prefix domain.
    custom: bool,
    /// The name every racer of the row asks for.
    domain: &'static str,
}

/// The rows: the number of overlapping calls (a pair, an odd count, and the six of the
/// reported case), the number of pools issuing them, and both kinds of domain.
const ROWS: &[Row] = &[
    Row {
        case: "two overlapping prefix creates for one pool",
        racers: 2,
        pools: 1,
        custom: false,
        domain: "race-prefix-two",
    },
    Row {
        case: "three overlapping prefix creates for one pool",
        racers: 3,
        pools: 1,
        custom: false,
        domain: "race-prefix-three",
    },
    Row {
        case: "six overlapping prefix creates for one pool",
        racers: 6,
        pools: 1,
        custom: false,
        domain: "race-prefix-six",
    },
    Row {
        case: "two overlapping custom-domain creates for one pool",
        racers: 2,
        pools: 1,
        custom: true,
        domain: "auth.race-two-example.com",
    },
    Row {
        case: "six overlapping custom-domain creates for one pool",
        racers: 6,
        pools: 1,
        custom: true,
        domain: "auth.race-six-example.com",
    },
    Row {
        case: "two overlapping prefix creates, one per pool",
        racers: 2,
        pools: 2,
        custom: false,
        domain: "race-prefix-crosspool-two",
    },
    Row {
        case: "six overlapping prefix creates issued by two pools",
        racers: 6,
        pools: 2,
        custom: false,
        domain: "race-prefix-crosspool-six",
    },
    Row {
        case: "six overlapping prefix creates issued by three pools",
        racers: 6,
        pools: 3,
        custom: false,
        domain: "race-prefix-crosspool-three-pools",
    },
    Row {
        case: "six overlapping custom-domain creates issued by two pools",
        racers: 6,
        pools: 2,
        custom: true,
        domain: "auth.race-crosspool-example.com",
    },
];

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn exactly_one_overlapping_create_wins_and_every_loser_is_told_whose_pool_holds_the_name() {
    for row in ROWS {
        let Row {
            case,
            racers,
            pools,
            custom,
            domain,
        } = *row;
        // One emulator per row, so the row's name is free when its racers start.
        let router = Arc::new(router());
        let mut ids = Vec::new();
        for index in 0..pools {
            ids.push(pool(&router, &format!("claim-{domain}-{index}")).await);
        }

        // The racers, round-robin over the pools: every call asks for the SAME name.
        let bodies: Vec<Value> = (0..racers)
            .map(|racer| create_body(&ids[racer % pools], domain, custom))
            .collect();
        let answers = race(&router, bodies.clone()).await;

        let winners: Vec<usize> = answers
            .iter()
            .filter(|(_, status, _)| *status == 200)
            .map(|(racer, _, _)| *racer)
            .collect();
        assert_eq!(
            winners.len(),
            1,
            "case {case:?}: exactly one overlapping create may be granted the name, got \
             winners {winners:?} out of {answers:?}"
        );
        let winning_pool = ids[winners[0] % pools].clone();

        // Every loser is refused by WHOSE pool holds the stored name: the pool its own
        // request named won it, or another pool of this emulator did.
        for (racer, status, payload) in &answers {
            if *racer == winners[0] {
                continue;
            }
            let asking = &ids[racer % pools];
            let expected = if *asking == winning_pool {
                DOMAIN_ALREADY_EXISTS
            } else {
                DOMAIN_OF_ANOTHER_POOL
            };
            assert_refusal(
                &format!("{case}: racer {racer} naming the pool that {}", {
                    if *asking == winning_pool {
                        "won the name"
                    } else {
                        "lost the name"
                    }
                }),
                *status,
                payload,
                &bodies[*racer],
                expected,
            );
        }

        // The refused creates had no effect: the name is bound to the pool that won it
        // and the clock brings it to the status a served domain of that kind reports.
        let description = wait_until_active(&router, case, domain).await;
        assert_eq!(
            description["UserPoolId"],
            json!(winning_pool),
            "case {case:?}: the name must be bound to the pool whose create was granted it, \
             got {description}"
        );
        assert_eq!(
            description["Domain"],
            json!(domain),
            "case {case:?}: the stored domain must report the name it was claimed under, got \
             {description}"
        );

        // And the sentence a loser read is the sentence a plain re-create reads: a
        // settled name is refused by the same discriminator, whoever asks.
        for (index, asking) in ids.iter().enumerate() {
            let expected = if *asking == winning_pool {
                DOMAIN_ALREADY_EXISTS
            } else {
                DOMAIN_OF_ANOTHER_POOL
            };
            let body = create_body(asking, domain, custom);
            let (status, payload) = call(&router, "CreateUserPoolDomain", &body).await;
            assert_refusal(
                &format!("{case}: a settled re-create by pool {index}"),
                status,
                &payload,
                &body,
                expected,
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lost_race_leaves_the_stored_domain_alone_and_every_other_name_free() {
    let router = Arc::new(router());
    let first = pool(&router, "effect-first").await;
    let second = pool(&router, "effect-second").await;

    // Six overlapping creates of one prefix, issued by two pools, so both refusal
    // classes are produced by the one race.
    let contested = "effect-contested-prefix";
    let bodies: Vec<Value> = (0..6_usize)
        .map(|racer| {
            let asking = if racer.is_multiple_of(2) {
                &first
            } else {
                &second
            };
            create_body(asking, contested, false)
        })
        .collect();
    let answers = race(&router, bodies).await;
    let winners: Vec<usize> = answers
        .iter()
        .filter(|(_, status, _)| *status == 200)
        .map(|(racer, _, _)| *racer)
        .collect();
    assert_eq!(
        winners.len(),
        1,
        "exactly one overlapping create may be granted the name, got winners {winners:?} out \
         of {answers:?}"
    );
    let (winning_pool, losing_pool) = if winners[0].is_multiple_of(2) {
        (first.clone(), second.clone())
    } else {
        (second.clone(), first.clone())
    };

    let before = wait_until_active(&router, "the contested prefix", contested).await;
    assert_eq!(
        before["UserPoolId"],
        json!(winning_pool),
        "the contested name belongs to the pool whose create was granted it, got {before}"
    );

    // A further refused create of either class writes nothing either: the whole
    // description a reader sees is the one the granted create left.
    for (case, asking, expected) in [
        ("the pool that holds it", &winning_pool, DOMAIN_ALREADY_EXISTS),
        ("the pool that does not", &losing_pool, DOMAIN_OF_ANOTHER_POOL),
    ] {
        let body = create_body(asking, contested, false);
        let (status, payload) = call(&router, "CreateUserPoolDomain", &body).await;
        assert_refusal(case, status, &payload, &body, expected);
    }
    let after = wait_until_active(&router, "the contested prefix after the refusals", contested)
        .await;
    assert_eq!(
        after, before,
        "a refused create leaves the stored domain exactly as it found it, got {after}"
    );

    // Every OTHER name is still free: the pool that lost the race takes a prefix of its
    // own, and the pool that won takes a custom domain beside the prefix it holds.
    ok(
        &router,
        "CreateUserPoolDomain",
        &create_body(&losing_pool, "effect-free-prefix", false),
    )
    .await;
    let read = wait_until_active(&router, "a free prefix", "effect-free-prefix").await;
    assert_eq!(
        read["UserPoolId"],
        json!(losing_pool),
        "a name no pool holds is still creatable by the pool that lost the race, got {read}"
    );
    ok(
        &router,
        "CreateUserPoolDomain",
        &create_body(&winning_pool, "auth.effect-free-example.com", true),
    )
    .await;
    let read = wait_until_active(
        &router,
        "a free custom domain",
        "auth.effect-free-example.com",
    )
    .await;
    assert_eq!(
        read["UserPoolId"],
        json!(winning_pool),
        "a free custom domain is still creatable by the pool that won the race, got {read}"
    );
}
