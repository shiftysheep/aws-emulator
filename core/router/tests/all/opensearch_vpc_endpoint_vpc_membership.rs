// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the service it
//! drove, together with the two suites it published its wire harness for. `automod` declares
//! this file as a module of this target with nothing in it.
//!
//! What it read — a service-managed VPC endpoint whose placement names subnets or security
//! groups of another VPC than the one it belongs to refused with the modelled
//! `ValidationException` (HTTP 400), the refusal naming the VPC each half of the placement
//! belongs to, with nothing minted and nothing changed, while a placement wholly inside one
//! VPC is served and the endpoint settles in it — is read by
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/
//! vpc_membership_grounded_in_ec2.rs`, which drives both endpoint calls beside the two domain
//! calls judged by the same rule, asserting the create's wording and the change's own wording
//! (a change is judged against the VPC the endpoint was created in), with Amazon EC2 mounted
//! beside the service on ONE shared engine and every VPC, subnet and group minted through
//! EC2's own operations exactly as here.
//!
//! It belongs there rather than here because this binary links every service crate and every
//! suite of this directory and is already at the size the merge gate may link.
