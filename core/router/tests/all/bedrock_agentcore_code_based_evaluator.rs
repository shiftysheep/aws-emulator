// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — an on-demand evaluation whose code-based evaluator names a function AWS
//! Lambda holds and cannot execute being reported UNRATED, with the reason and the context it
//! was asked about rather than a score nothing produced — needs the AgentCore control plane,
//! the AgentCore data plane and AWS Lambda, which are all normal dependencies of the crate
//! that OWNS `Evaluate` and are already mounted by that crate's own code-based-evaluator
//! harness. It moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/tests/all/code_based_evaluator_unrunnable_function.rs`,
//! which drives the same case over the same three services on one shared engine, beside the
//! sibling suite that pins what an evaluator whose function DOES answer reports — so nothing
//! it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures — a binary that does not link blocks every release: a suite whose
//! services the OWNING crate's own test harness already mounts belongs in that crate's test
//! binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
