// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is read in the crate that owns
//! the state machine, over a wider table, with the same three services mounted on the one
//! engine.
//!
//! It drove a `Task` state whose `Resource` names a Secrets Manager operation through the
//! AWS SDK integration family — the operation's own answer becoming the state's result
//! where the execution role carries the action it publishes, that service's base SDK
//! exception with its own authorization sentence where the role does not, and the identical
//! run repaired once the withheld action is added to the role.
//!
//! `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/secretsmanager_sdk_task_integration.rs`
//! mounts Step Functions, IAM and Secrets Manager on one engine exactly as
//! `core/router/src/lib.rs` mounts them and reads all of that: the per-operation answers
//! (`describeSecret`, `getSecretValue`, `listSecretVersionIds`, `putSecretValue`), the
//! refusal's error class, sentence, session principal and metadata, and the denied-then-
//! granted lifecycle through `PutRolePolicy` — and it varies more than this suite did, over
//! the form the request addresses the secret in, an explicit `Deny` beside a grant, and
//! both workflow types (`STANDARD` read back through `DescribeExecution`, EXPRESS answered
//! by `StartSyncExecution` itself).
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
