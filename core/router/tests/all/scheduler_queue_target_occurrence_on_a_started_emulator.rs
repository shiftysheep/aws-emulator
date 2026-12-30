// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the OWNING
//! crate pins in process.
//!
//! What it held: at the instant its `ScheduleExpression` names, an `ENABLED` schedule whose
//! `Target.Arn` names an Amazon SQS queue acts as `Target.RoleArn` and sends that queue a
//! message whose body is `Target.Input` verbatim, carrying the message group a FIFO queue's
//! `Target.SqsParameters` states and no such attribute for a standard queue — the occurrence
//! owed to the clock whether or not a consumer has called.
//!
//! Who holds that rule now, over the same rows and a wider table, on a router assembled inside
//! the test process: the owning crate's own suites, which this file's own header named —
//! `services/service-com-amazonaws-scheduler-awschronosservice/tests/all/`
//! `queue_target_message_group.rs`, `queue_target_long_poll_consumer.rs` and
//! `owed_occurrences_reach_a_watching_consumer.rs` — plus `queue_target_dead_letter.rs` and
//! `queue_target_served_url.rs` beside them.
//!
//! The axis this file alone added was the STARTED binary: the built emulator on its own TLS
//! port with request authentication on. That axis is one rule of the EMULATOR rather than of
//! this service — a call a handler or a clock makes through the emulator's own callback is
//! served on the binary a client starts — and this directory re-drove it once per service. The
//! suites that keep it are [`super::boot_serve`] for the served front door itself,
//! [`super::rds_s3_export_grant_on_an_authenticating_router`] for a handler's own hop and
//! [`super::alarm_state_change_reaches_its_queue_on_the_assembled_router`] for a publication the
//! clock owes with no request in flight, with
//! [`super::events_ecs_target_launch_on_the_started_binary`] driving a clock-made delivery on
//! the started binary itself.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the merge gate measured that binary's code reach at the
//! whole of the limit the x86-64 release links under — a binary that does not link blocks every
//! release, and the gate refuses every fix until it is smaller. A second driving of a rule the
//! owning crate already pins over a wider table is what gives way first, exactly as the husks
//! beside this file record.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to remove a path should delete it.
