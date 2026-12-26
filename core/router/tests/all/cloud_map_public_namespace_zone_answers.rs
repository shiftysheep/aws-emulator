// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! It drove Cloud Map and Route 53 over one engine to read what the hosted zone of a PUBLIC
//! DNS namespace answers a simulated query with — the record of every instance registered
//! right then for a multivalue group, one member for a weighted one, and `NXDOMAIN` for a
//! name no instance registers — and the Cloud Map crate's own test target already mounts both
//! of those services. It now lives, over the same rows, at
//! `services/service-com-amazonaws-servicediscovery-route53autonaming-v20170314/tests/all/public_namespace_zone_answers.rs`,
//! beside the `route53_zone_records` suite that reads the record SETS those registrations
//! publish.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
