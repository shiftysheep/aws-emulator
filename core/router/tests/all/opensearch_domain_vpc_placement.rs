// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the service it
//! drove, merged with the two suites beside it into ONE table of the rule they shared.
//! `automod` declares this file as a module of this target with nothing in it.
//!
//! What it read — a domain placement whose subnets do not all belong to one VPC refused with
//! the modelled `ValidationException` (HTTP 400) stating `The subnets must be in the same
//! VPC.`, writing nothing, while a placement whose subnets EC2 answered one VPC for is served
//! and reports that VPC and the Availability Zones of the subnets it named — is read by
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/
//! vpc_membership_grounded_in_ec2.rs`, whose table carries this suite's rows (one, two and
//! three subnets of one VPC, a subnet named twice, an identifier nothing resolves beside a
//! held one, and the foreign subnet named first, last and in the middle) and drives them
//! through `CreateDomain` and `UpdateDomainConfig`, with Amazon EC2 mounted beside the service
//! on ONE shared engine and every VPC and subnet minted through EC2's own operations exactly
//! as here.
//!
//! It belongs there rather than here because this binary links every service crate and every
//! suite of this directory and is already at the size the merge gate may link.
