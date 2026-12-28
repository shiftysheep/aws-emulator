// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite, intentionally: the rows it held are the ones
//! `db_instance_placement_zone_and_groups.rs` beside it holds.
//!
//! Both files were written for the same reason — the router's one integration-test target links
//! every service crate and had to come down inside the link budget, so the placement suite that
//! needed only services THIS target already mounts moved out of it — and they landed at once,
//! under two names. The sibling's rows are the ones kept: it drives the same two services over
//! the same seam, reads the covered and uncovered Availability Zones off Amazon EC2 rather than
//! writing them down, and refuses a security-group id the account holds no group for whichever
//! position it sits in. A second copy of that table would let the two drift, so this one asserts
//! nothing.
//!
//! The file is left without items because this fixer's tool set can write a file but not remove
//! one; the next change able to delete a file should delete it.
