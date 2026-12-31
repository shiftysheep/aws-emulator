// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned, over a WIDER table, by the
//! crate that judges the target.
//!
//! It read that an alias record set's target must lie within the hosted zone its
//! `AliasTarget.HostedZoneId` names — a target zone AWS publishes the id of holds the resources
//! of ONE service, so an alias declaring what Elastic Load Balancing published for a load
//! balancer under another service's published zone id is refused with HTTP 400
//! `InvalidChangeBatch` and the zone is left untouched, while the same alias under the load
//! balancer's own `CanonicalHostedZoneId` is applied.
//!
//! That rule is read by
//! `services/service-com-amazonaws-route53-awsdnsv20130401/tests/all/alias_target_published_address_service.rs`,
//! whose rows span which published zone the target was declared under (the two fixed ids and two
//! Regions of the Amazon S3 website table), which service published the address, the form of the
//! address, an address nothing published and a zone id read off the resource rather than
//! published for a service — and by the sibling
//! `alias_target_endpoint_under_an_account_zone.rs` for a target under a zone this account holds.
//! The register that says which service answers at an address is another service's to write
//! either way, which those suites write themselves.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and its compiled code has to stay inside the link budget: a second driving of a
//! rule the owning crate already reads over a wider set of inputs is where that budget is bought
//! back most cheaply. `automod` declares it as an empty module, which runs no test.
