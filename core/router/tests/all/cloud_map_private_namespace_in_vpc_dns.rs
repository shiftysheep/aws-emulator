// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It stood up a VPC, its subnet and a Cloud Map PRIVATE DNS namespace inside it and read what
//! the VPC's own resolver answers for `<service>.<namespace>` — every member of a multivalue
//! group, the single member a weighted one selects, and `NXDOMAIN` once the last instance is
//! deregistered. The rule is Cloud Map's own, and the Cloud Map crate's integration-test target
//! already mounts Amazon EC2 and Route 53 beside that service on one shared engine, so the whole
//! table now lives, with Route 53 Resolver mounted beside them, at
//! `services/service-com-amazonaws-servicediscovery-route53autonaming-v20170314/tests/all/private_namespace_vpc_dns.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
