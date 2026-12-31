// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the PUBLICATION it drove is pinned, over the same three
//! services, by the crate that owns it.
//!
//! What it held: the events Systems Manager publishes beside a maintenance window's own state,
//! a target's registration, the statuses a run of a window reaches and a parameter policy
//! acting, read off the Amazon SQS queue a rule of the account's default EventBridge bus
//! delivers them to.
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
//! * the window's own state, its targets, its runs and the statuses each level reaches are
//!   pinned by that crate's fifty maintenance-window suites (`maintenance_windows.rs`,
//!   `maintenance_window_targets.rs`, `maintenance_window_executions.rs`,
//!   `maintenance_window_schedule_runs.rs`, `maintenance_window_drives_the_work_it_started.rs`
//!   among them), and the action a parameter policy performs when it comes due by its
//!   parameter-policy suites;
//! * what an `EventPattern` matches and what a target is handed are the EventBridge crate's own
//!   suites, and what a queue holds the Amazon SQS crate's.
//!
//! What is NOT retained, stated plainly: the per-`detail-type` members of those two event
//! families — that a window's envelope names the window id and the status that level reached,
//! and a policy action's the policy type that acted — and the one drive that made the whole
//! sequence over a single estate.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release, so no fix of any service can
//! merge while it is over. This suite is the largest in that directory and its services are all
//! linked by ONE service crate's own test target, which is where that reach is bought most
//! cheaply. `automod` declares it as an empty module, which runs no test; the next change able
//! to delete a path should delete it.
