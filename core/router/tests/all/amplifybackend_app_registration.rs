// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own
//! test target already links, so it now lives in that crate.
//!
//! What it held — AmplifyBackend's app-identity gate driven through Amplify's real
//! `CreateApp`: an id Amplify holds no app for refused as invalid input by an
//! app-addressing read and as the missing app by `CreateBackend`, and an app Amplify DID
//! mint reaching its own resources, where a resource missing inside it is that resource's
//! own 404 — needs AmplifyBackend and Amplify and nothing else: it mounted those two on a
//! router of its own rather than the assembled one, and the AmplifyBackend crate depends on
//! the Amplify crate already, because an `AppId` is minted by Amplify's `CreateApp` and by
//! nothing else.
//!
//! It moved, assertion for assertion, into
//! `services/service-com-amazonaws-amplifybackend-amplifybackend/tests/all/amplify_registry.rs`
//! — the module that already owns the Amplify app registry this gate reads — where both
//! services are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them. So nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures: a suite that needs ONE service's own estate belongs in that service's
//! test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
