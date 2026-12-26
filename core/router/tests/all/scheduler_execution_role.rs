// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, so every rule it read is read there, over wider input sets.
//!
//! What it held: that `Target$RoleArn` is resolved on every write that HANDS EventBridge
//! Scheduler a role — a create, and an update stating a role differing from the one the
//! schedule already carries — so such a write is refused 400 `ValidationException` with the
//! service's fixed execution-role sentence, and stores nothing, unless this account holds
//! that role under a trust policy admitting the scheduler service principal; an update
//! re-stating the role the schedule already carries is served whatever became of it; and a
//! refused update leaves the schedule as the last accepted write left it.
//!
//! Its own header gave the reason it lived here — "a single-service router has no IAM to
//! ask" — which no longer holds: the scheduler crate's suites mount IAM (and Amazon SQS, and
//! KMS) beside EventBridge Scheduler on ONE engine and drive every one of those rows over the
//! wire. Where each half is read now, in
//! `services/service-com-amazonaws-scheduler-awschronosservice/tests/all/`:
//!
//! * `execution_role_on_update.rs` — WHERE the role is resolved, over a role this account
//!   does not hold, one absent under the path the ARN names, another account's, one that
//!   trusts a different service, and one deleted after the create, with the assumable role as
//!   its control;
//! * `execution_role_trust_conditions.rs` — the trust policy's own shape and conditions, over
//!   each operator, each condition key the assume carries, the resource the value names, and
//!   the statements' effects, including the `Deny` forms;
//! * `unchanged_execution_role_on_update.rs` — the update that re-states the schedule's own
//!   role;
//! * `unresolvable_execution_role.rs` — the ARNs no role of any account could be held under,
//!   up to the member's own `@length` maximum;
//! * `pass_role_authorization.rs` — what the CALLER must be allowed to hand a role over.
//!
//! Why it is empty rather than deleted: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A second driving of rules five crate suites already span is where
//! that reach is bought most cheaply. It asserts nothing, on purpose.
