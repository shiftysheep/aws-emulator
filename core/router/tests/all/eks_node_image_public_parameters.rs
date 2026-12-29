// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read the EKS-optimized node-image public parameter of every cluster version Amazon EKS
//! offers — that the default version's name resolves to an AMI Amazon EC2 describes and a minor
//! that service never offered resolves to nothing — which needs three services on one engine
//! (Amazon EKS for the offered versions, Parameter Store for the read, Amazon EC2 for the
//! images), but not the whole assembled router, whose one integration-test target has to stay
//! inside the link budget.
//!
//! Those rules now run in the crate whose front door answers the read, over the same three
//! services mounted on one engine, at
//! `services/service-com-amazonaws-ssm-amazonssm/tests/all/eks_offered_node_image_parameters.rs`.
