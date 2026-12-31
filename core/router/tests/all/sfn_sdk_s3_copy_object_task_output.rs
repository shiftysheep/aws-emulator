// SPDX-License-Identifier: CC0-1.0

//! Deliberately empty, and never held a suite: the rule it is named for — that a `Task` state
//! whose `Resource` names the AWS SDK integration for an Amazon S3 copy puts out exactly the
//! output members the service's own answer carried, so each version id is reported only where
//! the bucket it reads addresses the version by one — was written beside the service that
//! renders it, as
//! `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/s3_copy_object_task_output.rs`
//! and the `sdk_task_answer_fidelity.rs` suite next to it, where Step Functions, IAM and
//! Amazon S3 are mounted on one engine.
//!
//! The one test target that links every service of this workspace stands at the linker's
//! reach limit, so a suite whose services are all reachable from one service crate's own test
//! router does not belong in it. This file is kept only because `automod` declares one module
//! per `.rs` file beside it, the way the tree's other relocated suites are
//! (`core/router/tests/all/s3_address_forms.rs`); it asserts nothing, on purpose.
