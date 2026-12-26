// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the API it
//! reads.
//!
//! It drove the SELECTION the Resource Groups Tagging index answers with over a DynamoDB
//! estate whose tags DynamoDB itself holds — every `TagFilters` form, the Region the
//! answer is scoped to, and the two summary operations — on a router carrying just those
//! two services over one engine, which it built itself rather than through
//! `aws_emulator_router::build_router`. The tagging crate's own test target already mounts
//! both of them that way (`tests/all/dynamodb_tagged_resource_index.rs` does), so the
//! suite now sits beside that sibling as
//! `services/service-com-amazonaws-resourcegroupstaggingapi-resourcegroupstaggingapi-\
//! 20170126/tests/all/dynamodb_native_tags_reach_the_tagging_index.rs` — same rule, same
//! rows, same reads, byte for byte but for the import of the service under test.
//!
//! It is relocated rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget: a suite the services of one crate's own closure can state end to end belongs in
//! that crate.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
