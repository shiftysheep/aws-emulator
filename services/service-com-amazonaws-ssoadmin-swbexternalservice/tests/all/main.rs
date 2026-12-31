// SPDX-License-Identifier: CC0-1.0

//! Single integration-test target for this crate.
//!
//! Put a new suite at `tests/all/<name>.rs` and there is nothing to declare: `automod`
//! declares one `mod <name>;` per file in this directory.
automod::dir!("tests/all");
