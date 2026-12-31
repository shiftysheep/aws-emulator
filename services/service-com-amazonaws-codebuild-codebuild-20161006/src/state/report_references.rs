// SPDX-License-Identifier: CC0-1.0

//! What a REPORT ARN and a REPORT GROUP ARN a request hands over may be.
//!
//! Every member that addresses a report or a report group is typed `NonEmptyString`
//! (`BatchGetReportsInput$reportArns`, `BatchGetReportGroupsInput$reportGroupArns`,
//! `DescribeTestCasesInput$reportArn`), so the constraint walk admits any non-empty text and
//! the FORM question belongs to the service: a value that is not an ARN of the resource kind
//! the member addresses identifies no such resource in any account or Region, so there is
//! nothing to look up and the request is refused with the modelled `InvalidInputException`
//! before any lookup — rather than answered as a resource that merely is not held, which a
//! caller could not tell from a malformed value.
//!
//! A report ARN carries TWO parts (`report/<reportGroupName>:<reportId>`), and they are
//! judged separately: the ARN itself has to be one, and the report id behind it has to be a
//! report id — the UUID every report run this service mints is identified by
//! ([`super::report_uuid`]). An ARN whose id is not one names a report CodeBuild could never
//! have produced.

use super::{is_uuid, report_group_name_from_arn, report_ids_from_arn};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::LengthTrait;

/// What CodeBuild states as the reason the report id inside a report ARN is not a report id,
/// carried by the modelled `InvalidInputException`.
///
/// Fixed text, under [`super::INVALID_REPORT_ARN_MESSAGE`]'s rule: it names the part of the
/// value at fault and the FORM that part has, and quotes neither the rejected id nor the
/// member that carried it, so every such value is refused with the same words. Recorded
/// behaviour — the model states no message for the error.
pub const INVALID_REPORT_ID_MESSAGE: &str = "Invalid report ID: Report ID should be in UUID format";

/// Why `value` cannot address a report run, as the message the modelled
/// `InvalidInputException` carries — or `None` when it can.
///
/// The two questions are asked in the order the value is read: a value that is no report ARN
/// of this service at all ([`report_ids_from_arn`]) is refused as such, and only then is the
/// report ID it carries judged — it has to be the UUID a report run of this service is
/// identified by ([`super::report_uuid`], which derives one for every run a build produces).
///
/// The SYNTAX question only, which is what keeps the two absent-input classes apart: a
/// well-formed report ARN this account holds no run under stays the store's answer — an entry
/// in the not-found half of a batch read, or the modelled missing resource on an operation
/// that acts on one report — while a value that addresses no report at all is refused.
pub fn report_arn_violation(value: &str) -> Option<String> {
    let Some((_, report_id)) = report_ids_from_arn(value) else {
        return Some(super::INVALID_REPORT_ARN_MESSAGE.to_string());
    };
    (!is_uuid(report_id)).then(|| INVALID_REPORT_ID_MESSAGE.to_string())
}

/// Why `value` cannot address a report group, as the message the modelled
/// `InvalidInputException` carries — or `None` when it can.
///
/// [`report_arn_violation`]'s rule for the other resource the report operations address by
/// ARN alone: a report group is addressed by its ARN and by nothing else — "the ARNs that
/// identify the report groups to return" — so a value that is not a report group ARN of this
/// service ([`report_group_name_from_arn`]) identifies no report group, and only then is the
/// NAME inside the ARN judged, by the one rule a report group's name is judged by
/// ([`report_group_name_length_violation`]): a name outside the length window the model pins
/// on one is a name no group of this service was ever created under, so the ARN addresses
/// nothing whatever account it names.
pub fn report_group_arn_violation(value: &str) -> Option<String> {
    let Some(name) = report_group_name_from_arn(value) else {
        return Some(super::INVALID_REPORT_GROUP_ARN_MESSAGE.to_string());
    };
    report_group_name_length_violation(name)
}

/// How CodeBuild names a report GROUP at the start of the sentence that refuses a name outside
/// the length window the model pins on one: the resource as CodeBuild's user-facing term spells
/// it, capitalized as the first word of a sentence.
pub const REPORT_GROUP_NOUN: &str = "Report group";

/// How CodeBuild states that a name fell BELOW the model's minimum for it, inside
/// [`name_length_message`].
pub const SHORTER_THAN_CLAUSE: &str = "less than";

/// How CodeBuild states that a name rose ABOVE the model's maximum for it — the other side of
/// the same window, worded with CodeBuild's own comparison rather than the envelope's.
pub const LONGER_THAN_CLAUSE: &str = "greater than";

/// What CodeBuild states as the reason a resource's own NAME is outside the length the model
/// pins on that kind of name, carried by the modelled `InvalidInputException`.
///
/// The text is fixed around three parts the MODEL supplies: the resource the name belongs to,
/// which SIDE of the window was broken, and the bound itself, stated in characters — the unit a
/// `@length` on a string counts in. The submitted name is NOT quoted back: what a caller has to
/// repair is the length, which the bound already states, and CodeBuild's own sentence for this
/// check names neither the value nor the wire member it arrived on. THE ONE place that sentence
/// is written, because both layers that reach it have to word it alike: the constraint walk,
/// where the model's own bound on the member refuses the name before any handler runs
/// (`crate::service::refusal`), and the rules here, where a name reached through a resource's
/// ARN is judged. Recorded behaviour — the model states no message for the error.
#[must_use]
pub fn name_length_message(resource: &str, bound: &str, characters: i64) -> String {
    format!("{resource} name length cannot be {bound} {characters} characters")
}

/// Why `name` cannot be the name of a report group, as the message the modelled
/// `InvalidInputException` carries — or `None` when it can be.
///
/// The LENGTH is the whole of what a report group's name is judged by: `ReportGroupName`
/// carries no `@pattern`, so any text of the right length can be one a group was created
/// under. Both bounds come from the model itself ([`report_group_name_window`]), so no bound is
/// spelled here and the sentence states the same window the constraint walk refuses a request
/// by — which is what lets one name get one sentence whether it arrived as the name a create
/// states or inside the ARN a later request addresses the group by.
#[must_use]
pub fn report_group_name_length_violation(name: &str) -> Option<String> {
    let (shortest, longest) = report_group_name_window()?;
    let characters = i64::try_from(name.chars().count()).ok()?;
    if characters < shortest {
        return Some(name_length_message(
            REPORT_GROUP_NOUN,
            SHORTER_THAN_CLAUSE,
            shortest,
        ));
    }
    (characters > longest).then(|| name_length_message(REPORT_GROUP_NOUN, LONGER_THAN_CLAUSE, longest))
}

/// The window the model pins on a report group's own name, read from the member that carries it
/// on the operation that CREATES one (`CreateReportGroup$name`, targeting `ReportGroupName`) —
/// or `None` where the model bounds that member on neither side, which no sentence can then
/// state.
///
/// Read from the schema rather than spelled, so the bounds a refusal states are the model's and
/// a model update carries through on its own;
/// `tests::the_window_a_report_group_name_is_held_to_is_the_models_own` pins it.
fn report_group_name_window() -> Option<(i64, i64)> {
    let member = crate::ops::types::CREATE_REPORT_GROUP_INPUT_SCHEMA
        .members()
        .iter()
        .copied()
        .find(|member| member.member_name() == Some("name"))?;
    let length = length_of(member)?;
    Some((length.min?, length.max?))
}

/// The `@length` the model attaches to `member`, if it bounds its length at all.
fn length_of(member: &Schema) -> Option<LengthTrait> {
    let carried = member.traits()?.get(&LengthTrait::TRAIT_ID)?;
    carried.as_any().downcast_ref::<LengthTrait>().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region the rows below are written for.
    const REGION: &str = "us-west-2";

    /// RULE: a value addresses a report run only when it is a report ARN of this service
    /// whose report id is the UUID a run is identified by; a value that is no report ARN is
    /// refused as such, and a report ARN carrying anything else as its id is refused for the
    /// id.
    ///
    /// The rows span both halves of the rule: the forms a value can fail to be a report ARN
    /// in, the forms an id can fail to be a UUID in, and — the accepted side — a UUID this
    /// service really mints, under a group name carrying a colon of its own.
    #[test]
    fn a_report_arn_is_judged_as_an_arn_and_then_as_a_report_id() {
        // The id a run carries is the build's own ([`super::super::report_uuid`]), so the id
        // this row mints is minted the way a build's is.
        let minted = super::super::report_uuid(&format!(
            "proj:{}",
            super::super::build_uuid("proj", 1, 1_700_000_000_000)
        ));
        let accepted = [
            ("a minted report id", super::super::report_arn(REGION, "group", &minted)),
            (
                "a lower-case uuid",
                super::super::report_arn(REGION, "group", "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11"),
            ),
            (
                "an upper-case uuid",
                super::super::report_arn(REGION, "group", "3F3EC2B3-57B1-4A16-9A6A-4A4D2B9C9A11"),
            ),
            (
                "a group name carrying a colon",
                super::super::report_arn(REGION, "suite:coverage", &minted),
            ),
        ];
        for (case, arn) in accepted {
            assert_eq!(
                report_arn_violation(&arn),
                None,
                "case {case:?}: expected {arn} to address a report, got {:?}",
                report_arn_violation(&arn)
            );
        }

        let not_an_arn = [
            ("a bare group name", "group".to_string()),
            ("a group and id, unqualified", format!("group:{minted}")),
            (
                "the report group's own ARN",
                super::super::report_group_arn(REGION, "group"),
            ),
            (
                "a build ARN of this service",
                super::super::build_arn(REGION, &format!("group:{minted}")),
            ),
            ("the empty value", String::new()),
        ];
        for (case, value) in not_an_arn {
            assert_eq!(
                report_arn_violation(&value).as_deref(),
                Some(super::super::INVALID_REPORT_ARN_MESSAGE),
                "case {case:?}: expected the report-ARN sentence, got {:?}",
                report_arn_violation(&value)
            );
        }

        // Every way the id behind a well-formed report ARN can fail to be a UUID: a short
        // token, a word, a uuid missing or gaining a group, one with a non-hex digit, and one
        // whose groups are the wrong length.
        for id in [
            "0abc1234",
            "no-such-run",
            "3f3ec2b3-57b1-4a16-9a6a",
            "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11-0000",
            "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9axx",
            "3f3ec2b-357b1-4a16-9a6a-4a4d2b9c9a11",
        ] {
            let arn = super::super::report_arn(REGION, "group", id);
            assert_eq!(
                report_arn_violation(&arn).as_deref(),
                Some(INVALID_REPORT_ID_MESSAGE),
                "case {id:?}: expected the report-id sentence, got {:?}",
                report_arn_violation(&arn)
            );
        }
    }

    /// RULE: a value addresses a report group only when it is a report group ARN of this
    /// service whose name is within the length window the model pins on a report group's name.
    #[test]
    fn a_report_group_is_addressed_by_its_own_arn_alone() {
        let longest: String = "n".repeat(128);
        for name in ["group", "suite:coverage", "ab", "Group_9-x", longest.as_str()] {
            let arn = super::super::report_group_arn(REGION, name);
            assert_eq!(
                report_group_arn_violation(&arn),
                None,
                "case {name:?}: expected {arn} to address a report group, got {:?}",
                report_group_arn_violation(&arn)
            );
        }
        let refused = [
            ("a bare name", "group".to_string()),
            ("the empty value", String::new()),
            (
                "a report ARN of this service",
                super::super::report_arn(REGION, "group", "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11"),
            ),
            (
                "a project ARN of this service",
                super::super::project_arn(REGION, "group"),
            ),
            (
                "another service's ARN",
                format!("arn:aws:codepipeline:{REGION}:000000000000:report-group/group"),
            ),
            (
                "a report group resource with no name",
                super::super::report_group_arn(REGION, ""),
            ),
        ];
        for (case, value) in refused {
            assert_eq!(
                report_group_arn_violation(&value).as_deref(),
                Some(super::super::INVALID_REPORT_GROUP_ARN_MESSAGE),
                "case {case:?}: expected the report-group-ARN sentence, got {:?}",
                report_group_arn_violation(&value)
            );
        }
    }

    /// RULE: a report group's name is judged by its LENGTH against the window the model pins on
    /// it, and a name outside that window is refused with the sentence naming the resource, the
    /// side of the window and the model's own bound — whether the name arrived as the name a
    /// create states or inside the ARN a later request addresses the group by.
    ///
    /// The rows span both sides of the window, each published bound (accepted) and one
    /// character past it (refused), and a name of neither extreme.
    #[test]
    fn a_report_group_name_is_judged_by_the_window_the_model_pins_on_it() {
        /// The bounds `ReportGroupName` carries
        /// (`smithy_query(query="shape",shape="ReportGroupName")`), which the rule reads off
        /// the model rather than from here — spelled only to drive the rows.
        const WINDOW: (usize, usize) = (2, 128);
        let (shortest, longest) = WINDOW;
        let too_short = Some(name_length_message(
            REPORT_GROUP_NOUN,
            SHORTER_THAN_CLAUSE,
            i64::try_from(shortest).expect("a modelled bound"),
        ));
        let too_long = Some(name_length_message(
            REPORT_GROUP_NOUN,
            LONGER_THAN_CLAUSE,
            i64::try_from(longest).expect("a modelled bound"),
        ));
        // (case, the name, the sentence it is refused with)
        let rows: [(&str, String, Option<String>); 7] = [
            ("the empty name", String::new(), too_short.clone()),
            ("one character", "n".to_string(), too_short.clone()),
            ("the published minimum", "n".repeat(shortest), None),
            ("a name within the window", "n".repeat(32), None),
            ("the published maximum", "n".repeat(longest), None),
            (
                "one character past the maximum",
                "n".repeat(longest + 1),
                too_long.clone(),
            ),
            ("far past the maximum", "n".repeat(longest * 4), too_long),
        ];

        for (case, name, expected) in rows {
            let stated = report_group_name_length_violation(&name);
            assert_eq!(
                stated,
                expected,
                "case {case:?} ({} characters): expected {expected:?}, got {stated:?}",
                name.chars().count()
            );
            // The ARN a request addresses the group by is judged by the same rule, so the two
            // layers cannot word one name two ways. The empty name is the one row this cannot
            // be asked of: an ARN carrying no name at all is no report group ARN.
            if name.is_empty() {
                continue;
            }
            let arn = super::super::report_group_arn(REGION, &name);
            let through_arn = report_group_arn_violation(&arn);
            assert_eq!(
                through_arn, expected,
                "case {case:?}: the ARN form must be judged alike, got {through_arn:?}"
            );
        }
    }

    /// RULE: the window a report group's name is held to is read from the MODEL — the member
    /// that carries it on the operation that creates one — so no bound is spelled in the rule
    /// and a model update carries through on its own.
    #[test]
    fn the_window_a_report_group_name_is_held_to_is_the_models_own() {
        let member = crate::ops::types::CREATE_REPORT_GROUP_INPUT_SCHEMA
            .members()
            .iter()
            .copied()
            .find(|member| member.member_name() == Some("name"))
            .expect("the input that creates a report group declares its name");
        let length = length_of(member).expect("the model bounds a report group's name");
        assert_eq!(
            report_group_name_window(),
            Some((
                length.min.expect("a minimum"),
                length.max.expect("a maximum")
            )),
            "expected the member's own @length, got {:?}",
            report_group_name_window()
        );
    }
}
