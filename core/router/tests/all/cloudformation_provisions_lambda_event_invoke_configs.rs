// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's driving of an `AWS::Lambda::EventInvokeConfig`
//! declaration, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! The rule it drove is pinned, over its own table, by the CloudFormation crate's own
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/lambda_event_invoke_config_stack.rs`
//! — the configuration `PutFunctionEventInvokeConfig` writes on the qualifier a declaration
//! names, read back through `GetFunctionEventInvokeConfig`, over the destination slots the
//! declaration states and the retry count and event age beside them, plus the revision applied
//! in place and the delete that takes the configuration away. That suite mounts AWS Lambda
//! beside CloudFormation in the owning crate's own target, so nothing this file drove is
//! unasserted.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land, and a second driving of a rule the
//! owning crate already pins over a table is the first thing to go.
//!
//! The two suites that NAME this one in their headers
//! (`lambda_async_failure_record_names_its_own_event.rs`,
//! `s3_notification_swallowed_refusal_is_a_clean_invocation.rs`) read nothing from it; they
//! carry their own rows and are unaffected.
