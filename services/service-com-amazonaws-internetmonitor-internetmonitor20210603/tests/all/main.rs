// SPDX-License-Identifier: CC0-1.0

//! Single integration-test target for this crate: every `tests/all/<name>.rs` is one
//! suite, picked up automatically.

automod::dir!("tests/all");
