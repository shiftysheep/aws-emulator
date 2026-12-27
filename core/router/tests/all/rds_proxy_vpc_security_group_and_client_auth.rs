// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of rules the OWNING crate pins over a wider
//! table, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! It drove where an RDS proxy is PLACED and how its clients AUTHENTICATE: that a proxy reports
//! the VPC and the security groups the owner of that network minted — the groups the request
//! named, or the VPC's own default group where it named none — and that each `Auth` entry
//! reports the `ClientPasswordAuthType` it stated, or the default its `EngineFamily` publishes
//! where it stated none, on the create and on the modification alike.
//!
//! Both rules are pinned, over a table at least as wide and over the same two services on ONE
//! engine, by the crate that OWNS the operation:
//! `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/db_proxy_placement_and_client_auth.rs`
//! mounts Amazon EC2 beside Amazon RDS "exactly as the production router mounts it", takes every
//! VPC, subnet and security group id from EC2's own answers, and spans all three values
//! `EngineFamily` publishes, two VPCs of the account, one and two subnets, security groups named
//! by the request and none at all, and `Auth` lists of one and two entries with the client
//! password auth type stated and omitted — the create, the read back and the modification each
//! projected by the one rule.
//!
//! Why it is empty: this one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! second driving of a rule the owning crate already pins over a wider table, needing only
//! services that crate's own tests mount, is the first thing to go. The file is left without
//! items because this fixer's tool set can write a file but not remove one; the next change
//! able to delete a file should delete it.
