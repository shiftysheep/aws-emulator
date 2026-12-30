// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness already mounts, so it now lives in that crate —
//! `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/revocation_status.rs`,
//! module `regional_scope`, which reads it as it was written here: the same three regions,
//! the same reads at each of them, at both endpoints of the one `/revocations` route.
//!
//! Why it moved: this crate's one integration-test target links every service crate of the
//! workspace plus every suite beside this one, and its compiled code has to stay inside the
//! link budget. A suite whose services are a crate's own dependency closure is read there,
//! where it costs that binary nothing. What the two endpoints report for ONE region, and
//! which service claims a `/revocations` request, moved to that same crate for the same
//! reason (modules `endpoint_claim` and the suite's own revocation tables); what the
//! ASSEMBLED router claims for that route is
//! `all/modeled_path_claim_is_one_shared_reader.rs`'s subject and stays here.
