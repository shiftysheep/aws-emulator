// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite the OWNING crate now carries.
//!
//! What it held — that the tag set Elastic Load Balancing holds for one of its resources (a
//! load balancer, target group, listener or rule, seeded by its create's `Tags` or written
//! by `AddTags`) is what the tagging index reports for it, selected by every `TagFilters`
//! and `ResourceTypeFilters` form and byte for byte in its values, and that a resource whose
//! last key `RemoveTags` withdraws leaves the index — needs the Resource Groups Tagging API
//! and Elastic Load Balancing and nothing else, a pair the tagging crate already holds as a
//! dependency because it projects that owner's tag sets.
//!
//! It moved there, row for row, as
//! `services/service-com-amazonaws-resourcegroupstaggingapi-resourcegroupstaggingapi-20170126/tests/all/elbv2_tags_reach_the_tagging_index.rs`,
//! where it shares the harness of the sibling suite over the same two services
//! (`elb_tagged_resource_index`) rather than carrying its own copy of it. So nothing it
//! asserted is unasserted now.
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
