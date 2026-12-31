// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the axis it added — the FORM a template is authored in —
//! is owned by the CloudFormation crate's own test target, and the deployment and serving legs it
//! drove are owned by the siblings it named.
//!
//! It deployed the order-intake estate authored as YAML, with the short-form intrinsic tags and
//! with the long form of the same intrinsics, on the assembled emulator. Where each of its axes
//! lives:
//!
//! * the SPELLING a body may be authored in — "you can write CloudFormation templates in JSON or
//!   YAML", with `!Ref`/`!GetAtt`/`!Sub` read as the tags that spelling exists for — is read into
//!   one template before anything is deployed, which makes it the owning crate's own concern: it
//!   is spanned over tables by
//!   `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/validate_template.rs`
//!   (both spellings, long and short form, side by side) and driven again by dozens of that
//!   crate's provisioning suites, each of which deploys one row in the YAML short form;
//! * the SAM row it carried — a template whose `Transform` names the serverless macro, expanded
//!   before anything is created — is owned by that same crate's two dozen `sam_*` suites
//!   (`sam_transform.rs`, `sam_deployed_resources.rs`, `sam_generated_function_resources.rs`,
//!   `sam_api_stages.rs` and their siblings), which pin the expansion, the implicit api, the
//!   invoke permission, the event source mapping and that no `AWS::Serverless::*` type survives
//!   into the deployed stack;
//! * the rule itself — a `CreateStack` of a well-formed template leaves `*_IN_PROGRESS` for a
//!   terminal `StackStatus` in bounded time, every read on the deploy path being answered at every
//!   poll, and the deployed estate then serving the submitted order — is held over the size, depth
//!   and owning-service spread of an estate by
//!   [`crate::cfn_order_intake_estate_settles_terminally`] and
//!   [`crate::cfn_order_intake_estate_serves_its_submitted_order`].
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory and stands at the link ceiling the merge gate
//! measures: a binary that does not link blocks every release, and a second driving of rules the
//! owning crate and the named siblings already span over tables is where that budget is bought
//! back most cheaply. Nothing in this directory can remove a file, which is why the husk remains;
//! the next change able to delete one should delete it.
