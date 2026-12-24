// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the service it
//! drove, merged with the two suites beside it into ONE table of the rule they shared.
//! `automod` declares this file as a module of this target with nothing in it.
//!
//! What it read — a placement whose security groups belong to another VPC than its subnets
//! refused with the modelled `ValidationException` (HTTP 400) stating `Subnets and security
//! groups must be in the same VPC.`, writing nothing, while a placement whose groups EC2
//! answered the subnets' own VPC for (a client's own group or the group EC2 makes with every
//! VPC) is served and carries them — is read by
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/
//! vpc_membership_grounded_in_ec2.rs`, which drives that rule through all four calls that
//! state a placement (`CreateDomain`, `UpdateDomainConfig`, `CreateVpcEndpoint`,
//! `UpdateVpcEndpoint`), with Amazon EC2 mounted beside the service on ONE shared engine and
//! every VPC, subnet and group minted through EC2's own operations exactly as here.
//!
//! It belongs there rather than here because this binary links every service crate and every
//! suite of this directory and is already at the size the merge gate may link.
