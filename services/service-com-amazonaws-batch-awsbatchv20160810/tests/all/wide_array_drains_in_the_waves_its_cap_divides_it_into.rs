// SPDX-License-Identifier: CC0-1.0

//! An array job against a published maximum that holds TWO of its children at a time: the rows of
//! [`crate::fractional_vcpu_reservations_fill_the_published_maximum`]'s table whose cap is reached
//! from a pair none of the others use, driven beside the narrow and the wide ones rather than
//! after them.
//!
//! The RULE under test is that suite's: **`ComputeResource$maxvCpus` bounds the SUM of the vCPUs
//! the jobs placed on a compute environment reserve, and `ResourceRequirement$value` for `VCPU` is
//! that reservation exactly as written — so an environment holds exactly as many of an array's
//! children at once as its maximum divided by that reservation, and every child past that many is
//! HELD BACK until one of them has stopped, which is what divides a wide array into waves.**
//!
//! What these rows add is the arithmetic of that division read off a cap the sibling rows do not
//! produce: two whole-vCPU children at a time out of two published vCPUs, and four quarter-vCPU
//! ones out of one published vCPU over a width those rows do not drive. A cap that admits TWO is
//! where "as many as fit" is neither one (the contrast row, where any scheduler that places a job
//! at all looks right) nor a number big enough to hold most of the array, so it is where a
//! miscounted reservation shows up as the wrong number of waves.
//!
//! Sources, the harness and the assertions are
//! [`crate::fractional_vcpu_reservations_fill_the_published_maximum`]'s — one reading of the rule
//! for every row of it, which is why the driver and the row type live there; nothing here sleeps
//! outside a poll loop and nothing asserts on elapsed time.

use crate::fractional_vcpu_reservations_fill_the_published_maximum::{
    the_maximum_holds_every_reservation_that_fits, Row,
};

/// Every name this suite creates begins with this, so nothing of it collides with another
/// suite's resources in the one test binary.
const PREFIX: &str = "capwaves";

const ROWS: &[Row] = &[
    Row {
        // Two published vCPUs against a WHOLE vCPU each: two children at a time, so six of them
        // are three waves and four of them are held back.
        case: "a whole vCPU each against two published vCPUs",
        max_vcpus: 2,
        vcpus: "1",
        memory: "2048",
        size: 6,
        concurrent: 2,
    },
    Row {
        // A quarter of a vCPU against one published vCPU over a width the narrow rows do not
        // drive: four at a time, so eight of them are two waves.
        case: "a quarter of a vCPU each against one published vCPU, eight children wide",
        max_vcpus: 1,
        vcpus: "0.25",
        memory: "512",
        size: 8,
        concurrent: 4,
    },
];

/// RULE: a published maximum holds exactly as many of an array's children at once as the
/// reservations fit it, and holds the rest back until one of them has stopped.
#[tokio::test]
async fn a_maximum_that_holds_two_children_divides_the_array_into_waves_of_two() {
    the_maximum_holds_every_reservation_that_fits(ROWS, PREFIX).await;
}
