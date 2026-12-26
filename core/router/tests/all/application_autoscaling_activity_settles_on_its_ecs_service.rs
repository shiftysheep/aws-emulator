// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It read back the scaling activity a step scaling movement on an ECS service leaves — its
//! terminal status, its settled message and its `EndTime` — and started the whole assembled
//! router to do it, so it needed every service crate this crate's one integration-test target
//! links, whose compiled code has to stay inside the link budget.
//!
//! The same rule is read over the same stores in the crate that owns the ledger, whose own test
//! harness mounts CloudWatch, Amazon ECS and IAM on one engine beside it, over MORE rows than this
//! suite carried (both directions, both policy types, two service namespaces, and an estate that
//! places the tasks the new count asks for beside one that can place none of them):
//! `services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/tests/all/movement_fulfilment.rs`,
//! with the alarm-driven half at `.../tests/all/alarm_invocation_activity.rs` and
//! `.../tests/all/ecs_step_scaling_activity_record.rs`, and the `desiredCount` and `runningCount`
//! Amazon ECS then reports read through `DescribeServices` there too.
//!
//! The half that reads the count a movement set as BACKED — running tasks each holding their own
//! elastic network interface — is the owning crates' too: the interface an `awsvpc` task is
//! allocated at
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/awsvpc_interface_subnet_and_identity.rs`
//! and `.../tests/all/awsvpc_task_eni_reachability.rs`, that Amazon EC2's own view really holds
//! that interface at [`crate::ecs_awsvpc_task_interface_in_the_ec2_view`], a service converging on
//! the count it is driven to at
//! [`crate::ecs_fargate_service_converges_to_its_desired_count`], and the load-balanced estate this
//! suite's rows ran in at
//! [`crate::alb_fronted_ecs_service_converges_and_routes_to_its_healthy_target`].
