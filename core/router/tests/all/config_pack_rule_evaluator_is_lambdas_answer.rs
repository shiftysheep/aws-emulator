// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite that MOVED into the OWNING crate.
//!
//! What it held — WHICH Config Custom Lambda rule a conformance pack's deployment can create:
//! a pack whose declared evaluator the account does not hold, or holds with a policy admitting
//! nobody, settles `CREATE_FAILED` with the reason and creates no stack and no rule, while one
//! whose evaluator Lambda holds and whose policy carries the documented grant to the Config
//! service principal deploys `CREATE_COMPLETE` with a stack ARN and the rule readable through
//! `DescribeConfigRules`, with an Amazon Web Services-owned rule as the control — now lives,
//! row for row and assertion for assertion, in
//! `services/service-com-amazonaws-configservice-starlingdoveservice/tests/all/pack_rule_evaluator_is_lambdas_answer.rs`.
//! That crate mounts AWS Lambda beside Config on one engine in its own integration tests (it
//! already does so for the Custom Lambda rule suites beside it), so every row — including the
//! per-row `GetFunctionConfiguration` cross-check that keeps Config's answer and Lambda's facts
//! from drifting apart — is driven there unchanged. Nothing it asserted is unasserted now.
//!
//! It is retired from here rather than kept because this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A suite whose services the OWNING crate already mounts is where
//! that reach is bought most cheaply.
//!
//! What is left is this file, and only because `automod` declares one module per `.rs` file
//! beside it and the tooling that emptied this one cannot remove a file; `automod` declares it
//! as an empty module, which runs no test, and the next change to touch this directory should
//! delete it.
