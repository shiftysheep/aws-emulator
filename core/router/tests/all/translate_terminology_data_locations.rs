// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links.
//!
//! It read where the locations Amazon Translate announces for a custom terminology's files
//! lead — the terminology is Amazon Translate's and the object behind the announced location
//! is the object store's — and mounted those two services alone. The translate crate's own
//! test target already links both, so the cases now live there, in
//! `services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/tests/all/
//! terminology_lifecycle.rs`, and this crate's one integration-test target, which links every
//! service crate, no longer compiles them: its compiled code has to stay inside the link
//! budget.
