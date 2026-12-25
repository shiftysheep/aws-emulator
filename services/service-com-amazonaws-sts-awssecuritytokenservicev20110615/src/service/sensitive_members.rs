// SPDX-License-Identifier: CC0-1.0

//! Which members of this service a refusal states NO value for.
//!
//! A constraint refusal names the member it refused and, for most members, echoes the
//! value it was handed — that echo is the one place the service reports the offending
//! input back, so a caller can see what to fix. Two kinds of member are withheld, and they
//! are withheld to a different DEPTH:
//!
//! * a member the model marks `@sensitive` ([`withholds_value`]) is one the service never
//!   discloses AT ALL, so the clause names the member and the requirement and states no value
//!   segment — neither the submitted bytes nor the `null` the framework writes for a member
//!   that was not there. Withholding it for an ABSENT member matters as much as for a present
//!   one: `null` is a value segment a client reads as the member's content, and the member AWS
//!   redacts has none;
//! * a member whose CONTENT this service does not reflect back ([`withholds_submitted_content`])
//!   has the bytes it carried withheld and nothing else: a request that did not carry the
//!   member at all submitted no content to withhold, so the clause keeps the `null` the
//!   framework writes for it.
//!
//! WHICH members the first kind are is read from this service's own Smithy model — the same
//! file the generated schemas are built from — rather than listed here, so the rule holds for
//! every `@sensitive` member of every operation in this service, in whatever operation and
//! at whatever depth the refusal found it, and nothing is keyed to an operation name, a
//! member name or a value. It has to be read here because the runtime schemas the
//! validating walk carries hold the CONSTRAINT traits and not `@sensitive`
//! (`vendor/smithy-schema-server/src/constraints.rs`, which is read-only from here): the
//! walk can say which member broke which bound, not which member may be quoted.
//!
//! The clause, the envelope, the member paths and every requirement stay where they
//! already live — the framework writes them and
//! [`service_common::validation_message`] restates the value half — so this module
//! decides one thing only: which member paths are withheld, and to which depth.

use std::collections::HashSet;
use std::sync::LazyLock;

use aws_smithy_schema_server::constraints::path;
use serde_json::{Map, Value};

/// This service's Smithy model: the one source for which members are `@sensitive`.
///
/// Embedded from the copy this crate's build script writes out of that file: the model's
/// WIRE FACTS, without the entries nothing here reads, carried as one DEFLATE stream and
/// inflated on the first read rather than held expanded in this binary's read-only data.
static MODEL_JSON: smithy_model_embed::CompressedModel =
    smithy_model_embed::CompressedModel::new(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/com-amazonaws-sts-awssecuritytokenservicev20110615.json.deflate"
    )));

/// The Smithy trait that marks a shape or a member as one whose value is not to be
/// disclosed.
const SENSITIVE_TRAIT: &str = "smithy.api#sensitive";

/// The members whose submitted CONTENT a clause of this service states no value for,
/// spelled as the model declares the member.
///
/// The attested facts a calling service presents about a workload are what STS judges the
/// request on and does not reflect back to its caller — "the facts that the calling service
/// attests about the workload, as a JSON object", which STS "records … in the CloudTrail
/// event for the request"
/// (`smithy_query(query="doc", shape="IssueWorkloadIdentityContextRequest",
/// member="AttestationDocument")`) — so a refusal of one of its declared bounds names the
/// member and the requirement and quotes nothing. The model marks no such trait on it
/// (`smithy_query(query="shape", shape="attestationDocumentType")` reports its `@length`
/// alone), so it is named here; what is withheld is the content, and the request that carried
/// none keeps the framework's own `null`.
const WITHHELD_CONTENT_MEMBERS: &[&str] = &["AttestationDocument"];

/// Every member path whose submitted content is withheld, spelled the way the validating
/// walk spells a path segment.
static WITHHELD_CONTENT: LazyLock<HashSet<String>> = LazyLock::new(|| {
    WITHHELD_CONTENT_MEMBERS
        .iter()
        .map(|member| path::member(member))
        .collect()
});

/// Every member path this service withholds the value of, as the model declares them.
///
/// Built once: the model is a compile-time constant, so the answer cannot change while the
/// process runs.
static WITHHELD_MEMBERS: LazyLock<HashSet<String>> = LazyLock::new(withheld_members);

/// Whether a refusal naming `member_path` states no value.
///
/// The path is the dotted one the validating walk builds (`tradeInToken`,
/// `tags.1.member.value`), so a member nested inside a structure or reached through a
/// collection is answered for too: a segment naming a withheld member makes the whole
/// value one this service does not disclose, since what sits under a sensitive member is
/// part of its value.
pub(crate) fn withholds_value(member_path: &str) -> bool {
    named_in(&WITHHELD_MEMBERS, member_path)
}

/// Whether a refusal naming `member_path` states no value for the CONTENT the request
/// carried ([`WITHHELD_CONTENT_MEMBERS`]).
///
/// Asked of a clause that HAS a value to state: a member the request did not carry submitted
/// no content, so its clause keeps the `null` the framework writes rather than being withheld
/// by this answer. The path is read segment by segment exactly as [`withholds_value`] reads
/// it, so a member reached through a structure or a collection is answered for too.
pub(crate) fn withholds_submitted_content(member_path: &str) -> bool {
    named_in(&WITHHELD_CONTENT, member_path)
}

/// Whether any segment of `member_path` names a member of `withheld`.
fn named_in(withheld: &HashSet<String>, member_path: &str) -> bool {
    member_path
        .split('.')
        .any(|segment| withheld.contains(segment))
}

/// The member paths of every `@sensitive` member the model declares, spelled the way the
/// validating walk spells a path segment ([`path::member`], asked rather than copied so
/// the two cannot disagree about how one member is named).
fn withheld_members() -> HashSet<String> {
    let model: Value = serde_json::from_str(MODEL_JSON.as_str()).unwrap_or(Value::Null);
    let Some(shapes) = model.get("shapes").and_then(Value::as_object) else {
        return HashSet::new();
    };
    shapes
        .values()
        .filter_map(|shape| shape.get("members").and_then(Value::as_object))
        .flat_map(|members| members.iter())
        .filter(|(_, member)| is_sensitive(member, shapes))
        .map(|(name, _)| path::member(name))
        .collect()
}

/// Whether `member` is one whose value is not disclosed: the trait sits on the member
/// itself, or on the shape the member targets (a `@sensitive` string type makes every
/// member of it sensitive).
fn is_sensitive(member: &Value, shapes: &Map<String, Value>) -> bool {
    if carries_sensitive_trait(member) {
        return true;
    }
    member
        .get("target")
        .and_then(Value::as_str)
        .and_then(|target| shapes.get(target))
        .is_some_and(carries_sensitive_trait)
}

/// Whether a shape or member node declares [`SENSITIVE_TRAIT`].
fn carries_sensitive_trait(node: &Value) -> bool {
    node.get("traits")
        .and_then(Value::as_object)
        .is_some_and(|traits| traits.contains_key(SENSITIVE_TRAIT))
}

#[cfg(test)]
mod tests {
    use super::{withholds_submitted_content, withholds_value, WITHHELD_MEMBERS};

    /// The members this service withholds are the ones the model marks `@sensitive`, read
    /// off the model rather than listed: the input members
    /// `GetDelegatedAccessTokenRequest$TradeInToken` (`tradeInTokenType`),
    /// `AssumeRoleWithWebIdentityRequest$WebIdentityToken` (`clientTokenType`) and
    /// `AssumeRoleWithSAMLRequest$SAMLAssertion` (`SAMLAssertionType`), plus
    /// `Credentials$SecretAccessKey` and `GetWebIdentityTokenResponse$WebIdentityToken`
    /// (`smithy_query(query="operation", operation="…")` reports `sensitive: true` for
    /// each).
    #[test]
    fn every_sensitive_member_of_the_model_is_withheld() {
        for member in [
            "tradeInToken",
            "webIdentityToken",
            "sAMLAssertion",
            "secretAccessKey",
        ] {
            assert!(
                WITHHELD_MEMBERS.contains(member),
                "case {member:?}: expected a @sensitive member to be withheld, got \
                 {WITHHELD_MEMBERS:?}"
            );
        }
    }

    /// RULE: a member whose CONTENT is withheld is withheld to that depth and no further —
    /// its submitted bytes are not stated, and the whole value half is not dropped, so a
    /// request that carried the member at all is the only one this answer is about.
    #[test]
    fn a_members_submitted_content_is_withheld_without_withholding_its_value_half() {
        for member in [
            "attestationDocument",
            "contexts.1.member.attestationDocument",
        ] {
            assert!(
                withholds_submitted_content(member),
                "case {member:?}: expected the content of an attested document to be withheld"
            );
            assert!(
                !withholds_value(member),
                "case {member:?}: expected the clause to keep its value half, so an absent \
                 member is still stated as the framework writes it"
            );
        }
        for member in ["policy", "roleArn", "certificateSigningRequest"] {
            assert!(
                !withholds_submitted_content(member),
                "case {member:?}: expected a member whose refusals echo what it carried to \
                 state its content"
            );
        }
    }

    /// A member the model does NOT mark sensitive keeps its value half, including the ones
    /// whose refusals this service's recordings show echoing a value.
    #[test]
    fn a_member_the_model_does_not_mark_sensitive_is_not_withheld() {
        for member in [
            "policy",
            "roleArn",
            "roleSessionName",
            "name",
            "encodedMessage",
            "durationSeconds",
            "tags.1.member.value",
            "tags.1.member.key",
            "sessionToken",
        ] {
            assert!(
                !withholds_value(member),
                "case {member:?}: expected a member the model does not mark @sensitive to keep \
                 its value"
            );
        }
    }

    /// The decision is made over the dotted PATH, so a withheld member reached through a
    /// structure or a collection is withheld too.
    #[test]
    fn a_withheld_member_is_answered_for_at_whatever_depth_it_sits() {
        for path in [
            "tradeInToken",
            "webIdentityToken",
            "sAMLAssertion",
            "credentials.secretAccessKey",
            "tokens.1.member.tradeInToken",
        ] {
            assert!(
                withholds_value(path),
                "case {path:?}: expected the path of a @sensitive member to be withheld"
            );
        }
    }
}
