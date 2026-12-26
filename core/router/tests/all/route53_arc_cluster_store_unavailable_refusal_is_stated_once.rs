// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests, as
//! `services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/tests/all/store_unavailable_refusal.rs`,
//! with every row and every assertion it carried.
//!
//! Each of its calls reached Route 53 ARC's cluster data plane or the recovery-control config
//! plane that mints what that data plane serves — and the data-plane crate DEPENDS on the
//! config-plane crate and mounts both planes in its own harness
//! (`tests/all/common.rs::emulator`) — so the suite needed no service this crate alone
//! assembles.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs a
//! single crate's services costs that budget nothing where it belongs. `automod` declares it as
//! an empty module, which runs no test.
