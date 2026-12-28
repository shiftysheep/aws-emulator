// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite the OWNING crate now carries.
//!
//! What it held — that a CloudWatch Logs resource has ONE tag set whichever tagging plane
//! writes it (a log group tagged through `TagResources` reports those pairs from CloudWatch
//! Logs' own `ListTagsForResource`, a pair written there or seeded by `CreateLogGroup$tags`
//! is what `GetResources` discovers the group by, and either plane's untag edits that same
//! set), and that an ARN the owning service will not take is a per-resource
//! `FailedResourcesMap` entry carrying that service's own answer with HTTP 200 overall —
//! needs the Resource Groups Tagging API and CloudWatch Logs and nothing else, a pair the
//! tagging crate already holds as a dependency because it writes through that owner.
//!
//! It moved there, row for row, as
//! `services/service-com-amazonaws-resourcegroupstaggingapi-resourcegroupstaggingapi-20170126/tests/all/logs_native_tags_meet_the_tagging_api.rs`,
//! beside the sibling suites of the other owning namespaces
//! (`dynamodb_native_tags_reach_the_tagging_index`, `ec2_native_tags_meet_the_tagging_api`).
//! So nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite that needs one service crate and one other belongs in that service's
//! test binary, which no such limit bounds.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
