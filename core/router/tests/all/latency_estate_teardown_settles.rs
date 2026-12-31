// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one teardown path of a stack-deployed latency estate, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! What it held: a stack's deletion carried out in the services that own its resources and
//! reaching a terminal reading in each of them — the Amazon ECS service `INACTIVE` and its
//! cluster holding no running task, Systems Manager holding neither flag, CloudWatch holding no
//! alarm under the declared name, CloudWatch Logs holding no log group under the declared one,
//! and the stack answered for by its stack ID while a request naming it by NAME is refused —
//! over two teardown paths: the stack's own delete alone, and the per-service teardown a runbook
//! performs first.
//!
//! Who holds that rule now, as this file's own header named them:
//! [`crate::cfn_stack_deletions_settle_with_their_resources`] pins a stack's delete reaching
//! `DELETE_COMPLETE` with an object store's, a log group's and an alarm's own service no longer
//! holding them; [`crate::cfn_deleted_ecs_service_reads_back_inactive`] pins the stack-deleted
//! Amazon ECS service read back `INACTIVE`; and
//! [`crate::cfn_fargate_alb_estate_teardown_releases_its_resources`] pins a Fargate estate behind
//! a load balancer releasing its resources. The estate this file tore down is still deployed and
//! read by [`crate::cloudwatch_latency_breach_diagnose_estate`], which asserts the other end of
//! the same rule — a stack that has been deleted is answered for by name no longer.
//!
//! What is knowingly given up: the RUNBOOK-FIRST leg, where the per-service teardown runs before
//! the stack's own delete, so the delete finds each resource already gone and still reaches the
//! same terminal reading. The stack-delete-alone leg is held by the three suites above; only the
//! ordering between a runbook's own deletes and the stack's is now unasserted.
//!
//! Why it is empty rather than deleted: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A teardown leg whose terminal readings three siblings already pin is where
//! that reach is bought most cheaply. It asserts nothing, on purpose; the next change that can
//! delete a path should remove the file.
