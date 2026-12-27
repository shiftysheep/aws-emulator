// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's copy of the `AWS::Route53::HealthCheck`
//! provisioning suite, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a stack declaring a health check (HTTPS by domain name, HTTP on an IP
//! address and a CALCULATED check over a child), read back through Amazon Route 53's own
//! `GetHealthCheck` by the id the stack published, updated in place through
//! `UpdateHealthCheck` and deleted with the stack — the rows that hold a stack's physical
//! resource id to the identifier the owning service minted.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release. The suite
//! mounted CloudFormation and Amazon Route 53 on one engine itself rather than through
//! `core/router/src/lib.rs`, and both are crates the CloudFormation crate's own test target
//! already links (`service-com-amazonaws-route53-awsdnsv20130401` in that crate's
//! manifest), so its rows now live — unchanged, every case and every assertion — in
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/cloudformation_provisions_route53_health_checks.rs`,
//! beside `cloudformation_provisions_mq_brokers.rs` and the sibling husk
//! `cloudformation_provisions_route53_hosted_zones.rs`, where they cost this binary nothing.
//!
//! Nothing else in this directory reads anything from this file.
