// SPDX-License-Identifier: CC0-1.0

//! Unit tests for the bound one request of this service spends asking the other services of
//! this emulator.
//!
//! RULE under test: **the bound is on the ANSWER one request is waiting for, not on each ask
//! it makes** — a request's asks share one [`Budget`], every ask is answered while that budget
//! holds, and once it is spent each further ask counts as unanswered without being waited on,
//! so a request that asks a peer `n` times still answers its own caller after one bound rather
//! than after `n` of them.
//!
//! The rows span what the rule generalises over: HOW MANY asks one request makes — one, two,
//! and more than a firewall has endpoints to ask about.
//!
//! Nothing here waits for a clock: the asks that answer are already answered, the spent budget
//! has nothing left before its first ask, and every case that lets a bound pass runs on a
//! PAUSED clock, which tokio advances to the next deadline as soon as nothing else can make
//! progress. So no case is decided by how fast the host runs.

use super::*;

/// How many asks one request makes, per row.
///
/// The largest is past the number of Availability Zones a firewall can span
/// ([`crate::state::MAX_AVAILABILITY_ZONES`]), which is what bounds how many firewall
/// endpoints one request reads, creates or deletes — with the placement reads that come
/// before them on top.
const ASK_COUNTS: &[usize] = &[1, 2, crate::state::MAX_AVAILABILITY_ZONES + 2];

/// A budget with nothing left: the budget of a request that has already waited out its bound.
///
/// Were the bound applied per ask instead of per request, an ask on this budget would wait a
/// whole bound of its own on something that never comes back.
fn spent() -> Budget {
    Budget {
        deadline: ::tokio::time::Instant::now(),
    }
}

/// An ask the peer answers, but not in the same poll: the shape of a real in-process hop, and
/// the one an ask whose budget is gone must not wait for.
async fn answered_after_a_moment(value: usize) -> usize {
    ::tokio::time::sleep(Duration::from_millis(1)).await;
    value
}

#[tokio::test(start_paused = true)]
async fn every_ask_a_request_makes_is_answered_while_its_budget_holds() {
    for &asks in ASK_COUNTS {
        let budget = Budget::new();
        assert!(
            !budget.spent(),
            "case {asks} asks: a request that has not waited anything out has budget left"
        );
        let mut answers = Vec::with_capacity(asks);
        for ask in 0..asks {
            answers.push(
                budget
                    .answered("a peer ask of a test", answered_after_a_moment(ask))
                    .await,
            );
        }
        let expected: Vec<Option<usize>> = (0..asks).map(Some).collect();
        assert_eq!(
            answers, expected,
            "case {asks} asks: a budget that holds must answer every ask that comes back, got \
             {answers:?}"
        );
    }
}

#[tokio::test]
async fn a_request_that_has_spent_its_budget_waits_on_no_further_ask() {
    for &asks in ASK_COUNTS {
        let budget = spent();
        assert!(
            budget.spent(),
            "case {asks} asks: a request that has waited its bound out has nothing left, so a \
             pass over its resources must stop"
        );
        for ask in 0..asks {
            let answer = budget
                .answered("a peer ask of a test", ::std::future::pending::<usize>())
                .await;
            assert_eq!(
                answer, None,
                "case {asks} asks, ask {ask}: a spent budget must count an ask that does not \
                 come back as unanswered, got {answer:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_spent_budget_still_takes_an_answer_the_peer_has_already_given() {
    for &asks in ASK_COUNTS {
        let budget = spent();
        for ask in 0..asks {
            let answer = budget
                .answered("a peer ask of a test", async move { ask })
                .await;
            assert_eq!(
                answer,
                Some(ask),
                "case {asks} asks, ask {ask}: an answer the peer has already given must be \
                 taken, got {answer:?}"
            );
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_asks_of_one_request_share_its_budget_rather_than_each_getting_one() {
    for &asks in ASK_COUNTS {
        let budget = Budget::new();
        // The first ask never comes back, so it waits out the whole budget.
        let first = budget
            .answered("a peer ask of a test", ::std::future::pending::<usize>())
            .await;
        assert_eq!(
            first, None,
            "case {asks} asks: an ask that never comes back must count as unanswered, got \
             {first:?}"
        );
        // Every later ask of the SAME request finds nothing left — even one the peer would
        // have answered a moment later, which a bound of its own would have waited for.
        for ask in 1..asks {
            let answer = budget
                .answered("a peer ask of a test", answered_after_a_moment(ask))
                .await;
            assert_eq!(
                answer, None,
                "case {asks} asks, ask {ask}: the asks of one request share its budget, so this \
                 one must not be waited for, got {answer:?}"
            );
        }
    }
}
