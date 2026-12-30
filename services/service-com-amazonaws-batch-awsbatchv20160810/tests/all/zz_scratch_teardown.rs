// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a scratch driving of an estate teardown, written to find why a
//! client that deletes its job queue and then the compute environment behind it is refused, and
//! kept only because the tool set that wrote it can write a file but not remove one.
//!
//! What it found is pinned as the rule it is by
//! [`crate::estate_teardown_in_the_documented_order`], over the states the associating queue can
//! be in and both of the relationship refusals this service answers, so it asserts nothing, on
//! purpose. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a path should delete it.
