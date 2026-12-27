// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — the husk of a scratch driving used while the budget a client polling a
//! capacity-capped pair of jobs spends was being measured.
//!
//! What it held is now `capacity_cap_serialises_two_jobs_for_a_watching_client.rs`, whose second
//! test states that budget as arithmetic over the band such programs are written in instead of
//! spending it, and whose first test drives the observable half end to end.
//!
//! Why it is a file rather than nothing: the tool set that wrote it can write a file but not remove
//! one. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a path should delete it. It asserts nothing, on purpose.
