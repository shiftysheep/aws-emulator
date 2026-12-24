// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own
//! integration-test target mounts, and its whole rule is read there.
//!
//! It read that a Resilience Hub v2 service's resources are DISCOVERED through its input
//! sources — so `CreateServiceFunctionResources` associates an identifier only where one of
//! those sources discovered it, refuses one no source did with the modelled 400
//! `ValidationException` and writes nothing, counts a function's resources as a set, and
//! leaves nothing refused for a service one of whose sources names resources nothing here
//! holds — together with what `ListResources` reports, projects, filters and pages.
//!
//! It drove Resilience Hub v2 beside CloudFormation, which answers which resources a stack
//! holds, and the services that own the resources those stacks declare. Each of those is a
//! dev-dependency of `services/service-com-amazonaws-resiliencehubv2-ngrhservicecore`, so the
//! suite needed none of the other service crates this crate's one integration-test target
//! links, whose compiled code has to stay inside the link budget.
//!
//! The same rule, over the same services mounted on one shared engine, now runs at
//! `services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/tests/all/function_resource_discovery.rs`,
//! which drives CloudFormation through its own AWS SDK client over the in-process callback —
//! so the awsQuery documents are parsed by the SDK rather than by this crate's hand-written
//! query-wire reader.
