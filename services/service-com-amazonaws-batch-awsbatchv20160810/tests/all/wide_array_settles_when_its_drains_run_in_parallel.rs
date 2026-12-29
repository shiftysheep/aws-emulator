// SPDX-License-Identifier: CC0-1.0

//! A WIDE array job settling while this service's own drains run ON SEVERAL WORKER THREADS, which
//! is the runtime the emulator a client STARTS serves its requests on.
//!
//! The RULE under test is the array plane's: **the children of an array job are INDEPENDENT runs
//! that the scheduler admits onto the capacity its queue's compute environment publishes
//! (`ComputeResource$maxvCpus` bounds the vCPUs the jobs placed on it reserve), so an array wider
//! than that maximum holds drains in waves of as many children as fit and the PARENT settles on
//! what its children add up to — reaching `SUCCEEDED` with `ArrayPropertiesDetail$statusSummary`
//! ("a summary of the number of array job children in each available job status") counting every
//! one of them.** The rule, its sources and its assertions are
//! [`crate::fractional_vcpu_reservations_fill_the_published_maximum`]'s; this suite drives the
//! same reading of it and adds nothing to it but the RUNTIME.
//!
//! Why the runtime is worth a suite of its own: every other suite of this crate drives the router
//! on the single-threaded runtime `#[tokio::test]` builds by default, where the clock pump (this
//! crate's `src/state/job_clock.rs`), the drains it makes into the task plane and the request
//! being served can never run at the same instant. The emulator a customer starts is a
//! `#[tokio::main]` binary, so there each of those runs on its own worker — and a twenty-four wide
//! array is this service's widest concurrency: sixteen children placed in one drain, each followed
//! as its own Amazon ECS task, while a client polls the parent. A parent that settles only when
//! those passes are serialised is a parent that never settles for the client that started the
//! emulator, so the width is driven here on several workers.
//!
//! Nothing here asserts on elapsed time, nothing sleeps outside a poll loop and nothing is written
//! to disk: every wait looks again for the CONDITION under a generous deadline.

use crate::fractional_vcpu_reservations_fill_the_published_maximum::{
    the_maximum_holds_every_reservation_that_fits, Row,
};

/// Every name this suite creates begins with this, so nothing of it collides with another suite's
/// resources in the one test binary.
const PREFIX: &str = "parallelarray";

/// The rows differ along the two things the rule generalises over: how WIDE the array is and how
/// many of its children the published maximum holds at once — a fan-out whose children each reserve
/// a fraction of a vCPU, and a narrow array whose children each reserve a whole one, so neither the
/// width nor the maximum of one row is what the rule is read off. Both are kept SMALL in number
/// (two) and in width, because the axis this suite adds is the runtime and the wider table over
/// reservations and maxima is [`crate::fractional_vcpu_reservations_fill_the_published_maximum`]'s:
/// the cost of driving it again on several workers is one array of each kind and no more.
const ROWS: &[Row] = &[
    Row {
        // The widest fan-out this service is driven at: twenty-four children against four published
        // vCPUs, sixteen of which the maximum holds at once, so the array is two waves.
        case: "a 24-shard array of quarter-vCPU children against four published vCPUs, in parallel",
        max_vcpus: 4,
        vcpus: "0.25",
        memory: "512",
        size: 24,
        concurrent: 16,
    },
    Row {
        // The CONTRAST: whole-vCPU children against two published vCPUs, which the maximum holds
        // two of at once — so the same array plane is driven where most of its children are waiting
        // rather than running.
        case: "a 6-shard array of whole-vCPU children against two published vCPUs, in parallel",
        max_vcpus: 2,
        vcpus: "1",
        memory: "2048",
        size: 6,
        concurrent: 2,
    },
];

/// RULE: an array wider than the capacity its queue publishes settles on what its children add up
/// to — the parent `SUCCEEDED` with `statusSummary` counting every child — while this service's
/// drains and the requests it serves run on several worker threads at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_wide_array_settles_while_this_services_drains_run_in_parallel() {
    the_maximum_holds_every_reservation_that_fits(ROWS, PREFIX).await;
}
