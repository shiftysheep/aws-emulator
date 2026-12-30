// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own
//! test harness mounts, and this crate's one integration-test target links every service
//! crate, so its compiled code has to stay inside the link budget.
//!
//! What it held, and where each half is carried:
//!
//! * that a revocation the Signer CONTROL plane recorded is reported at Signer's DATA
//!   plane endpoint, each entity by the identifier the request carried for it — by the
//!   data-plane crate's own
//!   `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/revocation_status.rs`,
//!   whose harness mounts BOTH views of the API on one engine behind one
//!   `MultiServiceRouter` (`SignerControlPlane::new` beside the data plane's own
//!   `EmulatedService::new`) and drives each request at the endpoint its credential scope
//!   names, so the records the control plane wrote are read back through the data plane
//!   exactly as they were here;
//! * that the two endpoints of the one `/revocations` route are two mounted services
//!   resolved from a request's credential scope, neither claiming the other's key — by
//!   that same crate's suite, module `endpoint_claim`, and, on the ASSEMBLED router, by
//!   [`super::modeled_path_claim_is_one_shared_reader`], which reads that route's claim
//!   with every service mounted beside the pair.
