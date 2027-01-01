// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It held the cover for a launch whose `CapacityReservationTarget` names a Capacity Reservation
//! RESOURCE GROUP: the refusal for an ARN that is no reservation pool, and the member reservation
//! a pool-targeted launch runs in. That needs Amazon EC2 and Resource Groups and nothing else, and
//! the EC2 crate already takes Resource Groups as a test-only dependency for the sibling cover
//! about the same pair, so the suite now lives beside it at
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/capacity_reservation_group_target_resolves_in_resource_groups.rs`,
//! mounting the same two services on one engine through that crate's shared harness.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite, and its compiled code has to stay inside the link budget the
//! release is built under.
