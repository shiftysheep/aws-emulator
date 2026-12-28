// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the end-to-end driving of the CLOUDWATCH LOGS LOG GROUP target,
//! kept because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! What it held: a RUNNING pipe with an Amazon SQS source and a log-group target, asserted on
//! what the group came to hold — one log event per consumed record, carrying the payload the
//! target stage was handed (the record envelope, or what the target's `InputTemplate` rendered),
//! in the stream `PipeTargetCloudWatchLogsParameters.LogStreamName` names and at the instant its
//! `Timestamp` names, each used as configured or resolved against the record, with the record
//! then leaving the queue.
//!
//! That rule is pinned row for row, over the same axes and over the GRANT the delivery is
//! decided by as well, by the owning crate's own suite —
//! `services/service-com-amazonaws-pipes-pipes/tests/all/pipe_execution_role.rs`, whose
//! `a_log_group_target_writes_each_payload_in_the_stream_and_at_the_instant_it_resolves` and
//! `a_log_group_delivery_is_authorized_on_the_stream_it_opens_and_writes` mount CloudWatch Logs,
//! IAM and Amazon SQS beside pipes on one engine and drive the same calls over the same wire.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links every
//! service crate and every router suite, and it had reached the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release — so a driving of a rule the
//! owning crate's own tests pin is coverage that costs this binary the most and buys the least.
//! It is to be removed by any change that can delete a path. It asserts nothing, on purpose.
