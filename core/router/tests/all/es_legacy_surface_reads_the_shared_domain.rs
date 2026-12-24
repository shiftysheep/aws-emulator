// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED, kept because `automod` declares one module
//! per `.rs` file under `tests/all/` and nothing in this checkout can remove a file.
//!
//! It drove the rule that a domain is ONE resource published through TWO API versions: every
//! read of the legacy 2015-01-01 surface resolves a domain the 2021-01-01 surface created and
//! reports the configuration that create recorded — the single describe, the batch describe,
//! the configuration read, the listing and its `EngineType` filter, the tag read and the
//! compatible-version read, with a name neither surface holds as the control row.
//!
//! Every row of it now lives in the crate that owns the surface being read, as
//! `services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/tests/all/shared_opensearch_domain_reads.rs`,
//! which mounts BOTH `es` surfaces and Amazon CloudWatch Logs on one engine in its own test
//! target — so the last axis that kept this suite here, a log-publishing option ENABLED against
//! a log group that service holds and whose resource policy admits this service's delivery, is
//! a row there too.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! suite whose services one service crate's own test target already links is code this binary
//! pays for and nothing in it needs. It asserts nothing, on purpose.
