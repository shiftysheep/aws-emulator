// SPDX-License-Identifier: CC0-1.0

//! Single integration-test target for this crate.
//!
//! Put a new suite at `tests/all/<name>.rs`: `automod` declares one `mod <name>;` for every
//! file beside this one, so there is nothing to declare here.

automod::dir!("tests/all");
