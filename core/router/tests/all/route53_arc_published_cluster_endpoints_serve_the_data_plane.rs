// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the data plane it
//! drove, as
//! `services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/tests/all/published_cluster_endpoints_are_redundant.rs`,
//! with every base, every published entry, both writes and every assertion it carried.
//!
//! Each of its calls reached Route 53 ARC's cluster data plane or the recovery-control config
//! plane that mints the cluster, the control panel and the routing controls its rows address —
//! and the data-plane crate DEPENDS on the config-plane crate and mounts both planes over one
//! engine in its own harness (`tests/all/common.rs::emulator_at`) — so the suite needed no
//! service this crate alone assembles. Moved there, it also drops its copies of that harness
//! (the router, the signed call per plane, the ARN path segment and the published authority) and
//! reads the cluster, the panel and the controls through the shared one. Its two siblings,
//! `route53_arc_cluster_refusal_shapes_are_stated_once` and
//! `route53_arc_cluster_data_plane_refusal_statuses`, were retired here for the same reason.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs a
//! single crate's services costs that budget nothing where it belongs. `automod` declares it as
//! an empty module, which runs no test.
