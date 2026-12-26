// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a `zz_diag_*` probe, kept because `automod` declares one
//! module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove an Auto Scaling instance refresh running under `CheckpointPercentages` against the
//! emulator a customer STARTS — the built binary on its own TLS port, every call signed as an
//! SDK signs it — and read the checkpoint announcement off the Amazon SQS target of a rule
//! matching it. The call shapes and the fixture it was driven by stay in
//! [`crate::zz_diag_router_checkpoint`], which the Elastic Beanstalk worker-tier suite beside it
//! drives its own started-binary calls through.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release, and the gate refuses every
//! fix while it is over. The probes of this directory are where that reach is bought most
//! cheaply, and a probe driven through the heaviest harness in this target — the started binary,
//! signed call by signed call — is the most expensive of them. It asserts nothing, on purpose.
