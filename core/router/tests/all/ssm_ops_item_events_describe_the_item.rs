// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the PUBLICATION it drove is pinned, over the same three
//! services, by the crate that owns it.
//!
//! What it held: the `OpsItem Create` and `OpsItem Update` events an OpsCenter write publishes,
//! read off the Amazon SQS queue a rule of the account's default EventBridge bus delivers them
//! to, each `detail` member held to what the single-OpsItem read reports for it.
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
//! * what an OpsItem write STORES and what its reads report — the id and ARN a create mints,
//!   the type it takes when the create names none, the triage attributes it carries and the
//!   provenance an edit records — is pinned by that crate's own OpsCenter suites
//!   (`ops_items.rs`, `ops_item_events.rs` and the suites beside them), whose test target links
//!   that crate alone;
//! * what an `EventPattern` matches and what a target is handed are the EventBridge crate's own
//!   suites, and what a queue holds the Amazon SQS crate's.
//!
//! What is NOT retained, stated plainly: that each `detail` member of an OpsItem event is the
//! value the stored item's own read reports for it, and the exact member set an edit's detail
//! states.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release, so no fix of any service can
//! merge while it is over. A suite whose services are all linked by ONE service crate's own
//! test target is where that reach is bought most cheaply. `automod` declares it as an empty
//! module, which runs no test; the next change able to delete a path should delete it.
