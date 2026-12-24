// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite. It held a throwaway probe used while tracing this crate's array-job
//! teardown, whose rule is now driven by [`crate::array_estate_teardown`]; it asserts nothing.
//!
//! Why the file is here rather than gone: the tool set that wrote it can write a file but not
//! remove one, so `automod` declares it as an empty module, which runs no test. The next change
//! able to delete a path should delete it.
