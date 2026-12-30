// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned, over a WIDER table, by the
//! crate that owns the resource it drove.
//!
//! It read what an `AWS::Lambda::EventSourceMapping` whose create AWS Lambda refused reports on
//! its own `CREATE_FAILED` event — the resource-provider plugin's invalid-request opener before
//! the owning service's own sentence, and no such opener for a refusal of any other class. That
//! is exactly the rule
//! `service-com-amazonaws-cloudformation-cloudformation`'s own
//! `tests/all/lambda_event_source_mapping_refused_reason.rs` states, and its rows span more of
//! what the rule generalises over than this file's did: which part of the declaration AWS Lambda
//! refused (a role that may not receive from the queue, one that may receive but not delete, an
//! event source of a service no mapping polls, a function the endpoint holds nothing under, a
//! visibility timeout below the invoked function's own, and a batch past the ceiling a queue
//! gathers without a batching window), the STAGE the refused call was made at (the create and the
//! update of a mapping already deployed), and the OTHER class (a second mapping over records a
//! function is already mapped to, which is that service's conflict and carries that service's
//! sentence as it came). Every service it needs — CloudFormation, AWS Lambda, Amazon SQS and IAM
//! — that crate's own `tests/all/harness.rs` mounts beside each other on one engine, so nothing
//! of it needed this target's assembly.
//!
//! Why the file is left without items rather than deleted: this crate's one integration-test
//! target links every service crate of the workspace, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that does
//! not link blocks every release. `automod` compiles every file beside it, so this one is still
//! declared; it asserts nothing, on purpose.
