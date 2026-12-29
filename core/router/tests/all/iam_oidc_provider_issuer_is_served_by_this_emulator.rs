// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a cross-service driving whose rows now live in the crate that
//! holds the identity provider.
//!
//! The suite that stood here registered one user pool of the Amazon Cognito user pools service
//! and one IAM OIDC provider for its issuer, then asserted that the `Url` a read of that
//! provider reports is the issuer the registration named, and DEREFERENCED a provider
//! registered for the address this emulator answers at:
//! `<Url>/.well-known/openid-configuration` and the key set that document locates are served at
//! the very authority and path the read reported, with the document stating that base as its
//! own issuer (RFC 8414 §3.3).
//!
//! Every one of those rows now runs in
//! `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/tests/all/iam_oidc_provider_issuer_is_served_here.rs`,
//! whose crate already links the IAM service the provider is registered through, so both ends
//! are still driven over both services' own wire on one shared engine. The IAM half of the
//! rule — which authority a read reports for each form of registered issuer, at every address
//! this emulator may be served at and at none — is a TABLE in that service's own crate
//! (`services/service-com-amazonaws-iam-awsidentitymanagementv20100508/tests/all/open_id_connect_announced_issuer_authority.rs`,
//! beside `open_id_connect_published_url.rs` and
//! `open_id_connect_registered_issuer_is_reported.rs`).
//!
//! Why it is empty rather than gone: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! suite whose every leg is pinned in a crate that links the services that leg needs is where
//! that reach is bought without losing coverage. It asserts nothing, on purpose.
