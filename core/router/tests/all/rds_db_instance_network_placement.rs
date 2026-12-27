// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — what it read MOVED, in full, into the crate that owns the operation, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! It read where a DB instance is PLACED: that an `AvailabilityZone` a create names has to be
//! one the DB subnet group it is placed in covers a subnet in — a zone it covers none in being
//! the modelled `InvalidVPCNetworkStateFault`, naming the zone and the class, with nothing
//! stored — and that every `VpcSecurityGroupIds` entry is resolved against the service that
//! owns security groups, an id the account holds no group for being refused whichever position
//! it sits in. Every row of both tables now runs in
//! `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/db_instance_placement_zone_and_groups.rs`,
//! which mounts Amazon EC2 beside Amazon RDS on ONE engine through that crate's own harness
//! (`db_subnet_group_ec2_zones::Account`) and drives EC2 over the router's in-process callback
//! — the same two services and the same seam this file drove, with the covered and uncovered
//! zones read off EC2 rather than written down, so nothing it asserted is unasserted now.
//!
//! Why it is empty: this one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! suite needing only services the OWNING crate's own test target already mounts is the first
//! thing to move out of it. The file is left without items because this fixer's tool set can
//! write a file but not remove one; the next change able to delete a file should delete it.
