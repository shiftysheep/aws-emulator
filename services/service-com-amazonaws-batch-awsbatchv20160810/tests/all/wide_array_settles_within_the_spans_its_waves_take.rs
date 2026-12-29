// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a scratch driving of a wide array job against a capacity-capped
//! Fargate queue, written to find where a client polling the array parent spends its wait and kept
//! only because the tool set that wrote it can write a file but not remove one.
//!
//! The rule it probed — a published maximum holds exactly as many of an array's children at once
//! as their reservations fit it and holds the rest back until one of them has stopped, so the
//! array drains in the waves that division makes — is pinned over a table of widths, maxima and
//! reservations by [`crate::fractional_vcpu_reservations_fill_the_published_maximum`], and driven
//! at the widths of a sharded fan-out by
//! [`crate::wide_array_drains_under_its_capacity_cap`] and
//! [`crate::wide_array_drains_in_the_waves_its_cap_divides_it_into`]. It asserts nothing, on
//! purpose; the next change able to delete a path should delete it.
