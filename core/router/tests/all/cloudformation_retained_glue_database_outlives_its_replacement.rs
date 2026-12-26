// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links.
//!
//! It deployed a stack whose retained Glue DATABASE outlives the resource that replaced it,
//! over CloudFormation and Glue alone — both of them dependencies of the Glue service crate —
//! so it needed none of the other service crates this crate's one integration-test target
//! links, whose compiled code has to stay inside the link budget.
//!
//! It now lives, unchanged but for the shared test harness it reads its awsQuery answers and
//! its stack clock through, at
//! `services/service-com-amazonaws-glue-awsglue/tests/all/cloudformation_retained_glue_database_outlives_its_replacement.rs`.
