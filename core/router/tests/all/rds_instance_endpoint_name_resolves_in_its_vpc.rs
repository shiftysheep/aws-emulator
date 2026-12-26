// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! It held the endpoint NAME Amazon RDS publishes for a DB instance, resolved by a Lambda
//! function attached to that instance's own VPC asking that VPC's Amazon-provided resolver over
//! UDP: the published name (and its fully qualified spelling) answered with the one address the
//! instance holds on the interface Amazon EC2 created for it in one of its DB subnet group's
//! subnets, and a name under the same zone that no instance published — another identifier, and
//! a deeper name — answered `NXDOMAIN`, each asked at both addresses a VPC's resolver answers at.
//!
//! Both halves of that are pinned, each over a wider table than this file held:
//!
//! * the ANSWER — that inside the VPC its DB subnet group sits in an instance's published
//!   `Endpoint$Address` resolves to the address Amazon EC2 assigned the interface it placed, that
//!   every other name under that endpoint's zone is established not to exist, and that the same
//!   name asked inside another VPC is answered nothing — is
//!   `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/vpc_instance_endpoint_names.rs`,
//!   over the table of placements (the zone named by the create and left to the service) and of
//!   engines whose endpoint is published as a name, with Amazon EC2 mounted beside Amazon RDS so
//!   every subnet id and address asserted is one EC2 minted, read at the very register the
//!   components that carry an in-VPC DNS query ask; the same crate's `published_instance_names`
//!   reading covers the query that carries no VPC at all;
//! * the TRANSPORT — that a function attached to a VPC reaches that VPC's resolver at the
//!   link-local address and at the base of the range plus two, over a real UDP exchange carrying
//!   a real DNS message, and reads `NOERROR`/`NXDOMAIN` and the `A` records off the reply — is
//!   [`crate::lambda_vpc_attachment_resolves_its_private_zones`] and
//!   [`crate::route53resolver_in_vpc_answers_and_query_logs`], and for a published data-plane
//!   endpoint of another service [`crate::msk_bootstrap_reached_from_an_in_vpc_function`].
//!
//! Why it is empty: this one integration-test target links every service crate of the workspace,
//! and the x86-64 release refuses to link a binary whose code reaches further than the limit the
//! merge gate measures — a binary that does not link blocks every release. A second driving of a
//! rule the owning crate already pins over a wider table, carrying a whole CloudFormation,
//! Lambda, IAM and EC2 estate of its own to reach it, is the first thing to go. The file is left
//! without items because this fixer's tool set can write a file but not remove one; the next
//! change to touch this directory should delete it.
