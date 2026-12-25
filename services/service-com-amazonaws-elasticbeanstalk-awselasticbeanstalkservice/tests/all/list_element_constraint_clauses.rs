// SPDX-License-Identifier: CC0-1.0

//! What a request-validation clause states at a COLLECTION member when one of that member's
//! ELEMENTS breaks a constraint, driven end to end over this service's awsQuery HTTP surface
//! with the shared harness in `crate::harness`.
//!
//! RULE: such a failure is stated ONCE, at the collection member, quoting the offending
//! elements in the order the request carried them, with every requirement that member's
//! ELEMENT shape carries bracketed inside `Member must satisfy constraint: [ … ]` — not only
//! the requirement the offending value happened to break:
//!
//! ```text
//! 1 validation error detected: Value '[<element>, …]' at '<member>' failed to satisfy
//! constraint: Member must satisfy constraint: [<every requirement>, …]
//! ```
//!
//! So a request breaking two of one element shape's constraints is still ONE validation
//! error about one member, and the bracket reads the same whichever of those requirements
//! the value broke. The order inside it is AWS's: the `@length` maximum, then its minimum,
//! then the expression this service holds a name to.
//!
//! The envelope wording is stated through `crate::request_refusals::envelope`, so this suite
//! keeps no second copy of it.

use crate::harness::Emulator;
use crate::request_refusals::envelope;

/// The requirement set the element shape of a list of VERSION LABELS carries.
///
/// Source: `VersionLabel`'s modelled `@length` 1..100 (smithy_query shape="VersionLabel")
/// and the expression a refusal of one of this service's path-segment names states beside
/// those bounds (`eb::service::constraint_clauses::APPLICATION_NAME_PATTERN`).
const VERSION_LABEL_SET: &str = "Member must satisfy constraint: [Member must have length less \
                                 than or equal to 100, Member must have length greater than or \
                                 equal to 1, Member must satisfy regular expression pattern: \
                                 [^/]+]";

/// The requirement set the element shape of a list of APPLICATION NAMES carries: the same
/// bounds (`ApplicationName` is modelled `@length` 1..100) and the same expression.
const APPLICATION_NAME_SET: &str = VERSION_LABEL_SET;

/// The requirement set the element shape of a list of ENVIRONMENT NAMES carries.
///
/// Source: `EnvironmentName`'s modelled `@length` 4..40 (smithy_query shape="EnvironmentName").
const ENVIRONMENT_NAME_SET: &str = "Member must satisfy constraint: [Member must have length \
                                    less than or equal to 40, Member must have length greater \
                                    than or equal to 4]";

/// The requirement set the element shape of a list of TAG KEYS carries.
///
/// Source: `TagKey`'s modelled `@length` 1..128 (smithy_query shape="TagKey").
const TAG_KEY_SET: &str = "Member must satisfy constraint: [Member must have length less than or \
                           equal to 128, Member must have length greater than or equal to 1]";

/// An ARN of this service that `UpdateTagsForResource` names a resource with: the refusal
/// this suite asserts is a statement about the SHAPE of the request, raised before anything
/// is looked up, so the ARN only has to be a well-formed value.
const RESOURCE_ARN: &str = "arn:aws:elasticbeanstalk:us-west-2:000000000000:application/clause-app";

/// One request carrying a list whose elements are at fault, and the clause it must earn.
struct ElementCase {
    case: &'static str,
    action: &'static str,
    /// The list member's elements, in the order the request carries them.
    elements: &'static [&'static str],
    /// The request parameter prefix the elements are sent under
    /// (`<prefix>.1`, `<prefix>.2`, …).
    prefix: &'static str,
    /// The other parameters the request carries.
    other: &'static [(&'static str, &'static str)],
    /// The member path the clause names.
    member: &'static str,
    /// The elements the clause quotes, in the order it quotes them.
    quoted: &'static [&'static str],
    /// The requirement set the clause nests.
    set: &'static str,
}

/// 101 characters — one past `VersionLabel`'s modelled maximum of 100.
const LONG_LABEL: &str = "vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv";

/// 41 characters — one past `EnvironmentName`'s modelled maximum of 40.
const LONG_ENVIRONMENT: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";

/// 129 characters — one past `TagKey`'s modelled maximum of 128.
const LONG_TAG_KEY: &str = "kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk";

/// The rows span what the rule generalises over: which constraint of the element shape the
/// value broke (the length maximum, the length minimum, the expression), the element shape
/// itself and its bounds (version label 1..100, environment name 4..40, tag key 1..128,
/// application name 1..100), the operation and the list member, how many elements are at
/// fault, whether a satisfying element sits beside an offending one, and whether ONE element
/// breaks one requirement or two.
const CASES: &[ElementCase] = &[
    ElementCase {
        case: "a version label past its maximum length",
        action: "ComposeEnvironments",
        elements: &[LONG_LABEL],
        prefix: "VersionLabels.member",
        other: &[],
        member: "versionLabels",
        quoted: &[LONG_LABEL],
        set: VERSION_LABEL_SET,
    },
    ElementCase {
        case: "a version label under its minimum length",
        action: "ComposeEnvironments",
        elements: &[""],
        prefix: "VersionLabels.member",
        other: &[],
        member: "versionLabels",
        quoted: &[""],
        set: VERSION_LABEL_SET,
    },
    ElementCase {
        case: "two version labels past their maximum length",
        action: "ComposeEnvironments",
        elements: &[LONG_LABEL, LONG_LABEL],
        prefix: "VersionLabels.member",
        other: &[("ApplicationName", "clause-app")],
        member: "versionLabels",
        quoted: &[LONG_LABEL, LONG_LABEL],
        set: VERSION_LABEL_SET,
    },
    ElementCase {
        case: "an environment name under its minimum length",
        action: "DescribeEnvironments",
        elements: &["eb3"],
        prefix: "EnvironmentNames.member",
        other: &[],
        member: "environmentNames",
        quoted: &["eb3"],
        set: ENVIRONMENT_NAME_SET,
    },
    ElementCase {
        case: "an environment name past its maximum length",
        action: "DescribeEnvironments",
        elements: &[LONG_ENVIRONMENT],
        prefix: "EnvironmentNames.member",
        other: &[],
        member: "environmentNames",
        quoted: &[LONG_ENVIRONMENT],
        set: ENVIRONMENT_NAME_SET,
    },
    ElementCase {
        case: "a satisfying environment name beside two that are too short",
        action: "DescribeEnvironments",
        elements: &["eb3", "long-enough", "e4"],
        prefix: "EnvironmentNames.member",
        other: &[],
        member: "environmentNames",
        quoted: &["eb3", "e4"],
        set: ENVIRONMENT_NAME_SET,
    },
    ElementCase {
        case: "a tag key past its maximum length",
        action: "UpdateTagsForResource",
        elements: &[LONG_TAG_KEY],
        prefix: "TagsToRemove.member",
        other: &[("ResourceArn", RESOURCE_ARN)],
        member: "tagsToRemove",
        quoted: &[LONG_TAG_KEY],
        set: TAG_KEY_SET,
    },
    ElementCase {
        case: "a tag key under its minimum length",
        action: "UpdateTagsForResource",
        elements: &[""],
        prefix: "TagsToRemove.member",
        other: &[("ResourceArn", RESOURCE_ARN)],
        member: "tagsToRemove",
        quoted: &[""],
        set: TAG_KEY_SET,
    },
    ElementCase {
        case: "an application name outside the expression alone",
        action: "DescribeApplications",
        elements: &["clause/app"],
        prefix: "ApplicationNames.member",
        other: &[],
        member: "applicationNames",
        quoted: &["clause/app"],
        set: APPLICATION_NAME_SET,
    },
    ElementCase {
        case: "one application name breaking the expression and the length floor at once",
        action: "DescribeApplications",
        elements: &[""],
        prefix: "ApplicationNames.member",
        other: &[],
        member: "applicationNames",
        quoted: &[""],
        set: APPLICATION_NAME_SET,
    },
];

/// RULE, over the rows above.
#[tokio::test]
async fn a_collection_clause_states_every_requirement_its_element_shape_carries() {
    let emulator = Emulator::new();

    for ElementCase {
        case,
        action,
        elements,
        prefix,
        other,
        member,
        quoted,
        set,
    } in CASES
    {
        let mut params: Vec<(String, String)> = other
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
            .collect();
        for (index, element) in elements.iter().enumerate() {
            params.push((format!("{prefix}.{}", index + 1), (*element).to_string()));
        }
        let borrowed: Vec<(&str, &str)> = params
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let refused = emulator.call(action, &borrowed).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (400, "ValidationError"),
            "case {case:?}: expected HTTP 400 ValidationError, got {} and body {}",
            refused.status,
            refused.body
        );
        let expected = format!(
            "{}Value '[{}]' at '{member}' failed to satisfy constraint: {set}",
            envelope(1),
            quoted.join(", ")
        );
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.error_message()
        );
    }
}

/// One request carrying an element every requirement of its shape admits.
struct AdmittedCase<'a> {
    case: &'a str,
    action: &'a str,
    /// The request parameter the element is sent as.
    parameter: &'a str,
    /// The element itself, at a bound its shape admits.
    element: &'a str,
    /// The other parameters the request carries.
    other: &'a [(&'a str, &'a str)],
}

/// The other side of the same rule: an element every requirement of its shape admits earns no
/// request-validation refusal at all, so the bracket above is never stated about a value the
/// member accepts.
///
/// The rows are the same members, each carrying an element at a bound its shape admits — the
/// shortest, the longest, and an ordinary value.
#[tokio::test]
async fn an_element_its_shape_admits_is_not_refused_as_malformed() {
    let emulator = Emulator::new();

    // The lengths are the modelled bounds of each element shape.
    let longest_label = "v".repeat(100);
    let longest_environment = "e".repeat(40);
    let longest_tag_key = "k".repeat(128);
    let rows: [AdmittedCase; 7] = [
        AdmittedCase {
            case: "a version label of one character, its modelled minimum",
            action: "ComposeEnvironments",
            parameter: "VersionLabels.member.1",
            element: "v",
            other: &[],
        },
        AdmittedCase {
            case: "a version label of the modelled maximum length",
            action: "ComposeEnvironments",
            parameter: "VersionLabels.member.1",
            element: longest_label.as_str(),
            other: &[],
        },
        AdmittedCase {
            case: "an environment name of four characters, its modelled minimum",
            action: "DescribeEnvironments",
            parameter: "EnvironmentNames.member.1",
            element: "eb34",
            other: &[],
        },
        AdmittedCase {
            case: "an environment name of the modelled maximum length",
            action: "DescribeEnvironments",
            parameter: "EnvironmentNames.member.1",
            element: longest_environment.as_str(),
            other: &[],
        },
        AdmittedCase {
            case: "a tag key of one character, its modelled minimum",
            action: "UpdateTagsForResource",
            parameter: "TagsToRemove.member.1",
            element: "k",
            other: &[("ResourceArn", RESOURCE_ARN)],
        },
        AdmittedCase {
            case: "a tag key of the modelled maximum length",
            action: "UpdateTagsForResource",
            parameter: "TagsToRemove.member.1",
            element: longest_tag_key.as_str(),
            other: &[("ResourceArn", RESOURCE_ARN)],
        },
        AdmittedCase {
            case: "an ordinary application name",
            action: "DescribeApplications",
            parameter: "ApplicationNames.member.1",
            element: "clause-app",
            other: &[],
        },
    ];

    for AdmittedCase {
        case,
        action,
        parameter,
        element,
        other,
    } in rows
    {
        let mut params: Vec<(&str, &str)> = other.to_vec();
        params.push((parameter, element));
        let answered = emulator.call(action, &params).await;
        assert_ne!(
            answered.error_code(),
            "ValidationError",
            "case {case:?}: an element the member's shape admits must not be refused as \
             malformed, got {} and body {}",
            answered.status,
            answered.body
        );
    }
}
