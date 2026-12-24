// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving, over the assembled router, of two rules the crates that
//! own them already pin.
//!
//! What it held: an Application Load Balancer in front of an Amazon ECS service whose container
//! decides the directory its server serves by CHANGING into it — a `cd` to an absolute path, a `cd`
//! walked relative to the container's own working directory, the invocation naming the directory
//! itself, and a `cd` naming a path the container holds a FILE at, which starts no server at all —
//! read over two network topologies (one the caller built and the account's own default network).
//!
//! Both halves are pinned by the crates that own them. The utility itself — that `cd` changes
//! where a program is working and that the change holds for the REST of the program, over the
//! operand forms, the variables it publishes and the sentences it writes, including the path that
//! stops an `&&` chain — is
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/container_changed_directory.rs`,
//! the crate that owns the session that performs it; that the address the load balancer PUBLISHED
//! is answered with the document the task's own container server holds, over the addressing forms a
//! client may use, the documents it may ask for and the task count behind the group, is
//! [`crate::alb_published_address_reaches_its_ecs_task`]; and the same topology stood up in the
//! ACCOUNT's default network is that same ECS crate's `tests/all/default_network_alb_service.rs`.
//! So nothing this file asserted is unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and the x86-64 release refuses
//! to link a binary whose code reaches further than the limit the merge gate measures — a binary
//! that does not link blocks every release. A suite whose services are all linked by ONE service
//! crate's own test target, driving rules that crate already pins, is where that reach is bought
//! most cheaply. The fixer tool set that wrote this can write a file but not remove one; `automod`
//! declares it as an empty module, which runs no test, and the next change able to delete a path
//! should delete it.
