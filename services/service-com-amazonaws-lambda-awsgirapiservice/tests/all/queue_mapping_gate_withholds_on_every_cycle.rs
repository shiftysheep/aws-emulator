// SPDX-License-Identifier: CC0-1.0

//! The `Enabled` gate of an Amazon SQS event source mapping driven REPEATEDLY — paused and
//! resumed again and again over one mapping's life — with every leg read through the objects the
//! mapped function's own handler writes into Amazon S3.
//!
//! The RULE pinned here: **"when true, the event source mapping is active. When false, Lambda
//! pauses polling and invocation" (`CreateEventSourceMapping$Enabled`, carried by
//! `UpdateEventSourceMapping` too) — so the gate is a SETTING of the mapping and not a one-shot
//! phase of its life: at every instant the mapping reads its queue exactly while it reports
//! `Enabled`, so each pause withholds the messages sent during it, with nothing taken off the
//! queue and no effect of the handler's, and each resume hands over exactly the messages that
//! pause withheld — however many pauses the mapping has already been through.**
//!
//! What this adds to the suites beside it, named so the delta is checkable:
//! [`crate::queue_mapping_gate_over_its_reported_objects`] drives the gate ONCE over the same
//! reports and the same wiring, [`crate::queue_mapping_cycle_under_its_own_poller`] drives it once
//! with no read of the mapping in between, and
//! [`crate::paused_mapping_withholds_across_a_long_pause`] varies how long one pause lasts. The
//! dimension reached only here is HOW MANY TIMES the gate is driven: a gate that only works the
//! first time — a poller that stands down for good, a resume that drains a backlog once and then
//! reads nothing, a withheld message handed over by the pause that follows rather than by the
//! resume — passes every suite beside this one.
//!
//! The rows differ along what the rule generalises over: how many records one batch may hold
//! (`BatchSize`), how many messages each pause withholds, and whether a round's backlog fits in
//! one batch or has to be handed over in several.
//!
//! Every wait is on a CONDITION with a generous deadline, and each absence leg keeps LOOKING over
//! a window of many poll intervals rather than trusting one look, so a loaded host delays a row
//! instead of weakening it.
//!
//! The suite RUNS a handler, so it takes this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;

use crate::event_source_mapping_pause_and_resume_delivery::set_enabled;
use crate::event_source_mapping_role_access::given_role;
use crate::event_source_mappings::{
    create_queue, get_mapping, given_enabled_mapping, send_message, STATE_ENABLED,
};
use crate::queue_mapping_gate_over_its_reported_objects::{
    awaited_drain, awaited_reports, awaited_waiting, consumer_statements, emulator,
    given_reporting_function, no_reports_for, reported_bodies,
};
use crate::s3_package_source::s3_ok;

/// One row: the batch the mapping reads under, what is sent while it polls to begin with, and
/// what each later PAUSE withholds — one entry per pause/resume cycle the row drives.
struct Row {
    case: &'static str,
    /// "The maximum number of records in each batch that Lambda pulls from your stream or queue"
    /// (`CreateEventSourceMapping$BatchSize`).
    batch_size: i64,
    /// The bodies sent while the created mapping polls: the calibration of the row, since an
    /// absence measured against a pipeline that delivers nothing would prove nothing.
    calibration: &'static [&'static str],
    /// The bodies sent during each pause, in the order the pauses happen.
    rounds: &'static [&'static [&'static str]],
}

/// Every row this suite drives: two mappings, each taken through the gate more than once.
const ROWS: [Row; 2] = [
    Row {
        case: "one record per batch, one message withheld per pause",
        batch_size: 1,
        calibration: &["cycles-calibration"],
        rounds: &[&["first-pause-alone"], &["second-pause-alone"]],
    },
    Row {
        case: "ten records per batch, a backlog withheld per pause",
        batch_size: 10,
        calibration: &["cycles-warm-first", "cycles-warm-second"],
        rounds: &[
            &["round-one-a", "round-one-b"],
            &["round-two-a", "round-two-b", "round-two-c"],
        ],
    },
];

/// Which message bodies a reading of the reports accounts for.
fn bodies_of(reported: &BTreeMap<String, usize>) -> BTreeSet<String> {
    reported.keys().cloned().collect()
}

/// RULE: the `Enabled` setting gates a queue mapping's reading at every instant of its life, so
/// every pause withholds what was sent during it and every resume hands exactly that over.
#[tokio::test]
async fn a_queue_mappings_gate_withholds_and_hands_over_on_every_cycle() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let bucket = format!("mapping-cycles-reports-{index}");
        s3_ok(&router, case, "PUT", &format!("/{bucket}"), &[]).await;
        let (source_url, source_arn) = create_queue(
            &router,
            case,
            &format!("mapping-cycles-source-{index}"),
            &json!({}),
        )
        .await;
        let role = given_role(
            &router,
            case,
            &format!("mapping-cycles-role-{index}"),
            Some(consumer_statements(&source_arn, &bucket)),
        )
        .await;
        let function = format!("mapping-cycles-reporter-{index}");
        given_reporting_function(&router, case, &function, &role, &bucket).await;

        let uuid = given_enabled_mapping(
            &router,
            case,
            &json!({
                "FunctionName": function,
                "EventSourceArn": source_arn,
                "BatchSize": row.batch_size,
                "Enabled": true,
            }),
        )
        .await;

        // The calibration leg: the created mapping polls, so what is sent now is reported by the
        // handler and deleted off the queue behind it.
        for body in row.calibration {
            send_message(&router, case, &source_url, body, None).await;
        }
        let delivered = awaited_reports(&router, case, &bucket, row.calibration).await;
        assert_eq!(
            bodies_of(&delivered),
            row.calibration.iter().map(|body| (*body).to_string()).collect(),
            "case {case:?}: expected the created mapping to have its handler report every \
             message it was sent and nothing else, the bucket holds reports for {delivered:?}"
        );
        awaited_drain(&router, case, &source_url).await;

        // And then the SAME gate, driven again and again: each pause withholds its own round and
        // each resume hands exactly that round over, with everything reported so far unchanged.
        let mut expected: BTreeSet<String> =
            row.calibration.iter().map(|body| (*body).to_string()).collect();
        for (round, bodies) in row.rounds.iter().enumerate() {
            let round = round + 1;
            set_enabled(&router, case, &uuid, false).await;
            for body in *bodies {
                send_message(&router, case, &source_url, body, None).await;
            }
            // Paused: nothing is taken off the queue — no message goes in flight — and the
            // handler reports nothing for the round, looked at over many poll intervals.
            let waiting = u32::try_from(bodies.len()).expect("a round sends few messages");
            awaited_waiting(&router, case, &source_url, waiting).await;
            no_reports_for(&router, case, &bucket, bodies).await;
            let withheld = reported_bodies(&router, case, &bucket).await;
            assert_eq!(
                bodies_of(&withheld),
                expected,
                "case {case:?}: pause {round} may leave the reports of the legs before it \
                 untouched and add none of its own, the bucket holds reports for {withheld:?}"
            );

            set_enabled(&router, case, &uuid, true).await;
            expected.extend(bodies.iter().map(|body| (*body).to_string()));
            let resumed = awaited_reports(&router, case, &bucket, bodies).await;
            assert_eq!(
                bodies_of(&resumed),
                expected,
                "case {case:?}: resume {round} must hand over exactly the messages pause {round} \
                 withheld and nothing outside what was sent, the bucket holds reports for \
                 {resumed:?}"
            );
            awaited_drain(&router, case, &source_url).await;
        }

        // The mapping a client reads back is the one that did it, still reporting the state its
        // last resume asked for.
        let read = get_mapping(&router, &uuid).await;
        assert_eq!(
            read.string("State").as_deref(),
            Some(STATE_ENABLED),
            "case {case:?}: expected the mapping to report the state its last resume asked for, \
             got {}",
            read.text()
        );
    }
}
