// SPDX-License-Identifier: CC0-1.0

//! What ONE receive of a standard queue hands over when more messages are visible than it
//! may carry, and what REPEATING that receive reaches.
//!
//! THE RULE, from `ReceiveMessage`'s own documentation ("Short poll is the default behavior
//! where a weighted random set of machines is sampled on a `ReceiveMessage` call. Therefore,
//! only the messages on the sampled machines are returned ... If this happens, repeat the
//! request", `smithy_query(query="doc", shape="ReceiveMessage")`): a standard queue's receive
//! hands over a SAMPLE of the messages that are visible then — at most
//! `MaxNumberOfMessages` of them — and what the caller is promised is that repeating the
//! request reaches the others. So no visible message may be withheld behind an older
//! backlog: a consumer that keeps polling a queue it deletes nothing from is handed every
//! message the queue holds, including one that arrived after a backlog larger than one
//! receive carries.
//!
//! Why that matters to a client: a consumer whose messages return to the queue (it never
//! deletes them, or it hands them straight back) builds up a backlog of visible messages.
//! If every receive answered with the oldest `MaxNumberOfMessages` of that backlog, a
//! message that arrived afterwards would never be handed over at all, and a client watching
//! the queue for a fresh arrival would wait for ever while the queue held it.
//!
//! The rows differ along what the rule generalises over: how big the backlog is against the
//! bound one receive carries (under it, at it, several times it), the bound itself (1, 2,
//! 10), and whether the message looked for arrived BEFORE the backlog was first polled or
//! after it. A FIFO row is here as the counter-case: a message group is not sampled at all —
//! it is handed over in the order its messages became available, so a group nothing has
//! released comes over from its head in send order, and a batch handed back goes BEHIND the
//! members that have been waiting since they were sent.
//!
//! Nothing here sleeps: a receive asking for `VisibilityTimeout: 0` leaves the messages it
//! hands over visible ("the parameter is applied to the messages that Amazon SQS returns in
//! the response"), which is the backlog this suite is about, and no row waits for a span to
//! pass.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{create_ok, emulator, fifo_attributes, messages, ok};

/// `MaxNumberOfMessages`' modelled ceiling ("Retrieves one or more messages (up to 10), from
/// the specified queue"), written out here rather than imported so a wrong bound in the
/// implementation cannot make a row pass.
const MAX_RECEIVE: usize = 10;

/// Send `count` messages to the queue at `url`, each carrying its own ordinal as its body,
/// and answer those bodies in the order they were sent.
async fn given_backlog(router: &MultiServiceRouter, url: &str, count: usize) -> Vec<String> {
    let mut sent = Vec::with_capacity(count);
    for ordinal in 0..count {
        let body = format!("message-{ordinal}");
        ok(
            router,
            "SendMessage",
            json!({ "QueueUrl": url, "MessageBody": body }),
        )
        .await;
        sent.push(body);
    }
    sent
}

/// One receive of the queue at `url` that leaves what it hands over VISIBLE, answered as the
/// bodies it carried: the shape of a consumer that reads a queue and deletes nothing from
/// it.
async fn polled(
    router: &MultiServiceRouter,
    url: &str,
    max: usize,
    extra: &[(&str, Value)],
) -> Vec<String> {
    let mut body = json!({
        "QueueUrl": url,
        "MaxNumberOfMessages": max,
        "VisibilityTimeout": 0,
    });
    for (member, value) in extra {
        body[*member] = value.clone();
    }
    let reply = ok(router, "ReceiveMessage", body).await;
    messages(&reply)
        .iter()
        .map(|message| message["Body"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// One row of the sampling table.
struct Row {
    case: &'static str,
    /// How many messages are on the queue before anything is polled.
    backlog: usize,
    /// What one receive of the row may carry.
    max: usize,
    /// How many receives the row makes before it reads what they reached together. Generous:
    /// the rule is that repeating the request reaches every visible message, so a row allows
    /// more polls than the backlog strictly needs.
    polls: usize,
}

/// RULE: repeating a receive reaches every visible message of a standard queue, whatever the
/// backlog is against the bound one receive carries.
#[tokio::test]
async fn repeating_a_receive_reaches_every_visible_message() {
    let rows = [
        Row {
            case: "a backlog smaller than one receive carries",
            backlog: 3,
            max: MAX_RECEIVE,
            polls: 2,
        },
        Row {
            case: "a backlog exactly as large as one receive carries",
            backlog: MAX_RECEIVE,
            max: MAX_RECEIVE,
            polls: 2,
        },
        Row {
            case: "a backlog one past what one receive carries",
            backlog: MAX_RECEIVE + 1,
            max: MAX_RECEIVE,
            polls: 3,
        },
        Row {
            case: "a backlog several times what one receive carries",
            backlog: 3 * MAX_RECEIVE + 4,
            max: MAX_RECEIVE,
            polls: 8,
        },
        Row {
            case: "a receive that carries two at a time",
            backlog: 7,
            max: 2,
            polls: 8,
        },
        Row {
            case: "a receive that carries one at a time",
            backlog: 5,
            max: 1,
            polls: 7,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let router = emulator();
        let url = create_ok(&router, &format!("sampled-backlog-{index}"), &json!({})).await;
        let sent = given_backlog(&router, &url, row.backlog).await;

        let mut reached: BTreeSet<String> = BTreeSet::new();
        for _ in 0..row.polls {
            let handed = polled(&router, &url, row.max, &[]).await;
            assert!(
                handed.len() <= row.max,
                "case {:?}: one receive carried {} message(s), past the {} it asked for: \
                 {handed:?}",
                row.case,
                handed.len(),
                row.max
            );
            reached.extend(handed);
        }

        let expected: BTreeSet<String> = sent.iter().cloned().collect();
        assert_eq!(
            reached, expected,
            "case {:?}: {} receive(s) of at most {} must reach every one of the {} visible \
             message(s); missing {:?}",
            row.case,
            row.polls,
            row.max,
            row.backlog,
            expected.difference(&reached).collect::<Vec<_>>()
        );
    }
}

/// One row of the fresh-arrival table: a message that arrives AFTER a backlog has been
/// polled has to be handed over, however much older work is still visible in front of it.
struct Arrival {
    case: &'static str,
    /// The messages already on the queue, all of them left visible by the poll below.
    backlog: usize,
    /// What one receive of the row may carry.
    max: usize,
    /// How many times the row polls the backlog before the fresh message is sent.
    warm_up_polls: usize,
    /// How many receives it then makes to find the fresh message.
    polls_for_the_arrival: usize,
}

/// RULE: a message that arrives while a queue already holds a visible backlog is handed over
/// to a consumer that keeps polling — it is not withheld behind the older messages.
///
/// This is the shape a client watching a queue for a marker is in: it publishes, it polls,
/// and it deletes nothing, so everything it has already seen is visible again in front of
/// what it is waiting for.
#[tokio::test]
async fn a_message_that_arrives_behind_a_visible_backlog_is_still_handed_over() {
    let rows = [
        Arrival {
            case: "an arrival behind a backlog one past what one receive carries",
            backlog: MAX_RECEIVE + 1,
            max: MAX_RECEIVE,
            warm_up_polls: 1,
            polls_for_the_arrival: 3,
        },
        Arrival {
            case: "an arrival behind a backlog five times what one receive carries",
            backlog: 5 * MAX_RECEIVE,
            max: MAX_RECEIVE,
            warm_up_polls: 3,
            polls_for_the_arrival: 8,
        },
        Arrival {
            case: "an arrival behind a backlog polled one message at a time",
            backlog: 12,
            max: 1,
            warm_up_polls: 4,
            polls_for_the_arrival: 14,
        },
        Arrival {
            case: "an arrival behind a backlog nothing has polled yet",
            backlog: 2 * MAX_RECEIVE,
            max: MAX_RECEIVE,
            warm_up_polls: 0,
            polls_for_the_arrival: 4,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let router = emulator();
        let url = create_ok(&router, &format!("fresh-arrival-{index}"), &json!({})).await;
        given_backlog(&router, &url, row.backlog).await;
        for _ in 0..row.warm_up_polls {
            polled(&router, &url, row.max, &[]).await;
        }

        // The message the consumer is waiting for, sent after everything above.
        let fresh = format!("the-fresh-arrival-{index}");
        ok(
            &router,
            "SendMessage",
            json!({ "QueueUrl": url, "MessageBody": fresh }),
        )
        .await;

        let mut seen: Vec<String> = Vec::new();
        let mut found = false;
        for _ in 0..row.polls_for_the_arrival {
            let handed = polled(&router, &url, row.max, &[]).await;
            found = handed.contains(&fresh);
            seen.extend(handed);
            if found {
                break;
            }
        }
        assert!(
            found,
            "case {:?}: the message that arrived behind a backlog of {} must be handed over \
             within {} receive(s) of at most {}; they handed over {} message(s): {seen:?}",
            row.case,
            row.backlog,
            row.polls_for_the_arrival,
            row.max,
            seen.len()
        );
    }
}

/// The counter-case: a FIFO queue's message group is not sampled. Its messages come over in
/// the order they became available — which for a group nothing has handed back is the order
/// they were sent in, from the group's head — and a batch a consumer RELEASES becomes
/// available again at the release, so the next receive resumes at the group's current head:
/// the members that have been waiting since their send, not the batch just handed back.
///
/// A receive asking for `VisibilityTimeout: 0` hands its batch straight back, which is how
/// this row releases one without waiting a window out.
#[tokio::test]
async fn a_fifo_group_resumes_at_its_current_head_after_a_release() {
    let case = "one message group holding more messages than one receive carries";
    let router = emulator();
    let url = create_ok(&router, "sampled-backlog.fifo", &fifo_attributes(&[])).await;
    let backlog = MAX_RECEIVE + 5;
    let mut sent = Vec::with_capacity(backlog);
    for ordinal in 0..backlog {
        let body = format!("ordered-{ordinal}");
        ok(
            &router,
            "SendMessage",
            json!({
                "QueueUrl": url,
                "MessageBody": body,
                "MessageGroupId": "one-group",
                "MessageDeduplicationId": format!("token-{ordinal}"),
            }),
        )
        .await;
        sent.push(body);
    }

    // Nothing has been handed back yet, so the group comes over from its head in send order.
    let head: Vec<String> = sent.iter().take(MAX_RECEIVE).cloned().collect();
    let first = polled(&router, &url, MAX_RECEIVE, &[]).await;
    assert_eq!(
        first, head,
        "case {case:?}: the first poll of a FIFO group must hand over its head in send order, \
         got {first:?}"
    );

    // That batch was released, so the group's head is now the oldest member it never handed
    // over: the next poll resumes there instead of serving the released head again.
    let waiting: Vec<String> = sent.iter().skip(MAX_RECEIVE).cloned().collect();
    let second = polled(&router, &url, MAX_RECEIVE, &[]).await;
    assert_eq!(
        second.iter().take(waiting.len()).cloned().collect::<Vec<String>>(),
        waiting,
        "case {case:?}: the poll after a release must resume at the group's current head, got \
         {second:?}"
    );

    // And no member is withheld behind the released ones: a consumer that keeps polling is
    // handed every message of the group.
    let mut reached: BTreeSet<String> = first.into_iter().chain(second).collect();
    for _ in 0..backlog {
        if reached.len() == backlog {
            break;
        }
        reached.extend(polled(&router, &url, MAX_RECEIVE, &[]).await);
    }
    let expected: BTreeSet<String> = sent.iter().cloned().collect();
    assert_eq!(
        reached, expected,
        "case {case:?}: repeated polls must reach every message of the group; missing {:?}",
        expected.difference(&reached).collect::<Vec<_>>()
    );
}
