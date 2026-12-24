// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's smoke test of an aliased Amazon Lex V2 bot estate
//! declared by a stack, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a stack declaring a bot, its locale and intents, the immutable version cut
//! from that locale and the alias pointing at it, each created in the Lex V2 model-building
//! plane that owns it, with `Fn::GetAtt` on the version resolving to the number that service
//! assigned — over both template spellings and the locale, build and alias variations.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land. The suite mounted CloudFormation
//! and the Lex V2 plane on one engine itself rather than through `core/router/src/lib.rs`,
//! which is the same assembly the CloudFormation crate's own harness makes: its rows belong in
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`, beside the
//! provisioning suites that crate already carries for other resource types, where they cost
//! this binary nothing. Nothing else in this directory reads anything from this file.
