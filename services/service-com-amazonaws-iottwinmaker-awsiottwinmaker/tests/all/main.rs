// SPDX-License-Identifier: CC0-1.0

//! Single integration-test target for this crate.
//!
//! Put a new suite at `tests/all/<name>.rs` and it is compiled automatically:
//! `automod::dir!` declares one module per file in that directory, so no
//! declaration list is kept here and two concurrent changes adding a suite cannot
//! collide over one.
//!
//! A suite left at the top level of `tests/` fails the build.

automod::dir!("tests/all");
