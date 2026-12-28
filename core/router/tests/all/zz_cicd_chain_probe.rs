// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a diagnosis, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the container CI/CD chain over the socket the built binary serves — a privileged
//! CodeBuild build of an image whose body travels as a build argument, the push, the digest, a
//! Fargate service on a revision pinned to it behind an Application Load Balancer, the rollout
//! the deployment circuit breaker rejects, the rollback and the teardown of the network — to find
//! which link of it answered a client nothing. What it found is pinned by
//! [`crate::ecs_container_starts_with_its_images_environment`]: a container starts with the
//! environment its image declares, so a program of it that reads a variable the build baked in
//! serves the bytes that build baked rather than an empty document.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A suite that STARTS the
//! binary carries the largest body of all, and the rule it found is asserted by the in-process
//! suite named above, so this one asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one; the next change that can delete a path should remove it.
