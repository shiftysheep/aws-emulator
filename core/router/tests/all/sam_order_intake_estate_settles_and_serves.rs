// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the axis it added — what the AWS SAM macro expands a
//! template into — is owned by the CloudFormation crate's own test target, and the deployment and
//! serving legs it drove are owned by the siblings it named.
//!
//! It deployed the order-intake estate from one `AWS::Serverless-2016-10-31` template on the
//! assembled emulator, and read back the resources the declarations' `Events` blocks only imply.
//! Where each of its axes lives:
//!
//! * the EXPANSION — a template whose `Transform` names the serverless macro, submitted with
//!   `CAPABILITY_AUTO_EXPAND`, is processed by that macro before the stack creates anything, the
//!   implied REST api with its deployment and stage, the `AWS::Lambda::Permission` and the
//!   `AWS::Lambda::EventSourceMapping` are created in the services that own them, and no
//!   `AWS::Serverless::*` type survives into the deployed stack — is spanned over tables by that
//!   crate's own `sam_*` suites, among them
//!   `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/sam_transform.rs`,
//!   `.../sam_deployed_resources.rs`, `.../sam_generated_function_resources.rs`,
//!   `.../sam_api_stages.rs`, `.../sam_api_definitions.rs` and
//!   `.../sam_expansion_deploys_in_the_callers_region.rs`, with
//!   `.../validate_template.rs` and `.../public_resource_type_records.rs` pinning the transform's
//!   own reporting;
//! * the rule itself — a `CreateStack` of a well-formed template leaves `*_IN_PROGRESS` for a
//!   terminal `StackStatus` in bounded time, every read on the deploy path being answered at every
//!   poll, and the deployed estate then serving the submitted order — is held over the size, depth
//!   and owning-service spread of an estate by
//!   [`crate::cfn_order_intake_estate_settles_terminally`] (which owns the catalogue of terminal
//!   statuses) and [`crate::cfn_order_intake_estate_serves_its_submitted_order`].
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory and stands at the link ceiling the merge gate
//! measures: a binary that does not link blocks every release, and a second driving of rules the
//! owning crate and the named siblings already span over tables is where that budget is bought
//! back most cheaply. Nothing in this directory can remove a file, which is why the husk remains;
//! the next change able to delete one should delete it.
