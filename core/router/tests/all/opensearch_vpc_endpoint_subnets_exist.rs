// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the service it
//! drove, merged with its sibling into ONE table of the rule they shared. `automod` declares
//! this file as a module of this target with nothing in it.
//!
//! What it read — a `CreateVpcEndpoint` or `UpdateVpcEndpoint` naming a well-formed subnet
//! identifier the account holds no subnet for refused with the modelled `ValidationException`
//! (HTTP 400) stating `The subnet ID '<id>' does not exist`, writing nothing, the subnets
//! judged before the security groups and before the `DomainArn` is resolved, and the same call
//! naming subnets the account does hold served with the endpoint settling in them — is read by
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/
//! vpc_endpoint_identifiers_resolve_in_ec2.rs`, whose table carries this suite's rows (both
//! identifier widths, an unknown value after and before a held one, an unknown subnet beside
//! an unknown group, and one on a domain the account does not hold) beside the security-group
//! rows its sibling `opensearch_vpc_endpoint_security_groups_exist` drove, with Amazon EC2
//! mounted beside the service on ONE shared engine and every identifier minted through EC2's
//! own operations exactly as here.
//!
//! It belongs there rather than here because this binary links every service crate and every
//! suite of this directory and is already at the size the merge gate may link.
