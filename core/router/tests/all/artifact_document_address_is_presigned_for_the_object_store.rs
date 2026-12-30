// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do:
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The rule it would have read — that the document address AWS Artifact announces in
//! `documentPresignedUrl` states the OBJECT STORE's signing name in its credential scope and
//! still resolves back to the plane that published it — is read in the crates that own each
//! half, each of whose test targets links that crate alone, because this crate's one
//! integration-test target links every service crate of the workspace and is already at the
//! link budget the merge gate measures:
//!
//! * the SCOPE by `service-com-amazonaws-artifact-artifact`'s `document_presigned_url` suite,
//!   over every address its three announcing operations publish, and by the unit tests of
//!   that crate's `src/state/document_signature.rs`, which also read the published prefixes
//!   against the reserved data-plane namespace the claim rests on;
//! * the CLAIM by `service-com-amazonaws-s3-amazons3`'s `other_planes_presigned_addresses`
//!   suite — a presigned address under that namespace is not that store's, while every
//!   address that is stays its own, which is the half that would otherwise leave two
//!   claimants — and by the artifact crate's `document_data_plane` suite, which reads that the
//!   announced address serves its document.
