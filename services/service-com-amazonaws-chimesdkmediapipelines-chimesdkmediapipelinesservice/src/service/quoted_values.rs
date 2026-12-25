// SPDX-License-Identifier: CC0-1.0

//! The VALUE half of a boundary constraint refusal's clause: the value the request carried,
//! for every member of this service's models — one whose shape is `@sensitive` included.
//!
//! ## The rule
//!
//! A clause of this service's boundary refusal states the value the request carried for the
//! member it is about — `Value '<the submitted value>' at '<member path>' failed to satisfy
//! constraint: …` — whatever shape that member targets: the message is the only place the
//! boundary reports the offending input back, and it is built from the request rather than
//! from the model, so a trait about how the shape's values are TREATED does not change which
//! value the clause names. A COLLECTION member is stated the same way, as the list or map the
//! request carried — `[]` for an empty one, and otherwise its elements, a structure element
//! printed under its shape's name over the members that shape declares. The clause names no
//! value only where there is none to name: a member the request left out.
//!
//! The framework's own constraint walk
//! (`vendor/smithy-schema-server/src/constraints.rs`) decides it the other way for two classes
//! of member:
//!
//! * it DROPS the value as it records a violation about a member whose shape carries
//!   `@sensitive`, so the clause reads `Value at '<member path>' …`. Every ARN member of this
//!   model targets a shape that does carry it (`smithy_query(query="shape",shape="Arn")` —
//!   `@length` 1..1024, `@pattern` `^arn[\/\:\-\_\.a-zA-Z0-9]+$`, `@sensitive`), and so does
//!   every idempotency token (`ClientRequestToken`), so a refusal of an ARN or a token named
//!   the member and the requirement and nothing of what was submitted — a sentence the service
//!   does not word that way, leaving a caller that sent several of them unable to tell which
//!   value was refused;
//! * it checks a collection's own `@length` BEFORE it descends into the elements, so the only
//!   rendering it has for a refused list or map is its own size summary (`<n> items`,
//!   `<n> entries`) — wire text no caller sent, and which the shared envelope then drops
//!   altogether, leaving `Value at 'sinks' …` where this service states the sinks themselves.
//!
//! ## Where it is applied
//!
//! That walk cannot be edited from here (`vendor/` is read-only) and the refusal seam
//! [`super::EmulatedService::override_refusal`] is handed the violations ALONE, by which time
//! the dropped value is out of reach. So the value is restored at the one place the REQUEST
//! is still at hand: around the operation, through the shared wrapper
//! [`::service_common::quoted_refusals::QuotedRefusals`], which re-reads the request through
//! the framework's own deserializer and constraint walk and words the refusal through this
//! service's own [`super::EmulatedService::override_refusal`] and the generated envelope. The
//! envelope, the clause count, the member paths, the requirements and the published `@pattern`
//! expressions ([`super::published_patterns`]) are therefore untouched; only the value half of
//! a clause changes, and only where the framework wrote something other than the submitted
//! value — a value it withheld for a `@sensitive` member, one it elided past its own echo
//! ceiling, or a collection it could only summarise.
//!
//! The wrapper sits INSIDE this service's authorization gate
//! ([`super::authorization::Gated`], the one layer every operation of this service is served
//! behind), so the chain is gate, refusal, operation: IAM's decision about the action is taken
//! before the request is read for constraints, exactly as it was before this layer existed,
//! and a caller the policies refuse still learns nothing about the request it sent. Because
//! the wrapper is handed the operation itself, every question about the operation it does not
//! answer — the auth schemes the model says must sign the request among them — is forwarded to
//! that modelled operation and not re-decided here.

use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{ErasedOperation, Operation};

/// One modelled operation, served with the value half of every constraint clause restored to
/// what the request carried.
pub type Quoting = QuotedRefusals;

/// The most elements a refused collection of this model can hold: the largest maximum it
/// publishes for one (`TagList` and `TagKeyList`, `@length` 1..200 —
/// `smithy_query(query="shape",shape="TagList,TagKeyList")`) plus the one element that breaks
/// that maximum, which is the smallest request the bound refuses.
const MAX_REFUSED_ELEMENTS: usize = 200 + 1;

/// How many member positions the collecting walk may visit before it stops: a composite
/// renders only from the children the walk reached, so the largest refusable collection needs
/// one position per element plus one per member that element carries, and the rest of the
/// input needs the slack beside it. A request that fills it leaves the clause stating the
/// validating walk's own size summary, which is the fail-safe direction.
const MAX_RENDERED_POSITIONS: usize =
    MAX_REFUSED_ELEMENTS * (MAX_ELEMENT_MEMBERS + 1) + POSITION_SLACK;

/// The most members an element of a refusable collection of this model declares: a `Tag`
/// carries two (`Key`, `Value`) and a `MediaStreamSink` four (`SinkArn`, `SinkType`,
/// `ReservedStreamCapacity`, `MediaStreamType`) — `smithy_query(query="shape",
/// shape="Tag,MediaStreamSink")`.
const MAX_ELEMENT_MEMBERS: usize = 4;

/// The positions the members BESIDE the refused collection are given, so a request carrying a
/// whole collection is still rendered when the input holds other members and other lists.
const POSITION_SLACK: usize = 256;

/// The text ONE element's printed form carries BESIDE the values: the shape name, the member
/// names the form writes and the `(`, `=`, `, ` and `)` between them — under 128 characters
/// for every element shape of this model, with room for a model that renames one of them. The
/// one figure here not read off a declared maximum, and the direction past it is fail-safe: a
/// rendering over the ceiling leaves the validating walk's own size summary standing.
const MAX_RENDERED_ELEMENT_FRAME: usize = 128;

/// The longest text ONE element of a refusable collection renders to: the frame
/// ([`MAX_RENDERED_ELEMENT_FRAME`]) plus a value at each member held to the maximum the MODEL
/// declares for it — a `TagKey` len 1..128 beside a `TagValue` len 0..256, and a `SinkArn`
/// (`Arn`) len 1..1024 beside two enums and one integer, so the ARN's own maximum is the
/// larger of the two (`smithy_query(query="shape",shape="TagKey,TagValue,Arn")`).
const MAX_RENDERED_ELEMENT: usize = MAX_RENDERED_ELEMENT_FRAME + 1024 + 128 + 256;

/// The ceiling the rendering of ONE refused collection is kept up to: every element such a
/// collection can hold ([`MAX_REFUSED_ELEMENTS`]) at [`MAX_RENDERED_ELEMENT`].
///
/// Read off the model's own maxima, so the text one refusal carries is bounded by the MODEL
/// rather than by the request. Past it the validating walk's own size summary stands and the
/// clause states no value, which is the fail-safe direction.
const MAX_RENDERED_COLLECTION: usize = MAX_REFUSED_ELEMENTS * MAX_RENDERED_ELEMENT;

/// Serve `operation` behind a refusal whose clauses quote the submitted value.
///
/// [`QuotedRefusals::over_restoring_elided_values_and_declared_collections_rendering_up_to`]
/// is the mode whose clause quotes the value at a member the validating walk WITHHELD one for
/// AND the COLLECTION at a member whose own `@length` that walk could only summarise, with a
/// structure element printed over the members its shape declares — the three renderings this
/// service's recorded clauses show. Both ceilings it is given are read off the model
/// ([`MAX_RENDERED_POSITIONS`], [`MAX_RENDERED_COLLECTION`]), because a composite renders only
/// from the children the walk reached and the largest collection this model declares is past
/// the shared defaults.
#[must_use]
pub fn quoting_submitted_values<Op: Operation + ErasedOperation + 'static>(
    operation: Op,
) -> Quoting {
    QuotedRefusals::over_restoring_elided_values_and_declared_collections_rendering_up_to::<
        MAX_RENDERED_POSITIONS,
        MAX_RENDERED_COLLECTION,
        Op,
    >(::std::boxed::Box::new(operation))
}

/// The violations that refuse one request against `Op`'s input schema, with every clause's
/// value half restored exactly as [`quoting_submitted_values`] restores it.
///
/// The same collecting walk and the same two restoring rules the wrapper above runs, under the
/// same two ceilings, read on its own so that the layer in FRONT of it
/// ([`super::applied_patterns`]) can state those clauses TOGETHER with the ones it finds: a
/// request breaking a modelled constraint and the class that layer applies is one counted
/// refusal, and both of its clauses have to be worded the one way. Nothing of the rule is
/// restated here — the walk is `::service_common::validation`'s and the restoring step is
/// `::service_common::quoted_refusals`' own — so a clause cannot read one way through this
/// entry and another through the wrapper.
#[must_use]
pub fn quoted_violations<Op: Operation>(
    protocol: &dyn ::smithy_server_runtime::ServerHttpProtocol,
    req: &::aws_smithy_runtime_api::http::Request,
) -> Vec<::smithy_server_runtime::Violation> {
    ::service_common::quoted_refusals::restored_values_and_collections(
        ::service_common::validation::refusing_violations_with_declared_echoes_rendering_up_to::<Op>(
            protocol,
            req,
            MAX_RENDERED_POSITIONS,
            MAX_RENDERED_COLLECTION,
        ),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{quoting_submitted_values, ErasedOperation, Operation};

    /// Assert that the layers this service serves `Op` behind report the SCHEMES the model
    /// declares for `Op` itself — `build` makes one instance of it over an engine carrying no
    /// state, which is all a question about the model needs.
    fn assert_schemes_forwarded<Op, Build>(case: &str, build: Build)
    where
        Op: Operation + ErasedOperation,
        Build: Fn() -> Op,
    {
        let modelled = build().auth_schemes();
        assert!(
            modelled.is_some_and(|schemes| !schemes.is_empty()),
            "case {case:?}: expected the model to declare a scheme for this operation, got \
             {modelled:?}"
        );
        let quoting = quoting_submitted_values(build()).auth_schemes();
        assert_eq!(
            quoting, modelled,
            "case {case:?}: expected the quoting layer to report the modelled schemes, got \
             {quoting:?}"
        );
        let gated =
            super::super::authorization::Gated::<()>::new(Arc::new(()), build()).auth_schemes();
        assert_eq!(
            gated, modelled,
            "case {case:?}: expected the gate to report the modelled schemes, got {gated:?}"
        );
    }

    /// RULE: standing a layer in front of an operation does not change which schemes the model
    /// says must sign a request for it — neither this one nor the gate it is served inside
    /// answers that question itself.
    ///
    /// The rows span the bindings an operation of this service takes its input in: a URI path
    /// label alone, a label with a body, and a body alone.
    #[test]
    fn wrapping_an_operation_keeps_the_modelled_auth_schemes() {
        assert_schemes_forwarded("DeleteMediaPipeline", || {
            crate::ops::delete_media_pipeline::DeleteMediaPipeline::<()>::new(Arc::new(()))
        });
        assert_schemes_forwarded("StartSpeakerSearchTask", || {
            crate::ops::start_speaker_search_task::StartSpeakerSearchTask::<()>::new(Arc::new(()))
        });
        assert_schemes_forwarded("CreateMediaInsightsPipelineConfiguration", || {
            crate::ops::create_media_insights_pipeline_configuration::CreateMediaInsightsPipelineConfiguration::<()>::new(
                Arc::new(()),
            )
        });
    }
}
