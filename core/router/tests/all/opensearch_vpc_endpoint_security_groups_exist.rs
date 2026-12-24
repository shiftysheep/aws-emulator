// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the service it
//! drove, merged with its sibling into ONE table of the rule they shared. `automod` declares
//! this file as a module of this target with nothing in it.
//!
//! What it read — a `CreateVpcEndpoint` or `UpdateVpcEndpoint` naming a well-formed security
//! group identifier the account holds no group for refused with the modelled
//! `ValidationException` (HTTP 400) stating `Invalid id: "<id>"`, writing nothing, while the
//! same call naming groups the account does hold is served and the endpoint settles carrying
//! them — is read by
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/
//! vpc_endpoint_identifiers_resolve_in_ec2.rs`, whose table carries this suite's rows (both
//! identifier widths, an unknown value after and before a held one, a client's own group and
//! the group EC2 makes with every VPC) beside the subnet rows its sibling
//! `opensearch_vpc_endpoint_subnets_exist` drove, with Amazon EC2 mounted beside the service
//! on ONE shared engine and every identifier minted through EC2's own operations exactly as
//! here.
//!
//! It belongs there rather than here because this binary links every service crate and every
//! suite of this directory and is already at the size the merge gate may link.
