// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite: it holds no test, and nothing of the router is driven here.
//!
//! What belongs to it is driven in the OWNING crate instead — the add-on configuration round
//! trip in `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/
//! addon_configuration_reaches_the_workload.rs` and the autoscaler verdicts in that crate's
//! `autoscaler_verdict_differential.rs` — because this test target links every service crate
//! of the workspace, so a second copy of a chain already pinned there is reach spent twice.
//! What belongs in this target is only what needs more than one service to be answered at
//! all.
