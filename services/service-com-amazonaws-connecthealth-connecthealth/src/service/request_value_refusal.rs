// SPDX-License-Identifier: CC0-1.0

//! How the planes of this service that DISCLOSE NOTHING of a request word a refusal of the
//! request's own values.
//!
//! RECORDED behaviour, and the rule this module keeps: a refusal of a value the request
//! itself carried names neither that value nor, for a value in the request BODY, the member
//! it was carried in:
//!
//! * a value bound to the request URI (an `@httpLabel` path segment, an `@httpQuery`
//!   parameter) is refused with the standard constraint clause naming the member and the
//!   requirement it failed and NOT the value ([`request_line_refusal`]) — and where that
//!   requirement is a `@pattern`, the expression is quoted as the rule it states about the
//!   whole value, without the anchors a model writes around it;
//! * a BODY the operation's own shapes reject is refused with this service's ONE fixed
//!   request-validation sentence ([`crate::service::error_detail::REQUEST_VALIDATION_FAILED_MESSAGE`]),
//!   which names neither the member nor the value ([`body_refusal`]).
//!
//! Nothing about either sentence is written here: the violations are the framework's own and
//! so is the rendering ([`envelope`]), which already has a withheld-value clause
//! ([`Violation::sensitive`], the flag its renderer reads to leave the value out), so the
//! wording SELECTS that clause rather than writing a second one — the same selection
//! [`crate::service::authorizer_refusal::request_line_refusal`] already makes for the
//! patient-insights runtime host, applied here to the other planes recorded stating it.
//!
//! The planes served this way are named where they are served
//! ([`crate::service::EmulatedService::new`]): the domain CREATE of the regional control plane
//! (`POST /domain`, every member of which is bound to the request body), the dataset surface
//! of that same plane (`/domains/{domainId}/datasets…`) and the medical-coding operations of
//! the runtime host (`/domain/{domainId}/medical-coding-job…`, `/domain/{domainId}/feedback`).
//! Every other plane keeps the wording its own recordings show — the subscription and domain
//! listings state the framework's value-echoing clause for a page size outside its bound, and
//! the patient-insights pair states the collapse its own door carries.
//!
//! Two members are never worded here. One is the `domainId` every operation of this service is
//! scoped by, which this service states in a sentence of ITS OWN
//! ([`crate::service::domain_id_refusal`]) wherever it is refused. A refusal naming it is
//! declined whole, so the layer behind the door states that sentence instead of this clause
//! quoting half of it. The other is the `tags` map the domain create carries: an entry this
//! service does not accept is refused by the one check every operation that accepts a `TagMap`
//! shares ([`crate::service::tag_bounds::accepted_entries`]), in that check's own sentence
//! naming the constraint the entry broke, so a refusal naming that member is declined for the
//! same reason.

use ::aws_smithy_schema_server::{envelope, Violation, ViolationKind};
use ::service_common::validation::SubmittedEcho;
use ::smithy_server_runtime::Refused;

/// The error code a refusal of the request's own values carries: the shape this service's
/// model declares for invalid client input (`ValidationException`, `@error client`,
/// `@httpError 400`), which is the code the framework's own clause already carries — so
/// wording the sentence leaves what a client branches on untouched.
const VALIDATION_EXCEPTION_CODE: &str = "ValidationException";

/// The member a request names a domain by, spelled as the model spells it — which is also
/// how a violation path spells it, since a path names a member in lowerCamel
/// (`vendor/smithy-schema-server/src/constraints.rs`, `path::member`).
const DOMAIN_ID_MEMBER: &str = "domainId";

/// The TAG MAP member of the one operation served this way that accepts one, spelled the way
/// this service already spells it ([`crate::service::tag_bounds::TAG_MAP_MEMBER`]) rather than
/// a second copy of the name.
const TAG_MAP_MEMBER: &str = super::tag_bounds::TAG_MAP_MEMBER;

/// `kind` as the requirement it states about the WHOLE value.
///
/// A `@pattern` is the one requirement a clause quotes the model's own text for, and the
/// validator in front of these planes matches that expression against the whole value, so the
/// `^`/`$` a model writes around an expression state nothing the clause has to carry: the
/// expression is quoted without them. Every other requirement is a bound the clause states in
/// words and is passed through untouched.
fn stated_over_the_whole_value(kind: &ViolationKind) -> ViolationKind {
    match kind {
        ViolationKind::Pattern(expression) => {
            let stated = expression.strip_prefix('^').unwrap_or(expression);
            let stated = stated.strip_suffix('$').unwrap_or(stated);
            ViolationKind::Pattern(stated.to_string())
        }
        other => other.clone(),
    }
}

/// Whether `violation` names `member` — the member a violation path OPENS with, since a path
/// names the outermost member first and a nested one after a `.`.
fn names_the_member(violation: &Violation, member: &str) -> bool {
    violation
        .path
        .split('.')
        .next()
        .is_some_and(|named| named == member)
}

/// Whether `violation` names the one member this service words a refusal of itself
/// ([`crate::service::domain_id_refusal`]).
fn names_the_domain_id(violation: &Violation) -> bool {
    names_the_member(violation, DOMAIN_ID_MEMBER)
}

/// How these planes word a refusal of a value the request carries OUTSIDE its body: the
/// framework's own clause and envelope, with the offending VALUE withheld and a `@pattern`
/// quoted as [`stated_over_the_whole_value`] states it.
///
/// `None` for a refusal naming the `domainId` member, which this service states in its own
/// sentence behind the door, and for no violation at all.
#[must_use]
pub fn request_line_refusal(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    if refused.iter().any(|(violation, _)| names_the_domain_id(violation)) {
        return None;
    }
    let withheld: Vec<Violation> = refused
        .iter()
        .map(|(violation, _)| Violation {
            kind: stated_over_the_whole_value(&violation.kind),
            value: None,
            sensitive: true,
            ..violation.clone()
        })
        .collect();
    Some(Refused {
        code: VALIDATION_EXCEPTION_CODE.to_string(),
        message: envelope(&withheld)?,
    })
}

/// How these planes word a refusal of the request's BODY: this service's one fixed
/// request-validation sentence, naming neither the member that was at fault nor what it held.
///
/// Every class of body refusal is worded the same way, including an absent `@required`
/// member: the sentence states nothing about the body a request carried, so there is nothing
/// per-class for it to say.
///
/// One member is declined whole, for the reason the `domainId` of [`request_line_refusal`] is:
/// a `tags` ENTRY this service does not accept is refused by the one check every operation that
/// accepts a `TagMap` shares ([`crate::service::tag_bounds::accepted_entries`]), in that
/// check's own sentence naming the constraint the entry broke — so the entry rule is stated the
/// same way whichever operation carried the map, and this sentence does not pre-empt it.
#[must_use]
pub fn body_refusal(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    if refused
        .iter()
        .any(|(violation, _)| names_the_member(violation, TAG_MAP_MEMBER))
    {
        return None;
    }
    (!refused.is_empty()).then(|| Refused {
        code: VALIDATION_EXCEPTION_CODE.to_string(),
        message: super::error_detail::REQUEST_VALIDATION_FAILED_MESSAGE.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn violation(
        path: &str,
        kind: ViolationKind,
        value: Option<&str>,
    ) -> (Violation, SubmittedEcho) {
        let echo = match value {
            Some(value) => SubmittedEcho::Rendered(value.to_string()),
            None => SubmittedEcho::Absent,
        };
        (
            Violation {
                path: path.to_string(),
                kind,
                value: value.map(str::to_string),
                sensitive: false,
            },
            echo,
        )
    }

    /// RULE: a refused value the request carries outside its body is named by its member and
    /// the requirement it failed, and by nothing the request held — whichever requirement,
    /// and whatever the value.
    #[test]
    fn a_refused_request_value_is_never_echoed_back() {
        let rows: Vec<(&str, (Violation, SubmittedEcho), &str)> = vec![
            (
                "a page size past its bound",
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("100".to_string()),
                    Some("101"),
                ),
                "1 validation error detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 100",
            ),
            (
                "a page size below its bound",
                violation(
                    "maxResults",
                    ViolationKind::MinValue("1".to_string()),
                    Some("0"),
                ),
                "1 validation error detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value greater than or equal to 1",
            ),
            (
                "a label outside its pattern",
                violation(
                    "datasetId",
                    ViolationKind::Pattern("^[a-z0-9]{1,64}$".to_string()),
                    Some("Not-A-Dataset-Id"),
                ),
                "1 validation error detected: Value at 'datasetId' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: [a-z0-9]{1,64}",
            ),
            (
                "a label past its length",
                violation("jobId", ViolationKind::MaxLength(36), Some("j".repeat(37).as_str())),
                "1 validation error detected: Value at 'jobId' failed to satisfy constraint: \
                 Member must have length less than or equal to 36",
            ),
        ];
        for (case, refused, expected) in &rows {
            let stated = request_line_refusal(std::slice::from_ref(refused))
                .unwrap_or_else(|| panic!("case {case:?}: expected a stated refusal"));
            assert_eq!(
                stated.message, *expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION_CODE,
                "case {case:?}: expected the modelled code, got {:?}",
                stated.code
            );
            let value = refused.0.value.clone().unwrap_or_default();
            assert!(
                !stated.message.contains(value.as_str()),
                "case {case:?}: the submitted value must be withheld, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a `@pattern` is quoted as the rule it states about the whole value — the model's
    /// own expression without the anchors written around it, and unchanged where the model
    /// writes none or only one.
    #[test]
    fn a_quoted_pattern_carries_no_anchor() {
        for (case, declared, expected) in [
            ("both anchors", "^[a-z0-9]{1,64}$", "[a-z0-9]{1,64}"),
            ("no anchor", "[\\s\\S]*\\S[\\s\\S]*", "[\\s\\S]*\\S[\\s\\S]*"),
            ("a leading anchor only", "^sub-[a-zA-Z0-9]{21}", "sub-[a-zA-Z0-9]{21}"),
            ("a trailing anchor only", "[a-z0-9]{1,64}$", "[a-z0-9]{1,64}"),
            // An alternation whose own branches carry the anchors keeps every character of
            // them: only the pair AROUND the expression states nothing about the value.
            (
                "anchors inside an alternation",
                "^(hai-|dom-)[a-z0-9]+$",
                "(hai-|dom-)[a-z0-9]+",
            ),
        ] {
            let stated = stated_over_the_whole_value(&ViolationKind::Pattern(declared.to_string()));
            assert_eq!(
                stated,
                ViolationKind::Pattern(expected.to_string()),
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a refusal naming the domain-id member is left to the sentence this service
    /// states for it, whether it names that member alone or beside another.
    #[test]
    fn a_domain_id_refusal_is_left_to_this_services_own_sentence() {
        let pattern = ViolationKind::Pattern("^(hai-|dom-)[a-z0-9]+$".to_string());
        let rows: Vec<(&str, Vec<(Violation, SubmittedEcho)>)> = vec![
            (
                "the domain id alone",
                vec![violation("domainId", pattern.clone(), Some("xxx-0"))],
            ),
            (
                "the domain id beside another member",
                vec![
                    violation("domainId", pattern.clone(), Some("xxx-0")),
                    violation(
                        "maxResults",
                        ViolationKind::MaxValue("100".to_string()),
                        Some("101"),
                    ),
                ],
            ),
            ("no violation at all", Vec::new()),
        ];
        for (case, refused) in &rows {
            let stated = request_line_refusal(refused);
            assert!(
                stated.is_none(),
                "case {case:?}: expected the refusal left to the layers behind the door, got \
                 {stated:?}"
            );
        }
    }

    /// RULE: a refused BODY is one fixed sentence, whichever member was at fault and whatever
    /// it held — including a member the request left out.
    #[test]
    fn a_refused_body_is_one_fixed_sentence() {
        let rows: Vec<(&str, Vec<(Violation, SubmittedEcho)>)> = vec![
            (
                "a required member left out",
                vec![violation("config", ViolationKind::MissingRequiredMember, None)],
            ),
            (
                "a value outside its pattern",
                vec![violation(
                    "name",
                    ViolationKind::Pattern("^[\\x20-\\x7E]*$".to_string()),
                    Some("a name"),
                )],
            ),
            (
                "a nested member and a top-level one at once",
                vec![
                    violation(
                        "outputDataConfig.s3OutputPath",
                        ViolationKind::MissingRequiredMember,
                        None,
                    ),
                    violation("text", ViolationKind::MinLength(1), Some("")),
                ],
            ),
        ];
        for (case, refused) in &rows {
            let stated = body_refusal(refused)
                .unwrap_or_else(|| panic!("case {case:?}: expected a stated refusal"));
            assert_eq!(
                stated.message,
                super::super::error_detail::REQUEST_VALIDATION_FAILED_MESSAGE,
                "case {case:?}: expected this service's fixed sentence, got {:?}",
                stated.message
            );
            for named in ["config", "name", "outputDataConfig", "s3OutputPath", "text"] {
                assert!(
                    !stated.message.contains(named),
                    "case {case:?}: the sentence must name no member, got {:?}",
                    stated.message
                );
            }
        }
        assert!(
            body_refusal(&[]).is_none(),
            "case \"no violation at all\": expected nothing stated"
        );
    }

    /// RULE: a body refusal naming the TAG MAP is left to the one entry check every operation
    /// that accepts a `TagMap` shares, whether it names that member alone, a nested path under
    /// it, or that member beside another.
    #[test]
    fn a_tag_map_refusal_is_left_to_the_shared_entry_check() {
        let rows: Vec<(&str, Vec<(Violation, SubmittedEcho)>)> = vec![
            (
                "the map alone",
                vec![violation("tags", ViolationKind::MaxLength(256), Some("v"))],
            ),
            (
                "a nested path under the map",
                vec![violation(
                    "tags.value",
                    ViolationKind::MaxLength(256),
                    Some("v"),
                )],
            ),
            (
                "the map beside another member",
                vec![
                    violation("tags", ViolationKind::MaxLength(256), Some("v")),
                    violation("name", ViolationKind::MaxLength(64), Some("n")),
                ],
            ),
        ];
        for (case, refused) in &rows {
            let stated = body_refusal(refused);
            assert!(
                stated.is_none(),
                "case {case:?}: expected the refusal left to the layers behind the door, got \
                 {stated:?}"
            );
        }
    }
}
