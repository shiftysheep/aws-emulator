// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it crossed two rules the suites beside it already read,
//! each over a wider table than this one drove.
//!
//! It read one JOIN: an alias record set pointed at an Application Load Balancer resolves to the
//! address that load balancer publishes, and a client dialling that address over TLS is served by
//! the listener an issued ACM certificate terminates — the alias half and the HTTPS half in one
//! chain.
//!
//! Each half is read where it belongs:
//!
//! * the alias half — a query at an alias whose target is a load balancer of this emulator is
//!   answered with the addresses the owning service reports for it — by
//!   `services/service-com-amazonaws-route53-awsdnsv20130401/tests/all/alias_to_a_load_balancer_published_at_a_served_address.rs`,
//!   over the node counts, address families, published values and target spellings that suite's
//!   rows span, read both through the HTTP surface and off the wire of the zone's own name
//!   servers;
//! * the HTTPS half — a listener serves a dialled TLS connection exactly while the certificate it
//!   names is `ISSUED` — by the sibling `acm_issued_certificate_serves_an_https_listener` and its
//!   two neighbours (`acm_failed_certificate_refused_by_an_https_listener`,
//!   `acm_unvalidatable_certificate_settles_terminally`), which drive the certificate's own
//!   lifecycle against that listener.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and its compiled code has to stay inside the link budget: a suite that joins two
//! rules its siblings each read is where that budget is bought back most cheaply. `automod`
//! declares it as an empty module, which runs no test.
