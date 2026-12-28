// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that the Easy DKIM setup of an identity — the tokens its owner
//! publishes in DNS, whether the service has found them, and whether messages from the
//! identity are signed — belongs to the ACCOUNT's identity rather than to the API that
//! recorded it: the same token set, the same signing flag and the same state in each API's
//! own spelling from every email API of the account, a second ask handing back the setup the
//! first one minted, an address reporting the setup of the domain that covers it, and an
//! identity the account does not hold absent from the required map.
//!
//! The four services sharing the `ses` signing name are mounted on one engine, and the same
//! rows are driven over the same in-process transport, in the crate that owns the v2 surface:
//! `services/service-com-amazonaws-sesv2-simpleemailservice-v2/tests/all/
//! easy_dkim_shared_across_surfaces.rs`, whose test target links those crates alone — all
//! four are dependencies of it already, beside the suite holding the neighbouring rule there
//! (`identity_policies_and_easy_dkim_shared_across_surfaces.rs`), and it takes its XML
//! readers and its query-component encoder from the ones that crate's own test binary states
//! once, so the move grew no second copy of them.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the x86-64 link budget a release is
//! refused past: a suite a single service crate's target can run belongs in that crate.
