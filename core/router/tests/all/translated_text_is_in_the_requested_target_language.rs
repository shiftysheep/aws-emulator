// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links.
//!
//! It read which LANGUAGE the text Amazon Translate answers with is written in, by asking
//! Amazon Comprehend's own identification engine in the same emulator, and mounted those two
//! services alone. The translate crate's own test target now links both, so the cases live
//! there, in `services/service-com-amazonaws-translate-awsshinefrontendservice-20170701/tests/
//! all/terminology_lifecycle.rs`, and this crate's one integration-test target, which links
//! every service crate, no longer compiles them: its compiled code has to stay inside the link
//! budget.
