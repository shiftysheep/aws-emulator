// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own
//! test harness mounts, and this crate's one integration-test target links every service
//! crate, so its compiled code has to stay inside the link budget.
//!
//! What it held, and where each half is carried:
//!
//! * that a revocation written through the Signer CONTROL plane — `RevokeSignature` on a
//!   signing job, `RevokeSigningProfile` on a profile version — is reported by whichever
//!   service serves the read, for a job's signature, for a profile version, and for a
//!   signature made either side of a profile revocation's effective instant — by the
//!   data-plane crate's own
//!   `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/revocation_status.rs`,
//!   whose harness mounts both views of the API on one engine behind one
//!   `MultiServiceRouter` and reads each case at both endpoints, and by the control-plane
//!   crate's `tests/all/revocation_status.rs`, which tables the same entities and
//!   effective-instant offsets;
//! * that a request signed for the `signer` scope reaches the control plane whichever
//!   endpoint host it was addressed to, while the data plane claims the key of its own
//!   endpoint alone — by that same data-plane crate's suite, module `endpoint_claim`, and,
//!   on the ASSEMBLED router, by [`super::modeled_path_claim_is_one_shared_reader`].
