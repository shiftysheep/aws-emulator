// SPDX-License-Identifier: CC0-1.0

//! How the codegen-job read resolves the APP its request addresses, ahead of holding the
//! `appId` label to the form the model publishes for it.
//!
//! # The rule
//!
//! `GetCodegenJob` addresses a job by (appId, environmentName, id), and the appId is
//! resolved against the apps the account holds BEFORE the label is weighed against the form
//! `AppId` declares (`@length` 1..20, `@pattern ^d[a-z0-9]+$`;
//! `smithy_query(query="shape",shape="AppId",model_path="services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json")`).
//! An appId outside that form is one no app of the account can carry — it is the form every
//! Amplify app id is minted in — so it resolves to nothing, and a value that resolves to no
//! app is a LOOKUP MISS: the modelled `ResourceNotFoundException` (HTTP 404) with the fixed
//! sentence [`INVALID_APP_ID`], naming nothing of the request.
//!
//! Why the distinction matters: a client tells "does not exist" (404, retrying is pointless
//! and the branch is often a normal one) from "malformed request" (400) by status, and an
//! SDK maps the two onto different modelled exceptions — so code catching the not-found
//! shape for an unknown app must not be handed the invalid-parameter one instead.
//!
//! # Where it is reached from
//!
//! The appId travels in the request URI (`@httpLabel`), so this is the
//! [`UriAnswer`](::service_common::front_door::UriAnswer) of the one operation whose door
//! carries it ([`super::request_validation::table`]). It cannot live in this service's
//! refusal seam: that seam is handed the violations alone, with no operation, so it cannot
//! tell which operation's label was weighed, and this service's other app-addressed calls
//! keep the modelled invalid-parameter refusal of a malformed label.
//!
//! Nothing is re-validated here and no lookup is repeated: the violations are the
//! framework's own, and the refusal is serialized through the very codec the request is
//! served in, so the envelope and the media type are the ones every other answer of this
//! service carries.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::ServerHttpProtocol;

use crate::ops::types::shared_types::{ResourceNotFoundException, SCHEMA_RESOURCE_NOT_FOUND_EXCEPTION};

/// The sentence a codegen-job read states for an appId that resolves to no app: fixed text
/// in full, with the offending value quoted nowhere. Recorded behaviour.
pub const INVALID_APP_ID: &str = "Invalid app ID";

/// The member the app is addressed by, as a violation spells one.
const APP_ID_MEMBER: &str = "appId";

/// The modelled shape a lookup miss of this service is reported as, and the status that
/// shape declares (`smithy_query(query="shape",shape="ResourceNotFoundException")`:
/// `httpError` 404).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";
const RESOURCE_NOT_FOUND_STATUS: u16 = 404;

/// How the codegen-job read answers a refusal of the values its request carries outside the
/// body, or `None` to leave the request to the layers behind the door.
///
/// It answers for the `appId` label alone, whatever bound of the published form that label
/// broke — length or expression, both of which say the value is not an app id — because an
/// id outside the form names no app. A refusal carrying any OTHER member is left whole to
/// the layers behind the door, so no request is reported half as a lookup miss and half as
/// an invalid parameter.
pub fn invalid_app_id(
    refused: &[(Violation, SubmittedEcho)],
    protocol: &dyn ServerHttpProtocol,
) -> Option<RtResponse> {
    if refused.is_empty() || !refused.iter().all(|(violation, _)| names_the_app(violation)) {
        return None;
    }
    // A shape the codec could not write leaves the request to the layers behind the door,
    // which refuse it in the framework's own envelope: nothing reaches here but this one
    // modelled shape, whose only member is a string.
    protocol
        .serialize_error(
            &ResourceNotFoundException {
                message: Some(INVALID_APP_ID.to_string()),
            },
            &SCHEMA_RESOURCE_NOT_FOUND_EXCEPTION,
            RESOURCE_NOT_FOUND_EXCEPTION,
            RESOURCE_NOT_FOUND_STATUS,
        )
        .ok()
}

/// Whether `violation` says the `appId` label is not of the form an app id is minted in.
fn names_the_app(violation: &Violation) -> bool {
    violation.path == APP_ID_MEMBER
        && matches!(
            violation.kind,
            ViolationKind::Pattern(_) | ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A violation of `kind` at `path`.
    fn violation(path: &str, kind: ViolationKind) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind,
                value: Some("qd34s1vsnvtocqb".to_string()),
                sensitive: false,
            },
            SubmittedEcho::Rendered("qd34s1vsnvtocqb".to_string()),
        )
    }

    /// One row of the table below: the case, the violations one request raised, and whether
    /// this layer answers them.
    type Row = (&'static str, Vec<(Violation, SubmittedEcho)>, bool);

    /// RULE: every way the `appId` label can fail the published form is a lookup miss, and a
    /// refusal naming any other member is not.
    ///
    /// The rows differ along what the rule generalises over: which bound of the form was
    /// broken, which member carried the value, and how many violations one request raised.
    #[test]
    fn only_the_app_label_resolves_to_a_lookup_miss() {
        // (case, the violations, whether this layer answers them)
        let rows: Vec<Row> = vec![
            (
                "an appId outside the declared expression",
                vec![violation("appId", ViolationKind::Pattern("^d[a-z0-9]+$".into()))],
                true,
            ),
            (
                "an appId past the declared maximum",
                vec![violation("appId", ViolationKind::MaxLength(20))],
                true,
            ),
            (
                "an appId under the declared minimum",
                vec![violation("appId", ViolationKind::MinLength(1))],
                true,
            ),
            (
                "two bounds broken by the one label",
                vec![
                    violation("appId", ViolationKind::MaxLength(20)),
                    violation("appId", ViolationKind::Pattern("^d[a-z0-9]+$".into())),
                ],
                true,
            ),
            (
                "another label of the same request",
                vec![violation("id", ViolationKind::Pattern("^[0-9a-f-]+$".into()))],
                false,
            ),
            (
                "the app label beside another member",
                vec![
                    violation("appId", ViolationKind::Pattern("^d[a-z0-9]+$".into())),
                    violation("id", ViolationKind::MaxLength(36)),
                ],
                false,
            ),
            (
                "a class the published form does not state",
                vec![violation("appId", ViolationKind::MissingRequiredMember)],
                false,
            ),
            ("no violation at all", Vec::new(), false),
        ];

        for (case, refused, expected) in rows {
            let actual =
                !refused.is_empty() && refused.iter().all(|(violation, _)| names_the_app(violation));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected a lookup miss={expected}, got {actual}"
            );
        }
    }
}
