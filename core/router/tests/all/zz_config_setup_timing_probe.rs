// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the probe this directory's measurement of the AWS Config
//! bring-up was taken with.
//!
//! What it held: the Config recorder, delivery channel, Lambda evaluator and custom-rule
//! bring-up driven over one assembled router, with the wall clock of each leg reported, which
//! is how the cost of an observation of a recorded resource TYPE was measured against the
//! number of resources the account holds. It asserted no rule — it measured — so it is a husk
//! like the other `zz_*` probes beside it rather than a suite: this crate's one integration
//! test target links every service crate of the workspace, and a file that pins nothing is
//! where that binary's reach is bought most cheaply.
//!
//! Where the rule it was taken for is pinned:
//! `services/service-com-amazonaws-configservice-starlingdoveservice/tests/all/observation_cost_is_bounded_by_the_account.rs`
//! pins IN PROCESS that one observation of a resource type re-reads a bounded number of the
//! resources already recorded, that the turns come round, and that a resource created next is
//! listed by the very next read with every resource already recorded still beside it.
//!
//! The file stays because `automod` declares one module per `.rs` file beside it and the
//! tooling that emptied this one cannot remove a file; the next change to touch this directory
//! should delete it.
