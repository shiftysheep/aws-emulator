// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts, so every rule it read is read there.
//!
//! It drove an `AWS::Lambda::Version` and an `AWS::Lambda::Alias` on a router carrying
//! CloudFormation, AWS Lambda and IAM — the three services
//! `service-com-amazonaws-cloudformation-cloudformation`'s own `tests/all/harness.rs` mounts
//! beside each other on one engine — so nothing it read needed this target's assembly. Each
//! rule it held is pinned in that crate, over a wider set of inputs:
//!
//! * the identifier a stack publishes for one of those resources being the one AWS Lambda
//!   MINTED, and a restated create-only property publishing another:
//!   `lambda_version_replacement.rs`, whose rows span each property of the type;
//! * an alias pointed at a version the function never published being refused by AWS Lambda,
//!   which fails that resource with that service's own refusal and leaves the stack
//!   `UPDATE_FAILED` or `UPDATE_ROLLBACK_COMPLETE` as the request asked:
//!   `failed_update_resource_rollback.rs`, whose rows span how many resources one update
//!   breaks and both ways a failure may be handled;
//! * an update taken from `UPDATE_FAILED` only by a caller that asks for the failed state to
//!   go on being preserved: `update_failed_stack_operations.rs`, beside
//!   `update_rollback_recovery.rs` and `update_rollback_of_a_refused_update.rs`;
//! * `AWS::Serverless::Function`'s `AutoPublishAlias` expanding into exactly those two
//!   resources, the version retained under a hashed logical id and the alias invoking it:
//!   `sam_generated_function_resources.rs`, beside the expansion's own tables in
//!   `state/sam.rs`.
//!
//! Why the file is left without items rather than deleted: this crate's one integration-test
//! target links every service crate of the workspace, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that
//! does not link blocks every release. `automod` compiles every file beside it, so this one is
//! still declared; it asserts nothing, on purpose.
