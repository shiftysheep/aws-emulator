// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its in-process
//! sibling spans over every configuration it generalises over.
//!
//! What it held — `LoadBalancer$DNSName` is "the public DNS name of the load balancer", so the
//! address the control plane publishes in front of a `CODE_DEPLOY`-controlled Amazon ECS service
//! is one the client handed it can open a connection to, and a `GET` through the listener that
//! forwards to the group holding the service's task is answered by that task's own container — is
//! driven over the server the container runs, the ports, the controller, the number of tasks, the
//! health check and the groups by [`crate::alb_serves_the_ecs_task_sets_body`], which owns this
//! topology on a router assembled in process. What is DROPPED is this one configuration driven on
//! the started binary: the published listener as a socket a running process accepts on, with the
//! calls signed and verified. The published address of a load balancer is still dialled on a
//! started emulator by the suites beside this file that own their own topologies.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a second driving of a topology a sibling already spans is what that budget
//! buys least with.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
