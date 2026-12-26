// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — the husk of a scratch driving used while this crate's wide-array settling was
//! being traced.
//!
//! What it held is now `wide_array_settles_while_the_client_makes_no_call.rs`, which drives the
//! same estate as a RULE over a table of reservations rather than as one hand-timed run, so nothing
//! it exercised is unexercised now.
//!
//! Why it is a file rather than nothing: the tool set that wrote it can write a file but not remove
//! one. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a path should delete it. It asserts nothing, on purpose.
