// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests, as
//! `services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/tests/all/one_refusal_per_class.rs`,
//! with every row and every assertion it carried.
//!
//! Each of its calls reached Route 53 ARC's cluster data plane or the recovery-control config
//! plane that mints the cluster, the control panel, the routing controls and the safety rule
//! the rows address — and the data-plane crate DEPENDS on the config-plane crate and mounts
//! both planes in its own harness (`tests/all/common.rs::emulator`) — so the suite needed no
//! service this crate alone assembles. Moved there, it also drops its copy of that harness and
//! reads the fleet, the deployed rule and the refusal through the shared one.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs a
//! single crate's services costs that budget nothing where it belongs. `automod` declares it as
//! an empty module, which runs no test.
