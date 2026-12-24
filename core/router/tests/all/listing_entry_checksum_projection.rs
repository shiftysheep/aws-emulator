// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns the writer it
//! needed beside the object store, as
//! `services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/tests/all/\
//! listing_entry_checksum_projection.rs`.
//!
//! It read what every Amazon S3 object-listing surface reports for a stored object's
//! checksum, with an Amazon AppFlow flow run as one of the writers — and Amazon S3 is a crate
//! the AppFlow crate already depends on and already mounts in its own suites, so the suite
//! needed no service this crate alone assembles. Every row, and the wire each of them drives,
//! moved across unchanged; the object store's own crate cannot host it, because the AppFlow
//! crate depends on that one and not the other way round.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
