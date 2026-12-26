// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the BACKING-CLUSTER rule, now driven by the crate
//! that OWNS it.
//!
//! What it held — a compute environment AWS Batch orchestrates with Amazon ECS being backed by ONE
//! cluster of that service, `ComputeEnvironmentDetail$ecsClusterArn` reporting it through every
//! reader (the environment named, the environment named by its ARN, the unfiltered describe), that
//! cluster EXISTING where Amazon ECS holds it (`DescribeClusters` resolving it with no failure and
//! `ListClusters` listing it), one cluster per environment with none shared, a read provisioning
//! no second one, an update leaving it where it was, and an environment orchestrated with Amazon
//! EKS reporting none — is driven ROW FOR ROW, over the same table of environments, by
//! `services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/compute_environment_backing_cluster.rs`.
//! That crate's own integration target mounts Amazon ECS beside Batch on one engine (the harness
//! its `fargate_job_execution_role_and_task_tags.rs` exports), which is every service this chain
//! reaches, so the move costs the rule nothing: the same two tests, the same four rows and the
//! same readers now run there. So nothing this file asserted is unasserted now.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every service
//! crate and every router suite, and the merge gate refuses a fix while that binary's code reaches
//! further than the x86-64 link limit — a binary that does not link blocks every release. A suite
//! whose services the OWNING crate's own test target already mounts is where that reach is bought
//! without losing coverage, as the sibling husks of this directory were bought. It asserts
//! nothing, on purpose, and `automod` declares it as an empty module, which runs no test.
