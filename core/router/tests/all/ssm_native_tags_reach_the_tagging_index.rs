// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite the OWNING crate now carries.
//!
//! What it held — that the tag set Systems Manager holds for one of its resources (an SSM
//! parameter, document or patch baseline, seeded by its create's `Tags` or written by
//! `AddTagsToResource`) is what the tagging index reports for that resource in the Region it
//! lives in, keyed by the ARN that service mints, selected by every `TagFilters` and
//! `ResourceTypeFilters` form, summarised by `GetTagKeys`/`GetTagValues`, and withdrawn by
//! `RemoveTagsFromResource` — needs the Resource Groups Tagging API and Systems Manager and
//! nothing else, a pair the tagging crate already holds as a dependency because it projects
//! that owner's tag sets.
//!
//! It moved there, row for row, as
//! `services/service-com-amazonaws-resourcegroupstaggingapi-resourcegroupstaggingapi-20170126/tests/all/ssm_native_tags_reach_the_tagging_index.rs`,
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
