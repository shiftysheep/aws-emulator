// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It read ONE rule — a load-balanced Amazon ECS service scaled UP into a placement that cannot
//! reach the registry its image is held in stops the task the scheduler launches, with the
//! container runtime's failed-fetch reason, and registers nothing in the target group it binds
//! — over the services Amazon ECS's own test binary already mounts on one engine beside it
//! (Amazon EC2 for the subnets, route tables and gateways the path is read off, and Elastic Load
//! Balancing v2 for the registrations). Every row it carried, every value it asserted and the
//! controls that make its negative rows non-vacuous moved, unchanged, into that crate's
//! `tests/all/scaling_a_service_into_subnets_without_egress.rs`, which places into the ONE
//! image-fetch estate that crate's suites share.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
