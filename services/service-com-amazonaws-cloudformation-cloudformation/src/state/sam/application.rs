// SPDX-License-Identifier: CC0-1.0

//! What an `AWS::Serverless::Application` BECOMES: the NESTED STACK the transform expands one
//! declaration into.
//!
//! ## The rule this module implements
//!
//! A SAM declaration is shorthand for the resources the macro writes out, and CloudFormation
//! plans and deploys that OUTPUT. An application is "a nested application", and the thing that
//! deploys a template from inside another stack is an `AWS::CloudFormation::Stack`: so a
//! declaration whose `Location` ADDRESSES A TEMPLATE is rewritten into one such stack, whose
//! `TemplateURL` is that location and whose other members are what the declaration states about
//! the child — the `Parameters` passed down, the `NotificationArns` it publishes its events to,
//! its `Tags` and the `TimeoutInMinutes` its creation is given.
//!
//! The expansion is what makes the child REAL: the stack resource is provisioned by
//! CloudFormation's own nested-stack provider
//! ([`crate::state::provisioning::nested_stack`]), which creates a stack of its own from that
//! template and reports its stack id as the resource's `PhysicalResourceId`. A declaration left
//! unexpanded reports a leaf resource of a type nothing provisions: the parent reaches
//! `CREATE_COMPLETE` with none of the child's resources created and nothing to read the child's
//! outputs or resources back from.
//!
//! ## The logical id
//!
//! The stack keeps the declaration's OWN logical id — the stack is what the declaration stands
//! for — so every `Ref` and `Fn::GetAtt` the template writes against it reads the nested
//! stack's own return values, and nothing has to be re-pointed ([`super::rename_references`]).
//!
//! ## What is left as declared
//!
//! A `Location` naming the application in the AWS Serverless Application Repository
//! (`{ApplicationId, SemanticVersion}`) addresses no template: resolving the application's own
//! identity there is an outbound lookup this emulator does not make, so there is no
//! `TemplateURL` the expansion could state and the declaration is left exactly as the template
//! spells it rather than expanded into a stack addressing nothing. A declaration stating no
//! `Location` at all is left the same way, for the same reason. Every OTHER location is the
//! template reference the stack is given, the intrinsic ones included: what a `Fn::Sub` or a
//! `Ref` evaluates to is CloudFormation's to resolve on the stack resource, as it resolves any
//! other property, so such a location travels onto it rather than being judged here.

use super::*;

/// The resource type this module expands, spelled as the SAM resource reference spells it.
pub(super) const APPLICATION: &str = "AWS::Serverless::Application";

/// `AWS::Serverless::Application$Location`: "the location of the application" — either the
/// template the application is deployed from, or the Serverless-Application-Repository
/// application it is published as.
const LOCATION: &str = "Location";

/// The member a `Location` names a REPOSITORY application by ("the Amazon Resource Name (ARN)
/// of the application"), beside the version of it the location states. A location stating it is
/// the one form that addresses no template: it is the application's identity in the AWS
/// Serverless Application Repository, which a lookup there resolves to a template.
const APPLICATION_ID: &str = "ApplicationId";

/// `AWS::CloudFormation::Stack$TemplateURL`: "the URL of a template that specifies the stack
/// that you want to create as a resource", which is where the declaration's `Location` lands.
const TEMPLATE_URL: &str = "TemplateURL";

/// The members an `AWS::Serverless::Application` and the `AWS::CloudFormation::Stack` it
/// becomes spell the same way: the values the child's own parameters take, and how long the
/// creation of that child is waited for.
const STACK_PASSTHROUGH: &[&str] = &["Parameters", "TimeoutInMinutes"];

/// The topics the child publishes its stack events to, as the declaration spells the property
/// (`NotificationArns`) against the spelling the stack resource takes it under
/// (`NotificationARNs`).
const NOTIFICATION_ARNS: &str = "NotificationArns";
const STACK_NOTIFICATION_ARNS: &str = "NotificationARNs";

/// The property both sides carry the tag set under, which the declaration states as a map and
/// the stack resource takes as a list ([`super::tag_list`]).
const TAGS: &str = "Tags";

/// The nested stack one application declaration becomes, or `None` for a declaration whose
/// `Location` names no template to deploy it from — which is left as declared.
pub(super) fn expanded(declaration: &Value) -> Option<Value> {
    let stated = Value::Object(object(declaration.get("Properties")));
    // A property written as `null` states nothing, so it reads as a location the declaration
    // left out — the reading every other rule of this transform takes of a null property.
    let location = stated.get(LOCATION).filter(|stated| !stated.is_null())?;
    // The one location that addresses no template is the REPOSITORY one, which is recognised
    // by the member that names the application there rather than by being "not text": a
    // location stated as an intrinsic is a template reference the template itself computes, and
    // CloudFormation evaluates it on the stack resource exactly as it evaluates any other
    // property.
    if names_a_repository_application(location) || location.as_str() == Some("") {
        return None;
    }
    let mut stack = Map::new();
    stack.insert(TEMPLATE_URL.to_string(), location.clone());
    copy_through(&mut stack, &stated, STACK_PASSTHROUGH);
    if let Some(topics) = stated.get(NOTIFICATION_ARNS) {
        stack.insert(STACK_NOTIFICATION_ARNS.to_string(), topics.clone());
    }
    stack.insert(
        TAGS.to_string(),
        tag_list(stated.get(TAGS), Some(CREATED_BY_TAG)),
    );
    Some(carried_over(
        declaration,
        crate::state::STACK_RESOURCE_TYPE,
        stack,
    ))
}

/// Whether a `Location` addresses an application published in the AWS Serverless Application
/// Repository — the form stating the application's own identity there ([`APPLICATION_ID`]) —
/// rather than a template.
fn names_a_repository_application(location: &Value) -> bool {
    location
        .as_object()
        .is_some_and(|members| members.contains_key(APPLICATION_ID))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The nested stack a declaration becomes carries the declaration's location as its
    /// template reference and each member it states about the child, and a declaration naming
    /// no template is left for the caller to pass through.
    #[test]
    fn a_location_becomes_the_nested_stack_that_deploys_it() {
        let declared = json!({
            "Type": APPLICATION,
            "DependsOn": "Bucket",
            "Properties": {
                "Location": "https://assets.s3.us-east-1.amazonaws.com/child.json",
                "Parameters": { "Queue": { "Ref": "Jobs" } },
                "NotificationArns": ["arn:aws:sns:us-east-1:000000000000:events"],
                "Tags": { "team": "platform" },
                "TimeoutInMinutes": 7
            }
        });
        let expanded = expanded(&declared).expect("a text location expands");
        assert_eq!(
            expanded.get("Type").and_then(Value::as_str),
            Some(crate::state::STACK_RESOURCE_TYPE),
            "case {:?}: expected the nested stack type, got {expanded:?}",
            "an application whose location is a template"
        );
        assert_eq!(
            expanded.pointer("/Properties/TemplateURL"),
            declared.pointer("/Properties/Location"),
            "case {:?}: the template reference is the declaration's location, got {expanded:?}",
            "an application whose location is a template"
        );
        assert_eq!(
            expanded.pointer("/Properties/Parameters"),
            declared.pointer("/Properties/Parameters"),
            "case {:?}: the child's parameter values travel, got {expanded:?}",
            "an application whose location is a template"
        );
        assert_eq!(
            expanded.pointer("/Properties/NotificationARNs"),
            declared.pointer("/Properties/NotificationArns"),
            "case {:?}: the notification topics travel, got {expanded:?}",
            "an application whose location is a template"
        );
        assert_eq!(
            expanded.pointer("/Properties/TimeoutInMinutes"),
            declared.pointer("/Properties/TimeoutInMinutes"),
            "case {:?}: the creation timeout travels, got {expanded:?}",
            "an application whose location is a template"
        );
        assert_eq!(
            expanded.pointer("/Properties/Tags"),
            Some(&json!([
                { "Key": "team", "Value": "platform" },
                { "Key": CREATED_BY_TAG.0, "Value": CREATED_BY_TAG.1 }
            ])),
            "case {:?}: the declared tags and the transform's own travel, got {expanded:?}",
            "an application whose location is a template"
        );
        assert_eq!(
            expanded.get("DependsOn"),
            declared.get("DependsOn"),
            "case {:?}: the resource attributes are carried over, got {expanded:?}",
            "an application whose location is a template"
        );
    }

    /// A `Location` that names no template is no nested stack this expansion can write.
    #[test]
    fn a_location_that_names_no_template_expands_to_nothing() {
        let rows: &[(&str, Value)] = &[
            (
                "an application published in the Serverless Application Repository",
                json!({ "ApplicationId": "arn:aws:serverlessrepo:us-east-1:000000000000:applications/thing", "SemanticVersion": "1.0.0" }),
            ),
            (
                "a repository application stated without a version",
                json!({ "ApplicationId": "arn:aws:serverlessrepo:eu-west-1:000000000000:applications/other" }),
            ),
            ("a location stated as nothing at all", Value::Null),
            ("an empty location", json!("")),
        ];
        for (case, location) in rows {
            let declared = json!({
                "Type": APPLICATION,
                "Properties": { "Location": location }
            });
            assert!(
                expanded(&declared).is_none(),
                "case {case:?}: expected no expansion, got {:?}",
                expanded(&declared)
            );
        }
        assert!(
            expanded(&json!({ "Type": APPLICATION })).is_none(),
            "case {:?}: expected no expansion, got {:?}",
            "a declaration stating no properties",
            expanded(&json!({ "Type": APPLICATION }))
        );
    }

    /// A location the TEMPLATE computes is still a template reference: it travels onto the stack
    /// resource, where CloudFormation evaluates it as it evaluates any other property.
    #[test]
    fn an_intrinsic_location_is_the_stacks_template_reference() {
        let rows: &[(&str, Value)] = &[
            (
                "a location composed with Fn::Sub",
                json!({ "Fn::Sub": "https://${Assets}.s3.amazonaws.com/child.json" }),
            ),
            (
                "a location taken from a parameter",
                json!({ "Ref": "ChildTemplate" }),
            ),
            (
                "a location read off another resource",
                json!({ "Fn::GetAtt": ["Assets", "WebsiteURL"] }),
            ),
        ];
        for (case, location) in rows {
            let declared = json!({
                "Type": APPLICATION,
                "Properties": { "Location": location }
            });
            let expanded =
                expanded(&declared).unwrap_or_else(|| panic!("case {case:?}: expected a stack"));
            assert_eq!(
                expanded.get("Type").and_then(Value::as_str),
                Some(crate::state::STACK_RESOURCE_TYPE),
                "case {case:?}: expected the nested stack type, got {expanded:?}"
            );
            assert_eq!(
                expanded.pointer("/Properties/TemplateURL"),
                Some(location),
                "case {case:?}: the template reference is the declaration's location verbatim, \
                 got {expanded:?}"
            );
        }
    }
}
