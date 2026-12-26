// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness already mounts, so it now lives in that crate —
//! `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/revocation_status.rs`,
//! module `owner_mounted`, which reads it as it was written here: the same rows, the same
//! repeated reads, the same phase that mounts the writer on the engine the reads ran on.
//!
//! Why it moved: this crate's one integration-test target links every service crate of the
//! workspace plus every suite beside this one, and its compiled code has to stay inside the
//! link budget. A suite whose services are a crate's own dependency closure is read there,
//! where it costs that binary nothing.
