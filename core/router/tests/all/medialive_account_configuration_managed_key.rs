// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite the OWNING crate now carries.
//!
//! What it held — the key an account's MediaLive features are encrypted with, read over
//! MediaLive's account-configuration pair (GET and PUT /prod/accountConfiguration) and
//! checked against the KMS key the account is left using when it configured none of its own,
//! over the Regions a read is signed for, the number of reads, what the account has
//! configured and which of the two services asked for the managed key first — needs MediaLive
//! and KMS and nothing else, which is a pair the OWNING crate's own test binary can mount on
//! one engine.
//!
//! It moved there, row for row, as
//! `services/service-com-amazonaws-medialive-medialive/tests/all/account_configuration_managed_key_with_kms.rs`,
//! beside `.../account_configuration_managed_key.rs`, which pins the other side of the same
//! rule: MediaLive mounted alone, with no KMS to ask, naming no key at all.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite that needs one service crate and one other belongs in that service's
//! test binary, which no such limit bounds.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
