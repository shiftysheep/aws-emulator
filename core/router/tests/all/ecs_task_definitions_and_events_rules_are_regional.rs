// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target mounts, so it now lives there.
//!
//! What it read — Amazon ECS task definitions and Amazon EventBridge rules are REGIONAL, so a
//! revision registered through one Region's endpoint is listed, described and runnable there
//! and nowhere else (a family alone and a `family:revision` naming nothing away from home, a
//! full ARN refused as the invalid parameter it is), each Region numbering its own family's
//! revisions from one, and a rule put on one Region's bus answering
//! `ResourceNotFoundException` and appearing in no other Region's listing — moved UNCHANGED,
//! every row and every assertion, to
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/\
//! regional_task_definitions_and_event_rules.rs`. It mounts Amazon ECS and EventBridge on one
//! engine exactly as `core/router/src/lib.rs` mounts them, and that crate's own test target
//! mounts both (EventBridge is one of its `[dev-dependencies]`, because this service publishes
//! its task events onto that service's default bus), as its sibling event suites there already
//! do.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a suite whose
//! services the owning crate can mount itself costs that budget for nothing.
//!
//! What is left is this file, and only because the fixer tool set that performed the move can
//! write a file but not remove one. `automod` declares it as an empty module, which runs no
//! test; the next change able to delete a file should delete it.
