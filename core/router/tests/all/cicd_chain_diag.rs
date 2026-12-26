// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a diagnosis, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the container CI/CD chain — a privileged CodeBuild build of a tiny HTTP-serving
//! image, the push, the digest, a Fargate service on a revision pinned to it behind an
//! Application Load Balancer, the rollout onto a second build and the teardown of the network —
//! over the socket the built binary serves, timing every state those steps wait on, to find
//! which link of it does not settle. What it found is pinned by
//! [`crate::ecs_container_runs_in_its_images_working_directory`]: a container runs in the
//! directory its image declares, so the server its own command starts serves the document the
//! build baked there rather than listing an empty root. Every other state it timed settles in
//! seconds, and the suites beside it already poll each one to its terminal value on the way to
//! their own assertions.
//!
//! It was driven a second time to time the REJECTED rollout of that chain — the rollout whose
//! revision the load balancer finds unhealthy, the circuit breaker's verdict on it and the
//! rollback that follows — against the cadence a client polls those states at. What that found
//! about the span a registration's verdict lands in is pinned by the suite the service that
//! owns it keeps:
//! `elasticloadbalancingv2/tests/all/health_verdict_lands_inside_a_transient_span.rs`.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A probe that re-drives
//! states other suites already assert is where that reach is bought most cheaply, so it asserts
//! nothing, on purpose.
