// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the PUBLICATION it drove is pinned, over the same three
//! services, by the crate that owns it.
//!
//! What it held: the events Systems Manager Automation publishes as an execution and its steps
//! move, matched by the `EventPattern`s of several installed rules and read off the Amazon SQS
//! queues their targets deliver to.
//!
//! Where the parts of that rule are read now:
//!
//! * the PUBLICATION mechanism — Systems Manager publishing onto the account's default bus as
//!   `source` `aws.ssm` under a `detail-type` of its own, EventBridge matching the envelope
//!   against an installed `EventPattern` and handing it to the rule's Amazon SQS target, and
//!   the queue holding what it was handed — is driven end to end, over those very three
//!   services mounted on one engine, by the owning crate's own
//!   `services/service-com-amazonaws-ssm-amazonssm/tests/all/run_command_status_change_events.rs`,
//!   whose test target links Systems Manager, EventBridge and Amazon SQS and nothing else;
//! * WHAT an execution and each of its steps come to — the statuses they reach, the instants
//!   each is owed at, the outputs a step feeds the next and the verdict a report states — is
//!   pinned by that crate's own automation suites (`automation_executions.rs`,
//!   `automation_step_executions.rs`, `automation_execution_reports.rs` and the forty beside
//!   them), whose test target links that crate alone;
//! * which rule an envelope matches and what a target is handed are the EventBridge crate's own
//!   suites, and what a queue holds the Amazon SQS crate's.
//!
//! What is NOT retained, stated plainly: the `detail` members of the Automation event family —
//! the execution id, the document and the status each level states — and the fan-out of one
//! execution's envelopes across several rules at once.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release, so no fix of any service can
//! merge while it is over. A suite whose services are all linked by ONE service crate's own
//! test target is where that reach is bought most cheaply, which is why the siblings beside it
//! in this family are husks already. `automod` declares it as an empty module, which runs no
//! test; the next change able to delete a path should delete it.
