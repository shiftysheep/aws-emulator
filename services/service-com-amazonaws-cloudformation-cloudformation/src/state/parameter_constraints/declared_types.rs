// SPDX-License-Identifier: CC0-1.0

//! Which `Type` a `Parameters` entry may declare at all.
//!
//! ## The rule this module implements
//!
//! `Type` is the one member of a parameter declaration that is REQUIRED, and the types it may
//! name are a published, closed set: "the data type for the parameter", whose value is one of
//! `String`, `Number`, `List<Number>` or `CommaDelimitedList`, one of the AWS-specific
//! parameter types, or one of the SSM parameter types. The set is closed because every one of
//! them says how CloudFormation reads the value — as one value or as an array of them, as a
//! resource identifier to resolve, or as the name of a parameter whose value is read out of
//! Parameter Store — so a type outside it says nothing about any value and the template
//! declares no parameter at all.
//!
//! So a declaration naming any other type is a template-FORMAT error, decided from the document
//! alone before any value is judged: the refusal names the type as the template spelled it
//! ([`unrecognized`]), since the author's own spelling is what has to be corrected — which is
//! what makes a lower-case `string`, a `List<String>` and a misspelled AWS-specific type each
//! refused rather than read as something near it.
//!
//! The catalogues themselves are not copied here: the AWS-specific types are the ones the
//! resolution of such a value is driven from ([`super::aws_specific_types`]) and the SSM-typed
//! spelling is the one Parameter Store resolution reads
//! ([`super::super::ssm_parameters::resolved_as`]), so a type this emulator resolves and a type
//! it admits cannot drift apart.

use super::super::ssm_parameters;
use super::aws_specific_types::{is_published, LIST_TYPE_CLOSE, LIST_TYPE_OPEN};

/// The types a parameter carries its OWN value with, as the `Type` member publishes them:
/// "String: a literal string", "Number: an integer or float", "List<Number>: an array of
/// integers or floats" and "CommaDelimitedList: an array of literal strings that are separated
/// by commas".
///
/// `List<String>` is deliberately NOT among them: the published list of a template's own types
/// carries `List<Number>` and `CommaDelimitedList`, and an array of strings is what the second
/// of those is.
const OWN_VALUE_TYPES: [&str; 4] = ["String", "Number", "List<Number>", "CommaDelimitedList"];

/// The SSM parameter type whose value is a parameter KEY rather than the value held under it:
/// "AWS::SSM::Parameter::Name — the name of a Systems Manager parameter key".
const SSM_PARAMETER_NAME: &str = "AWS::SSM::Parameter::Name";

/// The types an `AWS::SSM::Parameter::Value<…>` may resolve a value AS, beside the AWS-specific
/// ones and `List<…>`s of those: the published SSM parameter types name
/// `AWS::SSM::Parameter::Value<String>`, `…<List<String>>` and `…<CommaDelimitedList>`.
const SSM_VALUE_TYPES: [&str; 3] = ["String", "List<String>", "CommaDelimitedList"];

/// Whether `declared` is a parameter type the service publishes (see the module docs).
pub fn recognised(declared: &str) -> bool {
    OWN_VALUE_TYPES.contains(&declared)
        || declared == SSM_PARAMETER_NAME
        || names_a_resource(declared)
        || ssm_parameters::resolved_as(declared).is_some_and(|resolved_as| {
            SSM_VALUE_TYPES.contains(&resolved_as) || names_a_resource(resolved_as)
        })
}

/// Whether `declared` is one of the AWS-specific parameter types, or a `List<…>` of one — "an
/// array of" values of that type, which is the second spelling the catalogue publishes each of
/// them in.
fn names_a_resource(declared: &str) -> bool {
    let element = declared
        .strip_prefix(LIST_TYPE_OPEN)
        .and_then(|inner| inner.strip_suffix(LIST_TYPE_CLOSE))
        .unwrap_or(declared);
    is_published(element)
}

/// How the service refuses a declaration naming a type it does not publish: fixed text, then
/// the type AS THE TEMPLATE DECLARED IT.
pub fn unrecognized(declared: &str) -> String {
    format!("Template format error: Unrecognized parameter type: {declared}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a declared `Type` is one of the published parameter types, over every form the
    /// catalogues publish and the near misses that are not one of them.
    ///
    /// Source: the `Parameters` section's own `Type` member, the "AWS-specific parameter types"
    /// list and the "SSM parameter types" list of the CloudFormation User Guide.
    #[test]
    fn only_a_published_parameter_type_is_recognised() {
        let rows: &[(&str, &str, bool)] = &[
            ("a literal string", "String", true),
            ("a number", "Number", true),
            ("an array of numbers", "List<Number>", true),
            ("a comma-delimited list", "CommaDelimitedList", true),
            ("an AWS-specific type", "AWS::EC2::VPC::Id", true),
            // An entry of the catalogue the issue's recordings do not cite.
            (
                "another AWS-specific type",
                "AWS::Route53::HostedZone::Id",
                true,
            ),
            (
                "an array of an AWS-specific type",
                "List<AWS::EC2::Subnet::Id>",
                true,
            ),
            ("a parameter store key", "AWS::SSM::Parameter::Name", true),
            (
                "a string read out of Parameter Store",
                "AWS::SSM::Parameter::Value<String>",
                true,
            ),
            (
                "an array of strings read out of Parameter Store",
                "AWS::SSM::Parameter::Value<List<String>>",
                true,
            ),
            (
                "a comma-delimited list read out of Parameter Store",
                "AWS::SSM::Parameter::Value<CommaDelimitedList>",
                true,
            ),
            (
                "an AWS-specific type read out of Parameter Store",
                "AWS::SSM::Parameter::Value<AWS::EC2::Image::Id>",
                true,
            ),
            (
                "an array of an AWS-specific type read out of Parameter Store",
                "AWS::SSM::Parameter::Value<List<AWS::EC2::Volume::Id>>",
                true,
            ),
            // The near misses: a published type spelled in another case, the array of strings
            // the published list spells `CommaDelimitedList`, a type of a service the
            // catalogue does not carry, and an empty declaration.
            ("a lower-case String", "string", false),
            ("an upper-case NUMBER", "NUMBER", false),
            ("an array of strings", "List<String>", false),
            ("an array of comma-delimited lists", "List<CommaDelimitedList>", false),
            ("an AWS-specific type that is not published", "AWS::S3::Bucket::Name", false),
            ("a misspelled AWS-specific type", "AWS::EC2::Vpc::Id", false),
            (
                "a type read out of Parameter Store the list does not carry",
                "AWS::SSM::Parameter::Value<Number>",
                false,
            ),
            ("no type at all", "", false),
        ];
        for (case, declared, expected) in rows {
            let recognised = recognised(declared);
            assert_eq!(
                recognised, *expected,
                "case {case:?}: expected {expected:?}, got {recognised:?}"
            );
        }
    }

    /// RULE: the refusal is fixed text followed by the type exactly as the template declared
    /// it, whatever that text is.
    #[test]
    fn the_refusal_names_the_type_as_declared() {
        for declared in ["string", "List<String>", "AWS::EC2::Vpc::Id"] {
            let message = unrecognized(declared);
            let expected = format!("Template format error: Unrecognized parameter type: {declared}");
            assert_eq!(
                message, expected,
                "case {declared:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
