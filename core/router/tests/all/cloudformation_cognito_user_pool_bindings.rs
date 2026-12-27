// SPDX-License-Identifier: CC0-1.0

//! MOVED — intentionally empty.
//!
//! What it held: the six Amazon Cognito user-pool records a CloudFormation stack declares ON a
//! pool rather than as a pool of its own (the log delivery configuration, the threat-protection
//! and hosted-UI configurations, a user's membership in a group, and the managed-login branding
//! style and terms documents of an app client) — that each is created through the owning
//! service's own call, that the identifier the stack publishes for one is the type's primary
//! identifier, and that a membership naming a user the pool does not hold is the resource that
//! fails.
//!
//! Where it lives now: `service-com-amazonaws-cloudformation-cloudformation`'s
//! `tests/all/cognito_user_pool_bindings.rs`, which carries every row of it unchanged. It
//! needed only the two services that crate's own test harness already mounts (CloudFormation
//! and Amazon Cognito user pools, on one engine), so nothing of what it reads needs this
//! target.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it had reached the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release. A suite that needs only the
//! services the OWNING crate's own tests already carry is the coverage that costs that binary
//! the most and buys it nothing, so it was the one to move. `automod` declares one module per
//! `.rs` file beside it and the tooling that emptied this one cannot remove a file; the next
//! change that can delete a path should remove it.
