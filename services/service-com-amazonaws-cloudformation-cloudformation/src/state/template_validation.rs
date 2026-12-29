// SPDX-License-Identifier: CC0-1.0

//! What a SUBMITTED template is held to BEFORE the operation it was submitted to acts on
//! it: the template-validation rules CloudFormation applies synchronously, and the
//! `ValidationError` each one answers.
//!
//! CloudFormation "validates the template" as part of accepting a stack operation, and a
//! template whose own declarations cannot be resolved is one it never deploys: the call is
//! refused with HTTP 400 and NOTHING is written, rather than accepted with a stack id and
//! then deployed into a stack whose resources carry nulls. [`refusal`] is that whole pass,
//! in ONE place, so every operation that TAKES a body holds it to the same rules and words
//! the refusal the same way: the three that submit one for deployment — `CreateStack`,
//! `UpdateStack`, `CreateChangeSet` — and `ValidateTemplate`, whose whole answer IS a
//! verdict on the body, over the values the template's own `Default`s put in force.
//! `ValidateTemplate` reads that pass through [`validation_refusal`]: its verdict is on what
//! the DOCUMENT decides, so the one rule it is not held to is the one that evaluates what an
//! intrinsic resolves to.
//!
//! Every rule here is decided from the template DOCUMENT alone, which is what makes it a
//! rule about the request rather than about the deployment:
//!
//! * a body the reader will not read at all is a template-FORM error
//!   ([`super::template::not_well_formed`]), and so is one it DOES read that states no
//!   mapping of template sections — a sequence or a scalar at the top level, or a section
//!   stated as something other than the mapping that section is
//!   ([`super::template::section_map`]);
//! * the `Parameters` section's own declarations are held to the template format: a name that
//!   is not alphanumeric, a `Type` the service does not publish, and a constraint or a `Default`
//!   stated as something that member is not, are all refused from the document alone;
//! * so is every other member whose own form the format fixes: a `DependsOn` stated as neither
//!   a name nor a list of names, a `Condition` naming the condition a declaration is
//!   governed by with anything but that condition's name, and a `Conditions` entry stated as
//!   anything but a boolean operation ([`condition_expression_refusal`]) — while a condition
//!   built from `Fn::If`, which is a selection rather than a verdict, is refused as one the
//!   block cannot preprocess ([`fn_if_in_conditions_refusal`]);
//! * the `AWS::LanguageExtensions` directives are functions only that transform defines, so
//!   a template using one without declaring it is refused — and `Fn::ForEach` is refused in
//!   a section the transform does not define it for;
//! * an intrinsic function whose arguments are not the ones it takes is refused for its own
//!   arity, as is a condition's boolean operator;
//! * a `Ref` naming something the template does not declare, and a `Condition` naming a
//!   condition it does not declare, are unresolved DEPENDENCIES: the section they appear in
//!   is named, because that is where the author has to look — while an `Fn::If` SELECTING on
//!   a condition the template does not declare is reported for the function instance that
//!   made the selection ([`unresolved_condition_in_fn_if`]), and an `Fn::GetAtt` reading
//!   an attribute off a resource the template does not declare is reported for the FUNCTION
//!   instance that read it, as is an `Fn::Sub` whose dotted `${Name.Attribute}` reference
//!   names no resource attribute at all ([`substitution_attribute_refusal`], which the
//!   operations that only SUMMARISE a template are held to as well) — and an `Fn::Sub`
//!   variable whose name carries a character a variable name may not is refused for that
//!   spelling before what it refers to is asked about
//!   ([`substitution_variable_refusal`]);
//! * a `DependsOn` naming a logical id the `Resources` section does not declare is an
//!   unresolved dependency too — the creation order it asks for cannot be resolved, and that
//!   is decided from the document before anything is provisioned;
//! * a condition is decided BEFORE any resource of the template exists, so the `Conditions`
//!   block may read nothing of the deployment: a condition reading a declared resource is
//!   refused for the logical ids it read ([`conditions_resource_refusal`]), one naming a
//!   condition the template does not declare is that block's own unresolved dependency, and a
//!   chain of conditions that comes back to a condition still being resolved is refused for
//!   the edge that closed it ([`condition_cycle_refusal`]);
//! * an `Fn::FindInMap` whose keys the `Mappings` section does not carry resolves to
//!   nothing — unless the lookup names a `DefaultValue` to fall back to — and one naming a
//!   map that section does not declare at all is reported for the missing map; this is the
//!   one rule decided by EVALUATING the lookup, so only a body submitted for deployment is
//!   held to it;
//! * an `Fn::Select` whose index is past the end of the list it selects from selects nothing,
//!   and is refused for that index — decided by EVALUATING the selection, like the lookup
//!   above, so again only a body submitted for deployment is held to it;
//! * an output IS the value it publishes, so one declaring no `Value`, and one whose `Value`
//!   is stated as something no string can be read from (a list, or a function whose value is
//!   a list), is refused; an `Export` stating no `Name` is refused for the output that
//!   declared it, as is one whose name is spelled with anything but the alphabet an export
//!   name is spelled from ([`export_name_characters_refusal`]) or is longer than an export
//!   name may be ([`export_name_length_refusal`]);
//! * an output's `Export.Name` is fixed from the template and the values in force, so one
//!   computed from a resource, from a value another stack exports or from the Region's
//!   Availability Zones is refused, naming the output that declared it — and the NAME an
//!   `Fn::ImportValue` imports by may read none of those three either
//!   ([`import_value_refusal`]); a section publishing one export name twice is refused for
//!   that name, which only a body submitted for DEPLOYMENT is held to
//!   ([`duplicate_export_name_refusal`]);
//! * and a dependency CYCLE among the declared resources is refused, since no creation
//!   order satisfies it;
//! * a declaration the deployment KEEPS that depends on a resource the template's own
//!   conditions leave out depends on nothing, which only a body submitted for DEPLOYMENT is
//!   held to ([`excluded_dependency_refusal`]).
//!
//! The semantic rules are applied to the template's PROCESSED stage — the document
//! CloudFormation really deploys — so a resource a transform's expansion contributes is
//! held to them, and a loop's own identifier is not read as an undeclared name. A template
//! whose processed stage this service cannot compute is left to the stack's own failure
//! ([`super::template::process`]), which is the one thing this pass has nothing to say
//! about.
//!
//! The `Rules` section is NOT part of this pass: a rule's assertion is checked against the
//! parameter values a deployment runs with, and a failing one fails that deployment rather
//! than the request that submitted it — [`rules_failure`].

use ::std::collections::{BTreeMap, BTreeSet};

use ::serde_json::Value;

use super::template::{self, Template};

/// The pseudo parameters a template may read without declaring them: "CloudFormation
/// provides pseudo parameters ... you don't declare them in your template".
const PSEUDO_PARAMETERS: [&str; 8] = [
    "AWS::AccountId",
    "AWS::NoValue",
    "AWS::NotificationARNs",
    "AWS::Partition",
    "AWS::Region",
    "AWS::StackId",
    "AWS::StackName",
    "AWS::URLSuffix",
];

/// The template sections the `Fn::ForEach` directive may appear in, as the
/// language-extensions transform defines it ("you can use the Fn::ForEach intrinsic
/// function in the Conditions, Resources and Outputs sections").
const FOR_EACH_SECTIONS: [&str; 3] = ["Conditions", "Outputs", "Resources"];

/// The `Resources` section, named in the refusal of an unresolved dependency inside it.
const RESOURCES: &str = "Resources";

/// The `Outputs` section, likewise.
const OUTPUTS: &str = "Outputs";

/// The `Conditions` section, likewise.
const CONDITIONS: &str = "Conditions";

/// `Some(message)` for a submitted template body CloudFormation refuses outright, worded
/// as the service words it; `None` for one it accepts.
///
/// `processed` is the stage the submitting operation computed for `body`
/// ([`super::template::process_with_parameters`]), so the semantic rules are applied to the
/// document that really deploys without expanding the template twice. `supplied` carries the
/// parameter values the request passed and `region` the Region it was signed for: a lookup
/// or a key an expression decides is resolved against them, exactly as the deployment would
/// resolve it.
pub fn refusal(
    body: &str,
    processed: &template::Processed,
    supplied: &BTreeMap<String, String>,
    region: &str,
) -> Option<String> {
    pass(body, processed, supplied, region, Pass::Submitted)
}

/// Which pass over a body this is: what the operation reading it DOES with the template is
/// what decides which rules the body is held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pass {
    /// A body submitted for DEPLOYMENT (`CreateStack`, `UpdateStack`, `CreateChangeSet`):
    /// every rule here, since the values the deployment would run with are the ones in force.
    Submitted,
    /// A body submitted only to be VALIDATED (`ValidateTemplate`): the rules the DOCUMENT
    /// decides on its own. What a `Mappings` lookup resolves to is not among them — "validates
    /// a specified template" is a verdict on the template's form and its own declarations, and
    /// CloudFormation does not evaluate the template's intrinsics to give it, so a lookup this
    /// body makes — and the element a selection of its reads — is left to the operation that
    /// deploys it.
    Validated,
}

/// [`refusal`] for a body submitted to be VALIDATED rather than deployed: every rule the
/// DOCUMENT decides on its own, and none that evaluates what an intrinsic resolves to.
pub fn validation_refusal(
    body: &str,
    processed: &template::Processed,
    supplied: &BTreeMap<String, String>,
    region: &str,
) -> Option<String> {
    pass(body, processed, supplied, region, Pass::Validated)
}

/// The whole pass, which [`refusal`] and [`validation_refusal`] are the two readings of: one
/// list of rules in one order, so the two cannot drift apart about anything they share.
fn pass(
    body: &str,
    processed: &template::Processed,
    supplied: &BTreeMap<String, String>,
    region: &str,
    reading: Pass,
) -> Option<String> {
    // A body that is no template DOCUMENT at all is refused for its FORM, in the one place
    // that verdict lives: "CloudFormation first checks if the template is valid JSON ... if
    // both these checks fail, CloudFormation returns a template validation error", and a body
    // it DOES read but that states no mapping of template sections has a structure the format
    // does not have ([`template::section_map`]).
    let document = match template::section_map(body) {
        Ok(document) => document,
        Err(message) => return Some(message),
    };
    // A parameter is named by its own section key, and the names a parameter may be given
    // are the alphanumeric ones — which is also what a template using a DIRECTIVE as a
    // parameter name runs into.
    if let Some(message) = parameter_name_refusal(&document) {
        return Some(message);
    }
    // ...and the `Type` it is declared with is one of the published parameter types: a
    // declaration naming any other type declares no parameter at all, which is a question
    // about the DOCUMENT and so is answered before any value of it is judged
    // ([`super::parameter_constraints::declared_types`]).
    if let Some(message) = parameter_type_refusal(body) {
        return Some(message);
    }
    // ...and the constraint members it states are spelled as that member is: `AllowedValues`
    // "an array containing the list of values allowed for the parameter", so a declaration
    // stating it as anything else states no allowed values at all.
    if let Some(message) = allowed_values_refusal(&document) {
        return Some(message);
    }
    // ...and so is the `Default` it states: a parameter's value is text, so a default stated as
    // a list or a mapping states no value of that parameter ([`default_value_refusal`]).
    if let Some(message) = default_value_refusal(&document) {
        return Some(message);
    }
    // Every value IN FORCE is held to its own declaration: the `Parameters` section is the
    // template's input contract, so a value outside what the declaration admits — one the
    // request supplied, or the declaration's own `Default` where it supplied none, since both
    // are values of that parameter — is refused before anything is provisioned
    // ([`super::parameter_constraints`], the ONE place that rule lives).
    if let Some(message) = super::parameter_constraints::refusal(body, supplied) {
        return Some(message);
    }
    // The directives are read from the SUBMITTED document: whether a template uses one is a
    // question about what the author wrote, not about what the expansion left behind.
    let declares_extensions = template::body_declared_transforms(body)
        .iter()
        .any(|name| name == template::LANGUAGE_EXTENSIONS);
    if let Some(message) = directive_refusal(&document, declares_extensions) {
        return Some(message);
    }
    // The rules below are about the document CloudFormation DEPLOYS. A template with no
    // processed stage has nothing for them to read, and the operation that submitted it
    // fails the stack with the transform's own reason instead.
    let deployed = processed.body(body)?;
    // A body past a documented per-template quota is refused by that rule, which the
    // submitting operation applies on its own; nothing here reports part of such a template.
    let template = template::parse(deployed)?;
    // The deployed document itself, read ONCE for the rules below that are about a member's own
    // FORM rather than about a parsed declaration — the form is what the parsed template cannot
    // tell from a member that states nothing at all. A processed stage this reader will not read
    // is left to the stack's own failure, exactly as a missing one is.
    let deployed_document = template::section_map(deployed).ok()?;
    // A section whose own STRUCTURE the template format fixes is held to it: a `Description`
    // past its documented maximum, and a `Mappings` member that is no map. Both are
    // template-FORMAT errors decided from the document alone, which is why this pass and the
    // operations that only report on a body give the same verdict
    // ([`super::template::format_refusal`]).
    if let Some(message) = template::format_refusal(deployed, &template) {
        return Some(message);
    }
    // ...and so is a resource attribute whose own spelling the format fixes: "DependsOn:
    // String | List of String", so an attribute stated as neither states no creation order
    // ([`depends_on_form_refusal`]).
    if let Some(message) = depends_on_form_refusal(&template) {
        return Some(message);
    }
    // ...as is the `Condition` member a declaration names the condition it is governed by
    // with, and the one a condition names another condition with
    // ([`condition_member_refusal`]).
    if let Some(message) = condition_member_refusal(&deployed_document, &template) {
        return Some(message);
    }
    // ...and the `Conditions` entry itself is a BOOLEAN operation: a condition is what a
    // declaration is gated on, so an entry stated as a value rather than as a verdict declares
    // no condition at all ([`condition_expression_refusal`]). An `Fn::If` is weighed first: it
    // is a condition FUNCTION, so the entry is well formed, and what the block cannot do with
    // it is preprocess it ([`fn_if_in_conditions_refusal`]).
    if let Some(message) = fn_if_in_conditions_refusal(&template) {
        return Some(message);
    }
    if let Some(message) = condition_expression_refusal(&template) {
        return Some(message);
    }
    // An output IS the value it publishes, so a declaration stating none declares no output
    // ([`output_value_required_refusal`])...
    if let Some(message) = output_value_required_refusal(&deployed_document) {
        return Some(message);
    }
    // ...and that value is the TEXT the operation that reports it returns, so one stated as
    // something no string can be read from states no value of that output
    // ([`output_value_refusal`]).
    if let Some(message) = output_value_refusal(&template) {
        return Some(message);
    }
    // ...and an export states the NAME other stacks import by, so one stating none is refused
    // for the output that declared it ([`export_name_required_refusal`]).
    if let Some(message) = export_name_required_refusal(deployed, &deployed_document) {
        return Some(message);
    }
    // ...and that name is spelled from the alphabet an export name is spelled from
    // ([`export_name_characters_refusal`]).
    if let Some(message) = export_name_characters_refusal(deployed, &template) {
        return Some(message);
    }
    // ...and it is no longer than an export name may be
    // ([`export_name_length_refusal`]).
    if let Some(message) = export_name_length_refusal(deployed, &template) {
        return Some(message);
    }
    // An export name is the handle OTHER stacks import by, so what it may be computed from is
    // fixed: an output whose `Export.Name` reads a resource, a value another stack exports or
    // the Region's Availability Zones is refused for that name ([`export_name_refusal`]).
    if let Some(message) = export_name_refusal(deployed, &template) {
        return Some(message);
    }
    // ...and that handle is ONE handle: a section publishing the same export name twice
    // publishes no determinate value under it ([`duplicate_export_name_refusal`]). A rule
    // about what the DEPLOYMENT would publish, so only the pass over a body submitted for
    // deployment makes it — "validates a specified template" is a verdict on the document's
    // own declarations, and what each of them would export is not one of them.
    if reading == Pass::Submitted {
        if let Some(message) = duplicate_export_name_refusal(deployed, &template) {
            return Some(message);
        }
    }
    // ...and the NAME an `Fn::ImportValue` imports by is resolved before anything of this stack
    // exists, so it may read none of the same things ([`import_value_refusal`]).
    if let Some(message) = import_value_refusal(&template) {
        return Some(message);
    }
    if let Some(message) = arity_refusal(&template) {
        return Some(message);
    }
    // A substitution's VARIABLES are held to the characters a variable name may carry before
    // what any of them refers to is asked about ([`substitution_variable_refusal`]).
    if let Some(message) = substitution_variable_refusal(&template) {
        return Some(message);
    }
    if let Some(message) = unresolved_refusal(&template) {
        return Some(message);
    }
    // A condition is decided BEFORE any resource of the template exists, so the `Conditions`
    // block may read nothing of the deployment: a condition reading a declared resource is
    // refused for the ids it read ([`conditions_resource_refusal`]).
    if let Some(message) = conditions_resource_refusal(&template) {
        return Some(message);
    }
    // ...and a condition is evaluated by evaluating the conditions it names, so a chain that
    // comes back to one still being evaluated has no value at all
    // ([`condition_cycle_refusal`]).
    if let Some(message) = condition_cycle_refusal(deployed, &template) {
        return Some(message);
    }
    // What a `Mappings` lookup resolves to is EVALUATED work: the values the deployment would
    // run with decide it, so only the pass over a body submitted FOR DEPLOYMENT makes it.
    if reading == Pass::Submitted {
        // What an expression inside a lookup resolves to: the parameters in force — the values
        // the request passed, over the template's own declared defaults — and the pseudo
        // parameters whose value this request fixes.
        let mut values = template.parameter_defaults();
        for (key, value) in supplied {
            values.insert(key.clone(), value.clone());
        }
        let resolved = Resolution {
            parameters: &values,
            region,
        };
        if let Some(message) = mapping_refusal(&template, &resolved) {
            return Some(message);
        }
        // ...and so is the element an `Fn::Select` reads: which element stands at the index it
        // names is decided by the list that selection really has, over the values this request
        // puts in force ([`selection_refusal`]).
        if let Some(message) = selection_refusal(&template, &resolved) {
            return Some(message);
        }
        // ...and so is which declarations the template's own conditions leave OUT: a
        // declaration the deployment keeps that depends on an excluded resource depends on
        // nothing at all ([`excluded_dependency_refusal`]).
        if let Some(message) = excluded_dependency_refusal(&template, &resolved) {
            return Some(message);
        }
    }
    cycle_refusal(&template)
}

/// `Some(message)` for a `Parameters` section whose key is not a name a parameter may be
/// given: "the parameter's logical name" is alphanumeric, so anything else — a
/// language-extensions directive among them — is no parameter declaration at all.
fn parameter_name_refusal(document: &Value) -> Option<String> {
    let parameters = document.get("Parameters")?.as_object()?;
    let name = parameters
        .keys()
        .find(|name| !name.chars().all(|character| character.is_ascii_alphanumeric()))?;
    Some(format!(
        "Template format error: Parameter name {name} is non alphanumeric."
    ))
}

/// `Some(message)` for a `Parameters` entry declaring a `Type` the service does not publish,
/// naming that type as the template spelled it; `None` where every declaration names a
/// published one ([`super::parameter_constraints::declared_types`] owns which those are).
///
/// The declarations are read in the order the BODY states them, so the one reported is the
/// first the author wrote; a declaration stating no `Type` at all states no unrecognised one
/// either, and a body this reader will not read is a template-FORM question answered elsewhere.
fn parameter_type_refusal(body: &str) -> Option<String> {
    let declared = template::parse(body)?;
    let declared_order = super::declaration_order::as_declared(
        body,
        super::declaration_order::PARAMETERS,
        &declared.parameters,
        |parameter| parameter.key.as_str(),
    );
    declared_order.iter().find_map(|parameter| {
        let declared_type = parameter.declared_type.as_deref()?;
        (!super::parameter_constraints::declared_types::recognised(declared_type))
            .then(|| super::parameter_constraints::declared_types::unrecognized(declared_type))
    })
}

/// `Some(message)` for a `Parameters` entry stating an `AllowedValues` that is not a list:
/// "AllowedValues: an array containing the list of values allowed for the parameter", so a
/// declaration stating it as a scalar or a mapping states no allowed values at all, which the
/// template format refuses in words of its own — fixed text, naming the member rather than the
/// declaration, exactly as the service words it.
///
/// A member stated EMPTY (a YAML key with nothing under it) states no constraint rather than a
/// wrong one, as an empty section does ([`template::section_map`]).
fn allowed_values_refusal(document: &Value) -> Option<String> {
    let parameters = document.get(PARAMETERS)?.as_object()?;
    parameters
        .values()
        .any(|declaration| {
            declaration
                .get(ALLOWED_VALUES)
                .is_some_and(|stated| !stated.is_array() && !stated.is_null())
        })
        .then(|| ALLOWED_VALUES_NOT_A_LIST.to_string())
}

/// The `Parameters` section, whose entries are the template's parameter declarations.
const PARAMETERS: &str = "Parameters";

/// The member of a parameter declaration that states "an array containing the list of values
/// allowed for the parameter".
const ALLOWED_VALUES: &str = "AllowedValues";

/// How the service refuses a declaration stating that member as something other than an array.
/// FIXED text: nothing of the template reaches it.
const ALLOWED_VALUES_NOT_A_LIST: &str =
    "Template format error: Every AllowedValues member must be a list.";

/// `Some(message)` for a `Parameters` entry whose `Default` is stated as something no value of
/// a parameter can be read from: a parameter's value is TEXT — "Default: a value of the
/// appropriate type for the template to use if no value is specified", and every type a
/// parameter is declared with states its value as a string — so a `Default` stated as a list or
/// a mapping (an intrinsic function among them, the `Parameters` section being read before
/// anything is resolved) states no default at all, while a scalar states the text it spells.
///
/// A member stated EMPTY states no default rather than a malformed one, as an empty section
/// does ([`template::section_map`]).
fn default_value_refusal(document: &Value) -> Option<String> {
    let parameters = document.get(PARAMETERS)?.as_object()?;
    parameters
        .values()
        .any(|declaration| {
            declaration
                .get(DEFAULT)
                .is_some_and(|stated| stated.is_array() || stated.is_object())
        })
        .then(|| DEFAULT_NOT_A_STRING.to_string())
}

/// The member of a parameter declaration that states the value in force where the request
/// supplies none.
const DEFAULT: &str = "Default";

/// How the service refuses a declaration stating that member as something no string reads from.
/// FIXED text: nothing of the template reaches it.
const DEFAULT_NOT_A_STRING: &str =
    "Template format error: Every Default member must be a string.";

/// What an expression inside a template resolves against where the REQUEST decides it.
struct Resolution<'a> {
    /// The parameter values in force: what the request passed, over the declared defaults.
    parameters: &'a BTreeMap<String, String>,
    /// The Region the request was signed for, which is what `AWS::Region` stands for.
    region: &'a str,
}

impl Resolution<'_> {
    /// What `{"Ref": "<name>"}` stands for, or `None` for a name whose value this request
    /// does not fix — which leaves the expression one this pass has nothing to say about.
    fn value_of(&self, name: &str) -> Option<String> {
        match name {
            "AWS::Region" => Some(self.region.to_string()),
            "AWS::Partition" => Some(template::PARTITION.to_string()),
            "AWS::AccountId" => Some(::emulator_server::emulator_account_id().to_string()),
            name => self.parameters.get(name).cloned(),
        }
    }
}

// ---------------------------------------------------------------------------
// The language-extensions directives: which template may use them, and where
// ---------------------------------------------------------------------------

/// `Some(message)` when the submitted document uses a function the
/// `AWS::LanguageExtensions` transform defines without declaring that transform, or uses
/// `Fn::ForEach` in a section the transform does not define it for.
fn directive_refusal(document: &Value, declares_extensions: bool) -> Option<String> {
    let sections = document.as_object()?;
    // The DYNAMIC `Fn::GetAtt` first, wherever it is: a template that names a resource with
    // an expression is refused for the arguments that function takes, which is the verdict
    // whatever else the template also uses.
    if !declares_extensions
        && sections
            .values()
            .any(|node| holds_dynamic_get_att(node, 0))
    {
        return Some(GET_ATT_PARAMETERS.to_string());
    }
    sections
        .values()
        .find_map(|node| directives_in(node, declares_extensions, 0))
}

/// Whether a subtree names a resource's attribute with an expression rather than with the
/// resource's own logical name.
fn holds_dynamic_get_att(node: &Value, depth: usize) -> bool {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return false;
    }
    match node {
        Value::Array(items) => items
            .iter()
            .any(|item| holds_dynamic_get_att(item, depth + 1)),
        Value::Object(members) => members.iter().any(|(key, member)| {
            (key == template::FN_GET_ATT && is_dynamic_get_att(member))
                || holds_dynamic_get_att(member, depth + 1)
        }),
        _ => false,
    }
}

/// [`directive_refusal`] over one section's subtree.
fn directives_in(node: &Value, declares_extensions: bool, depth: usize) -> Option<String> {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return None;
    }
    match node {
        Value::Array(items) => items
            .iter()
            .find_map(|item| directives_in(item, declares_extensions, depth + 1)),
        Value::Object(members) => {
            for (key, member) in members {
                if !declares_extensions
                    && (key.starts_with(template::FOR_EACH_PREFIX)
                        || key == template::FN_LENGTH
                        || key == template::FN_TO_JSON_STRING)
                {
                    return Some(unsupported_function(key));
                }
                if let Some(message) = directives_in(member, declares_extensions, depth + 1) {
                    return Some(message);
                }
            }
            None
        }
        _ => None,
    }
}

/// Whether an `Fn::GetAtt` argument names its resource with an expression rather than with
/// the logical name itself.
fn is_dynamic_get_att(argument: &Value) -> bool {
    match argument {
        Value::Array(parts) => parts.first().is_some_and(|first| !first.is_string()),
        Value::String(_) => false,
        // Neither documented form, which the arity rule reports.
        _ => false,
    }
}

/// How `Fn::ForEach` in a section the declared transform does not define it for FAILS the
/// deployment: the request is accepted — the template is well-formed and the loop IS one of
/// that transform's functions — and the transform then cannot apply it where it stands,
/// which is the one thing a transform's failure says.
fn for_each_not_supported() -> String {
    format!(
        "Transform {} failed with: Error parsing the template.",
        template::LANGUAGE_EXTENSIONS
    )
}

/// How an `Fn::GetAtt` that does not name a resource and an attribute is refused.
const GET_ATT_PARAMETERS: &str = "Template error: every Fn::GetAtt object requires two \
                                  non-empty parameters, the resource name and the resource \
                                  attribute";

// ---------------------------------------------------------------------------
// Arity: the arguments each intrinsic function takes
// ---------------------------------------------------------------------------

/// `Some(message)` for an intrinsic function the deployed document spells with arguments
/// that are not the ones it takes.
fn arity_refusal(template: &Template) -> Option<String> {
    sections(template).find_map(|(_, node)| arity_in(&node, 0))
}

/// [`arity_refusal`] over one node.
fn arity_in(node: &Value, depth: usize) -> Option<String> {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return None;
    }
    match node {
        Value::Array(items) => items.iter().find_map(|item| arity_in(item, depth + 1)),
        Value::Object(members) => {
            // An intrinsic function is a single-member object whose name is the function's,
            // and the functions a template may use are the documented ones: anything else
            // under an `Fn::` name is no function CloudFormation resolves.
            if members.len() == 1 {
                if let Some(name) = members.keys().next() {
                    if name.starts_with(FUNCTION_PREFIX) && !is_documented_function(name) {
                        return Some(unsupported_function(name));
                    }
                }
            }
            for (key, member) in members {
                let arity = match key.as_str() {
                    // "[MapName, TopLevelKey, SecondLevelKey]", plus the optional fourth
                    // argument that carries the lookup's `DefaultValue`.
                    template::FN_FIND_IN_MAP => {
                        let length = member.as_array().map_or(0, Vec::len);
                        (!(3..=4).contains(&length)).then(|| FIND_IN_MAP_PARAMETERS.to_string())
                    }
                    // "[logicalNameOfResource, attributeName]", or the short form's one
                    // dotted string.
                    template::FN_GET_ATT => {
                        let documented = match member {
                            Value::Array(parts) => parts.len() >= 2,
                            Value::String(dotted) => dotted.contains('.'),
                            _ => false,
                        };
                        (!documented).then(|| GET_ATT_PARAMETERS.to_string())
                    }
                    // "[condition_name, value_if_true, value_if_false]".
                    template::FN_IF => {
                        let length = member.as_array().map_or(0, Vec::len);
                        (length != IF_ELEMENTS)
                            .then(|| list_argument(template::FN_IF, IF_ELEMENTS_TAKEN))
                    }
                    // "Fn::Split: [ delimiter, source string ]": the two parameters, the
                    // second of which is a string or a function returning one.
                    FN_SPLIT => (!well_spelled_split(member)).then(|| SPLIT_PARAMETERS.to_string()),
                    // "Fn::Select: [index, listOfObjects]": the two elements a selection
                    // reads, the index and the list it reads from.
                    FN_SELECT => (member.as_array().map_or(0, Vec::len) != SELECT_ELEMENTS)
                        .then(|| list_argument(FN_SELECT, SELECT_ELEMENTS_TAKEN)),
                    // "Fn::Cidr: [ipBlock, count, cidrBits]": the block, the count and the
                    // size of each subnet, each stated as the type the refusal names for it.
                    FN_CIDR => (!well_spelled_cidr(member)).then(|| CIDR_PARAMETERS.to_string()),
                    // The value functions whose one argument is a STRING: "Fn::Base64:
                    // valueToEncode", "Fn::GetAZs: region" and "Fn::ImportValue:
                    // sharedValueToImport" — a value that is no string, and no function that
                    // returns one, is nothing any of them can read.
                    FN_BASE64 | template::FN_GET_AZS | template::FN_IMPORT_VALUE => {
                        (!string_typed(member)).then(|| string_typed_value(key))
                    }
                    // "Fn::Join: [ delimiter, [ comma-delimited list of values ] ]": the two
                    // parameters, the second of which is a list or a function returning one.
                    FN_JOIN => (!well_spelled_join(member)).then(|| JOIN_PARAMETERS.to_string()),
                    // "Fn::Length returns the number of elements within an array or an
                    // intrinsic function that returns an array": an argument that is
                    // neither can be no list at all.
                    template::FN_LENGTH => (!countable(member)).then(|| LENGTH_PARAMETERS.to_string()),
                    _ => boolean_arity(key, member),
                };
                if let Some(message) = arity {
                    return Some(message);
                }
                if let Some(message) = arity_in(member, depth + 1) {
                    return Some(message);
                }
            }
            None
        }
        _ => None,
    }
}

/// `Some(message)` when a boolean operator is spelled with a number of conditions it does
/// not take, and `None` for anything that is not one.
fn boolean_arity(name: &str, argument: &Value) -> Option<String> {
    let length = argument.as_array().map_or(0, Vec::len);
    match name {
        // "Fn::Equals: [value_1, value_2]" — two VALUES, which the refusal names as the
        // string parameters they are.
        "Fn::Equals" => {
            (length != EQUALS_OPERANDS).then(|| condition_parameters(name, EQUALS_OPERANDS, STRING_OPERAND))
        }
        // "Fn::Not: [condition]" — one BOOLEAN operand, refused in words of its own, as the
        // service words this one.
        "Fn::Not" => (length != NOT_OPERANDS).then(|| list_argument(name, NOT_ELEMENTS_TAKEN)),
        // "You can use ... a minimum of 2 conditions and a maximum of 10 conditions."
        "Fn::And" | "Fn::Or" => (!(usize::from(MIN_BOOLEAN_CONDITIONS)
            ..=usize::from(MAX_BOOLEAN_CONDITIONS))
            .contains(&length))
        .then(|| boolean_parameters(name, MIN_BOOLEAN_CONDITIONS, MAX_BOOLEAN_CONDITIONS)),
        _ => None,
    }
}

/// The operands one `Fn::Equals` takes: "Fn::Equals: [value_1, value_2]".
const EQUALS_OPERANDS: usize = 2;

/// The operands one `Fn::Not` takes: "Fn::Not: [condition]".
const NOT_OPERANDS: usize = 1;

/// The list an `Fn::Not` takes, as its refusal states it.
const NOT_ELEMENTS_TAKEN: &str = "one element";

/// The elements one `Fn::If` takes: "[condition_name, value_if_true, value_if_false]".
const IF_ELEMENTS: usize = 3;

/// The list an `Fn::If` takes, as its refusal states it.
const IF_ELEMENTS_TAKEN: &str = "three elements";

/// How an intrinsic whose argument is a LIST of a fixed number of elements is refused when it
/// is spelled with anything else: FIXED text naming the function and the list it takes, worded
/// as the service words this family — it names the function itself rather than "every … object",
/// and it ends no sentence.
fn list_argument(name: &str, elements: &str) -> String {
    format!("Template error: {name} requires a list argument with {elements}")
}

/// What the refusal calls the operands of a function comparing VALUES.
const STRING_OPERAND: &str = "string";

/// What the refusal calls the operands of a function combining CONDITIONS.
const BOOLEAN_OPERAND: &str = "boolean";

/// How a condition function spelled with a number of operands it does not take is refused:
/// FIXED text naming the function, the number of operands it takes and what those operands
/// are, worded as the service words it — "requires a list of N <kind> parameters.", with the
/// noun in the number the count puts it in and the terminating period.
fn condition_parameters(name: &str, takes: usize, operand: &str) -> String {
    let plural = if takes == 1 { "" } else { "s" };
    format!(
        "Template error: every {name} object requires a list of {takes} {operand} \
         parameter{plural}."
    )
}

/// The fewest conditions one `Fn::And` or `Fn::Or` takes: "a minimum of 2 conditions".
const MIN_BOOLEAN_CONDITIONS: u8 = 2;

/// The most conditions one `Fn::And` or `Fn::Or` takes: "a maximum of 10 conditions".
const MAX_BOOLEAN_CONDITIONS: u8 = 10;

/// How a boolean operator spelled with a number of operands outside the range it takes is
/// refused: FIXED text naming the operator and the bounds it is held to, worded as the service
/// words it — the operands are "boolean parameters", the range is stated as "at least … and at
/// most …", and the sentence ends with a period.
fn boolean_parameters(name: &str, least: u8, most: u8) -> String {
    format!(
        "Template error: every {name} object requires a list of at least {least} and at most \
         {most} {BOOLEAN_OPERAND} parameters."
    )
}


/// The prefix every intrinsic function but `Ref` is named with.
const FUNCTION_PREFIX: &str = "Fn::";

/// The intrinsic functions a template may use, as the "Intrinsic function reference"
/// publishes them: the value functions, the condition functions, the ones the
/// `AWS::LanguageExtensions` transform defines (held to that declaration by
/// [`directive_refusal`]) and the rule functions the `Rules` section asserts with.
const DOCUMENTED_FUNCTIONS: [&str; 25] = [
    "Fn::Base64",
    "Fn::GetAtt",
    "Fn::GetAZs",
    "Fn::ImportValue",
    "Fn::Join",
    "Fn::Select",
    "Fn::Split",
    "Fn::Sub",
    "Ref",
    "Fn::Cidr",
    "Fn::FindInMap",
    "Fn::Transform",
    "Fn::If",
    "Fn::And",
    "Fn::Equals",
    "Fn::Not",
    "Fn::Or",
    "Fn::Contains",
    "Fn::EachMemberEquals",
    "Fn::EachMemberIn",
    "Fn::RefAll",
    "Fn::ValueOf",
    "Fn::ValueOfAll",
    "Fn::Length",
    "Fn::ToJsonString",
];

/// Whether `name` is one of the functions a template may use: a documented one, one the
/// service advertises as supported and resolves itself ([`SERVICE_RESOLVED_FUNCTIONS`]), or
/// the loop directive, which carries its own loop name after the function's
/// ([`super::template::FOR_EACH_PREFIX`]).
fn is_documented_function(name: &str) -> bool {
    DOCUMENTED_FUNCTIONS.contains(&name)
        || SERVICE_RESOLVED_FUNCTIONS.contains(&name)
        || name.starts_with(template::FOR_EACH_PREFIX)
}

/// The functions the service resolves ITSELF that are not in the published "Intrinsic
/// function reference", and that a template may therefore use even though that reference
/// does not list them: the service advertises them as supported ([`ADVERTISED_FUNCTIONS`]),
/// and a function advertised as supported is one a template may spell.
///
/// Only the ones this service really resolves are here: `Fn::GetStackOutput`, whose value is
/// one output of another stack of the account and Region
/// ([`super::stack_outputs`]). The other advertised names this service resolves no value
/// for stay refused by name, since a template may not deploy with a function nothing
/// resolved.
const SERVICE_RESOLVED_FUNCTIONS: [&str; 1] = [super::stack_outputs::FN_GET_STACK_OUTPUT];

/// The roster the "unsupported function" refusal advertises, in the order the service lists
/// it: the three functions the SERVICE resolves for itself — one of which a template may
/// really use ([`SERVICE_RESOLVED_FUNCTIONS`]), while the other two appear because the
/// refusal reports the whole set the service resolves — then the value functions, the
/// condition functions — `Condition` among them, which is how a condition names another —
/// then the rule functions, and `Fn::Sub` and `Fn::Cidr` last.
///
/// FIXED text, independent of the template the refusal answers: nothing of the request
/// reaches it but the offending function's name. That is why it is a roster of its own
/// rather than a rendering of [`DOCUMENTED_FUNCTIONS`] — the service advertises one list,
/// while what a template may actually USE additionally depends on the transforms it
/// declares, so the directives `AWS::LanguageExtensions` defines ([`template::FN_LENGTH`],
/// [`template::FN_TO_JSON_STRING`], the loop) are NOT advertised: a response refusing one
/// of them may not list it as supported.
const ADVERTISED_FUNCTIONS: [&str; 26] = [
    "Fn::GetStackOutput",
    "Fn::AccountIdFromAlias",
    "Fn::GetConstantAZs",
    "Fn::Base64",
    "Fn::GetAtt",
    "Fn::GetAZs",
    "Fn::ImportValue",
    "Fn::Join",
    "Fn::Split",
    "Fn::FindInMap",
    "Fn::Select",
    "Ref",
    "Fn::Equals",
    "Fn::If",
    "Fn::Not",
    "Condition",
    "Fn::And",
    "Fn::Or",
    "Fn::Contains",
    "Fn::EachMemberEquals",
    "Fn::EachMemberIn",
    "Fn::ValueOf",
    "Fn::ValueOfAll",
    "Fn::RefAll",
    "Fn::Sub",
    "Fn::Cidr",
];

/// How a function no template may use is refused, naming it and the functions the service
/// advertises as supported — which is what a caller who misspelled one needs.
fn unsupported_function(name: &str) -> String {
    format!(
        "Template Error: Encountered unsupported function: {name} Supported functions are: \
         [{}]",
        ADVERTISED_FUNCTIONS.join(", ")
    )
}

/// Whether an `Fn::Length` argument is something that can be a list: a list itself, or an
/// intrinsic function — one member named `Ref` or `Fn::<Name>` — which may return one.
fn countable(argument: &Value) -> bool {
    match argument {
        Value::Array(_) => true,
        Value::Object(members) => {
            members.len() == 1
                && members
                    .keys()
                    .next()
                    .is_some_and(|name| name == "Ref" || name.starts_with("Fn::"))
        }
        _ => false,
    }
}

/// How an `Fn::Length` whose argument can be no list is refused.
const LENGTH_PARAMETERS: &str = "Template error: every Fn::Length object requires a list, \
                                 or a function that returns one";

/// The function that splits an address block into subnets.
const FN_CIDR: &str = "Fn::Cidr";

/// The parameters one `Fn::Cidr` takes: the address block, the count of subnets and the size of
/// each — all three, which is what the published example states
/// (`{"Fn::Cidr": [ipBlock, count, cidrBits]}`).
///
/// All three and not two: CloudFormation's own grammar refuses a spelling that leaves the size
/// of each subnet out — the recorded refusal of `[<block>, <count>]` IS the sentence below, and
/// the same body carrying the third parameter is validated clean — even though that sentence
/// itself calls the third optional. The recorded behaviour is the rule; the sentence is
/// reproduced as the service words it, quirk and all.
const CIDR_PARAMETER_COUNT: usize = 3;

/// Whether an `Fn::Cidr` is spelled with the parameters it takes: "Fn::Cidr: [ipBlock, count,
/// cidrBits]" — the address block as a string and the count of subnets and the size of each as
/// numbers, which is what its refusal names them as. A function may stand for any of them,
/// since one may return the value that parameter takes.
fn well_spelled_cidr(argument: &Value) -> bool {
    let Some(parts) = argument.as_array() else {
        return false;
    };
    parts.len() == CIDR_PARAMETER_COUNT
        && parts.first().is_some_and(string_typed)
        && parts.iter().skip(1).all(number_typed)
}

/// Whether an argument is something a NUMBER can be read from: a number, the text of one — a
/// template states a value as text wherever its own values are text, which is how the published
/// `Fn::Cidr` example states its count and size — or an intrinsic function, which may return
/// one.
fn number_typed(argument: &Value) -> bool {
    match argument {
        Value::Number(_) => true,
        Value::String(text) => text.parse::<u64>().is_ok(),
        Value::Object(_) => string_typed(argument),
        _ => false,
    }
}

/// How an `Fn::Cidr` spelled with any other number of parameters is refused. Fixed text, as the
/// service words it: the parameters are numbered and named exactly as that refusal names them,
/// including the count it opens with and the optional third it then lists.
const CIDR_PARAMETERS: &str = "Template error: every Fn::Cidr object requires two parameters, \
                               (1) a string of CIDR Block, (2) a number of Count of subnets \
                               and (3 Optional) a number of Size of subnet";

/// Whether an `Fn::Split` is spelled with the two parameters it takes: "Fn::Split: [ delimiter,
/// source string ]" — a STRING delimiter, and a string to split or a function that returns one.
fn well_spelled_split(argument: &Value) -> bool {
    let Some(parts) = argument.as_array() else {
        return false;
    };
    parts.len() == SPLIT_PARAMETER_COUNT
        && parts.first().is_some_and(Value::is_string)
        && parts.get(1).is_some_and(string_typed)
}

/// The parameters one `Fn::Split` takes.
const SPLIT_PARAMETER_COUNT: usize = 2;

/// How an `Fn::Split` spelled with anything else is refused. Fixed text, as the service words
/// it: the two parameters are numbered and named exactly as that refusal names them.
const SPLIT_PARAMETERS: &str = "Template error: every Fn::Split object requires two parameters, \
                               (1) a string delimiter and (2) a string to be split or a \
                               function that returns a string to be split.";

/// The elements one `Fn::Select` takes: "Fn::Select: [index, listOfObjects]".
const SELECT_ELEMENTS: usize = 2;

/// The list an `Fn::Select` takes, as its refusal states it: the count, and then what the two
/// elements are.
const SELECT_ELEMENTS_TAKEN: &str = "two elements: an integer index and a list";

/// The function that encodes a string as Base64.
const FN_BASE64: &str = "Fn::Base64";

/// Whether an argument is something a string can be read from: a string itself, or an intrinsic
/// function — one member named `Ref` or `Fn::<Name>` — which may return one.
fn string_typed(argument: &Value) -> bool {
    match argument {
        Value::String(_) => true,
        Value::Object(members) => {
            members.len() == 1
                && members
                    .keys()
                    .next()
                    .is_some_and(|name| name == "Ref" || name.starts_with(FUNCTION_PREFIX))
        }
        _ => false,
    }
}

/// How a function whose one argument is a string is refused when its value is no string at
/// all. FIXED text around the function's name, as the service words this family: it states the
/// TYPE the value has to have rather than a number of parameters, and it ends its sentence.
fn string_typed_value(name: &str) -> String {
    format!("Template error: every {name} object must have a String-typed value.")
}

/// How an `Fn::FindInMap` that does not name a map and two keys is refused. Fixed text, as
/// the service words it: the three parameters are named as that refusal names them.
const FIND_IN_MAP_PARAMETERS: &str = "Template error: every Fn::FindInMap object requires \
                                      three parameters, the map name, map key and the \
                                      attribute for return value";

/// The function that joins a list of values with a delimiter.
const FN_JOIN: &str = "Fn::Join";

/// Whether an `Fn::Join` is spelled with the two parameters it takes: "Fn::Join: [ delimiter,
/// [ comma-delimited list of values ] ]" — a STRING delimiter ("you can use the following
/// functions in the Fn::Join list of values but not the delimiter"), and a list of values or a
/// function that returns one.
fn well_spelled_join(argument: &Value) -> bool {
    let Some(parts) = argument.as_array() else {
        return false;
    };
    parts.len() == JOIN_PARAMETER_COUNT
        && parts.first().is_some_and(Value::is_string)
        && parts.get(1).is_some_and(countable)
}

/// The parameters one `Fn::Join` takes.
const JOIN_PARAMETER_COUNT: usize = 2;

/// How an `Fn::Join` spelled with anything else is refused. Fixed text, as the service words
/// it: the two parameters are numbered and named exactly as that refusal names them.
const JOIN_PARAMETERS: &str = "Template error: every Fn::Join object requires two parameters, \
                               (1) a string delimiter and (2) a list of strings to be joined \
                               or a function that returns a list of strings (such as \
                               Fn::GetAZs) to be joined.";

// ---------------------------------------------------------------------------
// Unresolved dependencies: names the template does not declare
// ---------------------------------------------------------------------------

/// `Some(message)` when a section of the deployed document names something the template
/// does not declare: a `Ref` or an `Fn::GetAtt` naming no parameter and no resource, a
/// `Condition` naming no declared condition, or a `DependsOn` naming no declared resource.
///
/// The section is named in the refusal, because that is where the author has to look.
///
/// A walk of its own rather than [`super::template::references`]: that one collects the
/// names a value REFERS to for the dependency relation, where a false positive is harmless
/// (it is filtered to the declared resources), while this one has to decide a REFUSAL — so
/// it honours what `Fn::Sub`'s own variable map supplies, reads condition names, and carries
/// the section each reference sits in, none of which that relation needs.
fn unresolved_refusal(template: &Template) -> Option<String> {
    let parameters: BTreeSet<&str> = template
        .parameters
        .iter()
        .map(|parameter| parameter.key.as_str())
        .collect();
    let resources: BTreeSet<&str> = template
        .resources
        .iter()
        .map(|resource| resource.logical_id.as_str())
        .collect();
    let conditions: BTreeSet<&str> = declared_conditions(template);
    let declared = Declared {
        parameters: &parameters,
        resources: &resources,
        conditions: &conditions,
    };
    // A resource's or an output's own `Condition` names a condition the same way `Fn::If`
    // does, so it is held to the same rule.
    for resource in &template.resources {
        if let Some(condition) = &resource.condition {
            if !conditions.contains(condition.as_str()) {
                return Some(condition_not_defined(condition));
            }
        }
    }
    for output in &template.outputs {
        if let Some(condition) = &output.condition {
            if !conditions.contains(condition.as_str()) {
                return Some(condition_not_defined(condition));
            }
        }
    }
    sections(template)
        .find_map(|(section, node)| unresolved_in(&node, section, &declared, 0))
        // A `DependsOn` names RESOURCES of the same template — "with the DependsOn
        // attribute you can specify that the creation of a specific resource follows
        // another" — and it is read off the resource's own attributes rather than out of an
        // expression, so the walk above cannot see it. A name the template declares no
        // resource under is the same unresolved dependency of the `Resources` section a
        // `Ref` to an undeclared name is: the order it asks for cannot be resolved, so the
        // template is refused rather than deployed.
        .or_else(|| dangling_depends_on(template, &resources))
}

/// `Some(name)` for the first `DependsOn` entry anywhere in `template` naming no declared
/// resource.
///
/// Both spellings the attribute takes are read — "DependsOn: String | List of String" — and
/// an attribute that is neither (which CloudFormation refuses for its own form) names no
/// resource here. A declaration that depends on itself is as unresolvable as one that names
/// nothing, but it IS a declared resource, so it is the cycle rule that refuses it
/// ([`cycle_refusal`]) and not this one.
fn dangling_depends_on(template: &Template, resources: &BTreeSet<&str>) -> Option<String> {
    template.resources.iter().find_map(|resource| {
        depends_on_names(&resource.declaration)
            .into_iter()
            .find(|name| !resources.contains(name.as_str()))
            .map(|name| unresolved_dependency_in(&name, RESOURCES))
    })
}

/// `Some(message)` for a resource whose `DependsOn` is stated as something the attribute is
/// not: "DependsOn: String | List of String", so a mapping, a number, a boolean or a list
/// carrying one of those states no creation order at all. A template-FORMAT error, decided
/// from the document's own shape and before the names such an attribute states are looked up
/// ([`dangling_depends_on`]).
///
/// An attribute stated EMPTY (a YAML key with nothing under it) states no order rather than a
/// malformed one, as an empty section does ([`template::section_map`]).
fn depends_on_form_refusal(template: &Template) -> Option<String> {
    template
        .resources
        .iter()
        .any(|resource| !well_formed_depends_on(resource.declaration.get(DEPENDS_ON)))
        .then(|| DEPENDS_ON_FORM.to_string())
}

/// Whether one resource's `DependsOn` is stated in one of the two spellings the attribute
/// takes.
fn well_formed_depends_on(stated: Option<&Value>) -> bool {
    match stated {
        None | Some(Value::Null) | Some(Value::String(_)) => true,
        Some(Value::Array(names)) => names.iter().all(Value::is_string),
        Some(_) => false,
    }
}

/// How a `DependsOn` stated as neither spelling is refused. FIXED text, as the service words
/// it: nothing of the template reaches it.
const DEPENDS_ON_FORM: &str =
    "Template format error: DependsOn must be a string or list of strings.";

/// `Some(message)` for a declaration whose `Condition` member is stated as something the
/// template format does not admit there: a condition is named by its logical NAME — a resource
/// and an output each state "Condition: the logical ID of the condition", and a condition
/// combining others names each of them the same way — so a member stated as anything else names
/// no condition at all, an intrinsic function among them.
///
/// A member stated EMPTY states no condition rather than a malformed one, as an empty section
/// does ([`template::section_map`]).
fn condition_member_refusal(document: &Value, template: &Template) -> Option<String> {
    let malformed_in = |section: &str| {
        document
            .get(section)
            .and_then(Value::as_object)
            .is_some_and(|entries| {
                entries
                    .values()
                    .any(|entry| !well_named_condition(entry.get(CONDITION)))
            })
    };
    let malformed_reference = template.conditions.as_object().is_some_and(|conditions| {
        conditions
            .values()
            .any(|condition| names_a_condition_badly(condition, 0))
    });
    (malformed_in(RESOURCES) || malformed_in(OUTPUTS) || malformed_reference)
        .then(|| CONDITION_NOT_A_STRING.to_string())
}

/// Whether a `Condition` member names a condition the way one is named: by its logical name.
fn well_named_condition(stated: Option<&Value>) -> bool {
    matches!(stated, None | Some(Value::Null) | Some(Value::String(_)))
}

/// Whether one condition's expression names another condition with something other than its
/// name, however deeply the expression nests the reference.
fn names_a_condition_badly(node: &Value, depth: usize) -> bool {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return false;
    }
    match node {
        Value::Array(items) => items
            .iter()
            .any(|item| names_a_condition_badly(item, depth + 1)),
        Value::Object(members) => members.iter().any(|(key, member)| {
            (key == CONDITION && !well_named_condition(Some(member)))
                || names_a_condition_badly(member, depth + 1)
        }),
        _ => false,
    }
}

/// The member a declaration names the condition it is governed by with, and the one a condition
/// names another condition with.
const CONDITION: &str = "Condition";

/// `Some(message)` for a `Conditions` block using `Fn::If`.
///
/// The `Conditions` block is PREPROCESSED: every condition is evaluated before the template's
/// declarations are read, so that each one's verdict is in hand when a declaration gated on it
/// is weighed. `Fn::If` is not an evaluation but a SELECTION between two values with a
/// condition — the documentation places it "in the metadata attribute, update policy attribute,
/// and property values in the Resources section and Outputs sections" — so a condition built
/// from one cannot be preprocessed at all, and the service says exactly that, naming the
/// function.
fn fn_if_in_conditions_refusal(template: &Template) -> Option<String> {
    uses_fn_if(&template.conditions, 0).then(|| FN_IF_NOT_PREPROCESSED.to_string())
}

/// Whether a node of the `Conditions` block spells `Fn::If`, however deeply it nests it.
fn uses_fn_if(node: &Value, depth: usize) -> bool {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return false;
    }
    match node {
        Value::Array(items) => items.iter().any(|item| uses_fn_if(item, depth + 1)),
        Value::Object(members) => members
            .iter()
            .any(|(key, member)| key == template::FN_IF || uses_fn_if(member, depth + 1)),
        _ => false,
    }
}

/// How a condition built from `Fn::If` is refused. FIXED text, as the service words it: nothing
/// of the template reaches it, and it ends no sentence.
const FN_IF_NOT_PREPROCESSED: &str = "Template error: Fn::If cannot be preprocessed";

/// The intrinsic functions a CONDITION may be stated as: "you can use the following intrinsic
/// functions to define conditions — Fn::And, Fn::Equals, Fn::Not, Fn::Or". `Fn::If` is not one
/// of them: it SELECTS between two values with a condition, which the transform's own
/// documentation places "in the metadata attribute, update policy attribute, and property
/// values in the Resources section and Outputs sections" rather than in the `Conditions` block.
const CONDITION_FUNCTIONS: [&str; 4] = ["Fn::And", "Fn::Equals", "Fn::Not", "Fn::Or"];

/// `Some(message)` for a `Conditions` entry stated as something that is no boolean operation:
/// "the condition functions" are what a condition is built from, over the parameters and the
/// other conditions they name, so an entry stated as text, as a list, or as any other intrinsic
/// — one returning a VALUE rather than a verdict — declares no condition at all and nothing can
/// be gated on it.
///
/// An entry stated EMPTY states no condition rather than a malformed one, as an empty section
/// does ([`template::section_map`]).
fn condition_expression_refusal(template: &Template) -> Option<String> {
    let conditions = template.conditions.as_object()?;
    conditions
        .values()
        .any(|expression| !expression.is_null() && !a_boolean_operation(expression))
        .then(|| CONDITIONS_BOOLEAN_ONLY.to_string())
}

/// Whether one condition's expression is a boolean operation: one of the condition functions,
/// or the name of another condition, which is the verdict that condition reached.
fn a_boolean_operation(expression: &Value) -> bool {
    expression.as_object().is_some_and(|members| {
        members.len() == 1
            && members.keys().next().is_some_and(|name| {
                CONDITION_FUNCTIONS.contains(&name.as_str()) || name == CONDITION
            })
    })
}

/// How an entry that is no boolean operation is refused. FIXED text, as the service words it:
/// nothing of the template reaches it, and it ends no sentence.
const CONDITIONS_BOOLEAN_ONLY: &str = "Template format error: Conditions can only be boolean \
                                       operations on parameters and other conditions";

/// How a `Condition` member stated as anything but a name is refused. FIXED text, as the
/// service words it: nothing of the template reaches it.
const CONDITION_NOT_A_STRING: &str =
    "Template format error: Every Condition member must be a string.";

/// The logical ids one resource declaration's `DependsOn` names, in the order it names them.
fn depends_on_names(declaration: &Value) -> Vec<String> {
    match declaration.get(DEPENDS_ON) {
        Some(Value::String(name)) => vec![name.clone()],
        Some(Value::Array(names)) => names
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// The resource attribute that states a creation order of the author's own.
const DEPENDS_ON: &str = "DependsOn";

/// The names a template declares, which is what every reference in it has to name.
struct Declared<'a> {
    parameters: &'a BTreeSet<&'a str>,
    resources: &'a BTreeSet<&'a str>,
    conditions: &'a BTreeSet<&'a str>,
}

/// The conditions a template's `Conditions` section declares.
fn declared_conditions(template: &Template) -> BTreeSet<&str> {
    template
        .conditions
        .as_object()
        .map(|conditions| conditions.keys().map(String::as_str).collect())
        .unwrap_or_default()
}

/// [`unresolved_refusal`] over one node of `section`.
fn unresolved_in(
    node: &Value,
    section: &str,
    declared: &Declared<'_>,
    depth: usize,
) -> Option<String> {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return None;
    }
    match node {
        Value::Array(items) => items
            .iter()
            .find_map(|item| unresolved_in(item, section, declared, depth + 1)),
        Value::Object(members) => {
            for (key, member) in members {
                match (key.as_str(), member) {
                    // "Ref returns the value of the specified parameter or resource", so a
                    // name that is neither — nor a pseudo parameter — resolves to nothing.
                    ("Ref", Value::String(name)) => {
                        if !declared.parameters.contains(name.as_str())
                            && !declared.resources.contains(name.as_str())
                            && !PSEUDO_PARAMETERS.contains(&name.as_str())
                        {
                            return Some(unresolved_dependency_in(name, section));
                        }
                    }
                    // "Fn::GetAtt returns the value of an attribute from a resource in the
                    // template": the first argument names a RESOURCE, never a parameter, and
                    // a name the template declares no resource under is reported for the
                    // INTRINSIC that read it.
                    (template::FN_GET_ATT, argument) => {
                        if let Some(name) = get_att_resource(argument) {
                            if !declared.resources.contains(name) {
                                return Some(get_att_undefined_resource(name));
                            }
                        }
                    }
                    // "Fn::If: [condition_name, ...]" and `{"Condition": "<name>"}` both
                    // name a condition the `Conditions` section has to declare. The
                    // SELECTION is reported for the function that made it, since that is
                    // the one declaration its author has to change
                    // ([`unresolved_condition_in_fn_if`]).
                    (template::FN_IF, Value::Array(branches)) => {
                        if let Some(name) = branches.first().and_then(Value::as_str) {
                            if !declared.conditions.contains(name) {
                                return Some(unresolved_condition_in_fn_if(name));
                            }
                        }
                    }
                    (CONDITION, Value::String(name)) => {
                        if !declared.conditions.contains(name.as_str()) {
                            return Some(undeclared_condition_in(name, section));
                        }
                    }
                    // "Fn::Sub substitutes variables in an input string": a `${Name}` the
                    // substitution's own variable map does not supply names what a `Ref`
                    // names, and a `${Name.Attribute}` what an `Fn::GetAtt` does.
                    ("Fn::Sub", argument) => {
                        if let Some(message) = substitution_refusal(argument, section, declared)
                        {
                            return Some(message);
                        }
                    }
                    _ => {}
                }
                if let Some(message) = unresolved_in(member, section, declared, depth + 1) {
                    return Some(message);
                }
            }
            None
        }
        _ => None,
    }
}

/// `Some(message)` for an `Fn::Sub` whose source string names something neither its own
/// variable map nor the template declares.
fn substitution_refusal(
    argument: &Value,
    section: &str,
    declared: &Declared<'_>,
) -> Option<String> {
    // "Fn::Sub: [ String, { Var1Name: Var1Value, ... } ]", or the string on its own.
    let (source, variables) = match argument {
        Value::String(source) => (source.as_str(), None),
        Value::Array(parts) => (
            parts.first()?.as_str()?,
            parts.get(1).and_then(Value::as_object),
        ),
        _ => return None,
    };
    for (name, path) in template::substitution_names(source) {
        // "Fn::Sub: [ String, { Var1Name: Var1Value, … } ]": a variable the substitution
        // SUPPLIES is substituted whatever it is spelled like, so a key carrying the whole
        // dotted reference supplies that reference as much as a bare name supplies a bare
        // one.
        if supplied(variables, &name, path.as_deref()) {
            continue;
        }
        match path {
            // `${Name.Attribute}` reads an attribute off a RESOURCE — it is an `Fn::GetAtt`
            // by another spelling — so a reference whose own first segment names no declared
            // resource is no resource attribute at all, and is reported for the reference it
            // spelled ([`invalid_resource_attribute`]).
            Some(reference) => {
                if !declared.resources.contains(name.as_str()) {
                    return Some(invalid_resource_attribute(&reference));
                }
            }
            None => {
                if !declared.parameters.contains(name.as_str())
                    && !declared.resources.contains(name.as_str())
                    && !PSEUDO_PARAMETERS.contains(&name.as_str())
                {
                    return Some(unresolved_dependency_in(&name, section));
                }
            }
        }
    }
    None
}

/// Whether the substitution's own variable map supplies this variable: by the name as
/// written, and — for a dotted reference — by the whole reference, which is how such a key is
/// spelled in the map.
fn supplied(
    variables: Option<&::serde_json::Map<String, Value>>,
    name: &str,
    reference: Option<&str>,
) -> bool {
    variables.is_some_and(|supplied| {
        supplied.contains_key(name)
            || reference.is_some_and(|reference| supplied.contains_key(reference))
    })
}

/// `Some(message)` for an `Fn::Sub` anywhere in `template` naming a variable whose spelling
/// the function does not admit: a `${…}` is a VARIABLE NAME, and the characters a name carries
/// are the alphanumeric ones plus `_`, `.` and `:` — the separators the names it may stand for
/// are built from (a logical id, a parameter's name, the `${Name.Attribute}` reading of an
/// attribute, and a pseudo parameter's `AWS::`-qualified name).
///
/// So a `${…}` carrying any other character names nothing the function could substitute, which
/// is a question about the SOURCE STRING's own spelling: it is answered before what the name
/// refers to is asked about, exactly as an intrinsic's arity is answered before its arguments
/// are resolved. A `${!…}` is the documented literal escape ("to write a dollar sign and curly
/// braces so that it isn't interpreted") and names no variable at all, which is why the reader
/// of the source string does not report one ([`template::substitution_names`]).
///
/// Read over the same sections every other rule of this pass reads ([`sections`]), so a
/// variable in any of them is reported.
pub fn substitution_variable_refusal(template: &Template) -> Option<String> {
    sections(template).find_map(|(_, node)| substitution_variable_in(&node, 0))
}

/// How the service refuses a variable name carrying a character it does not admit. FIXED text,
/// naming the characters a name may carry: nothing of the template reaches it.
const SUBSTITUTION_VARIABLE_CHARACTERS: &str =
    "Template error: variable names in Fn::Sub syntax must contain only alphanumeric \
     characters, underscores, periods, and colons";

/// Whether every character of one `${…}` variable name is one a name may carry.
fn well_spelled_variable(variable: &str) -> bool {
    variable
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | ':'))
}

/// [`substitution_variable_refusal`] over one node.
fn substitution_variable_in(node: &Value, depth: usize) -> Option<String> {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return None;
    }
    match node {
        Value::Array(items) => items
            .iter()
            .find_map(|item| substitution_variable_in(item, depth + 1)),
        Value::Object(members) => members.iter().find_map(|(key, member)| {
            if key == template::FN_SUB {
                if let Some(message) = variable_spelling_refusal(member) {
                    return Some(message);
                }
            }
            substitution_variable_in(member, depth + 1)
        }),
        _ => None,
    }
}

/// `Some(message)` for one `Fn::Sub` whose source string names a variable the function does not
/// admit the spelling of.
///
/// The substitution's own variable map is NOT consulted: a key of that map supplies a variable
/// by the name the source string spells, so a name the source string may not spell is one the
/// map cannot supply either.
fn variable_spelling_refusal(argument: &Value) -> Option<String> {
    // "Fn::Sub: [ String, { Var1Name: Var1Value, ... } ]", or the string on its own.
    let source = match argument {
        Value::String(source) => source.as_str(),
        Value::Array(parts) => parts.first()?.as_str()?,
        _ => return None,
    };
    template::substitution_names(source)
        .into_iter()
        .find(|(name, path)| !well_spelled_variable(path.as_deref().unwrap_or(name)))
        .map(|_| SUBSTITUTION_VARIABLE_CHARACTERS.to_string())
}

/// `Some(message)` for an `Fn::Sub` anywhere in `template` whose dotted reference names no
/// resource attribute of it — the one rule of a substitution that is about the REFERENCE
/// rather than about an unresolved name, so an operation that validates no dependencies can
/// still be held to it.
///
/// Read over the same sections every other rule of this pass reads ([`sections`]), so a
/// reference in any of them is reported.
pub fn substitution_attribute_refusal(template: &Template) -> Option<String> {
    let resources: BTreeSet<&str> = template
        .resources
        .iter()
        .map(|resource| resource.logical_id.as_str())
        .collect();
    sections(template).find_map(|(_, node)| attribute_reference_in(&node, &resources, 0))
}

/// [`substitution_attribute_refusal`] over one node.
fn attribute_reference_in(
    node: &Value,
    resources: &BTreeSet<&str>,
    depth: usize,
) -> Option<String> {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return None;
    }
    match node {
        Value::Array(items) => items
            .iter()
            .find_map(|item| attribute_reference_in(item, resources, depth + 1)),
        Value::Object(members) => members.iter().find_map(|(key, member)| {
            if key == "Fn::Sub" {
                if let Some(message) = dotted_reference_refusal(member, resources) {
                    return Some(message);
                }
            }
            attribute_reference_in(member, resources, depth + 1)
        }),
        _ => None,
    }
}

/// `Some(message)` for one `Fn::Sub` whose source string carries a dotted reference naming
/// no declared resource, honouring the substitution's own variable map exactly as
/// [`substitution_refusal`] does.
fn dotted_reference_refusal(argument: &Value, resources: &BTreeSet<&str>) -> Option<String> {
    let (source, variables) = match argument {
        Value::String(source) => (source.as_str(), None),
        Value::Array(parts) => (
            parts.first()?.as_str()?,
            parts.get(1).and_then(Value::as_object),
        ),
        _ => return None,
    };
    template::substitution_names(source)
        .into_iter()
        .find_map(|(name, path)| {
            let reference = path?;
            if supplied(variables, &name, Some(&reference)) {
                return None;
            }
            (!resources.contains(name.as_str())).then(|| invalid_resource_attribute(&reference))
        })
}

/// How an `Fn::Sub` whose dotted reference is no resource attribute is refused.
///
/// A TEMPLATE error rather than a template-FORMAT one, and it names the FUNCTION instance
/// rather than the section, exactly as the `Fn::GetAtt` form of the same mistake does
/// ([`get_att_undefined_resource`]): the document is well formed and the variable is well
/// spelled — what is wrong is the reference it reads, which is the one thing the message
/// states.
fn invalid_resource_attribute(reference: &str) -> String {
    format!("Template error: instance of Fn::Sub references invalid resource attribute {reference}")
}

/// The logical name an `Fn::GetAtt` reads its attribute off, or `None` when the argument
/// names it with an expression rather than with the name itself (the language-extensions
/// form, resolved from the parameters in force rather than from the document).
fn get_att_resource(argument: &Value) -> Option<&str> {
    match argument {
        Value::Array(parts) => parts.first()?.as_str(),
        Value::String(dotted) => Some(template::resource_of(dotted)),
        _ => None,
    }
}

/// How a reference to a name the template does not declare is refused, naming the section
/// the reference is in: a template-FORMAT error, since the document itself states a dependency
/// on a name it never declares.
fn unresolved_dependency_in(name: &str, section: &str) -> String {
    format!(
        "Template format error: {}",
        unresolved_resource_dependency(name, section)
    )
}

/// The sentence both unresolved-dependency refusals state: the name nothing resolves, and the
/// section the reference stands in, which is where its author has to look.
fn unresolved_resource_dependency(name: &str, section: &str) -> String {
    format!("Unresolved resource dependencies [{name}] in the {section} block of the template")
}

/// How an `Fn::GetAtt` reading an attribute off a resource the template does not declare is
/// refused.
///
/// This is a TEMPLATE error rather than a template-FORMAT one, and it names the function
/// rather than the section: the document is well formed and the reference is well spelled —
/// what is wrong is the resource the instance of the function names, which is the one thing
/// the message states.
fn get_att_undefined_resource(name: &str) -> String {
    format!("Template error: instance of Fn::GetAtt references undefined resource {name}")
}

/// How a reference to a condition the template does not declare is refused, in the section the
/// reference stands in.
///
/// The `Conditions` block is RESOLVED: the conditions a condition combines are looked up the
/// way every other dependency of that block is, so a name it does not find is reported as the
/// block's unresolved dependency, naming the kind of name it was looked up as — exactly as a
/// `Ref` the block cannot resolve is ([`unresolved_dependency_in`]). A condition named by a
/// DECLARATION of another section — a resource's or an output's `Condition`, an `Fn::If` in a
/// value — is a declaration the service cannot read, and it says so
/// ([`condition_not_defined`]).
fn undeclared_condition_in(name: &str, section: &str) -> String {
    if section == CONDITIONS {
        format!(
            "Template format error: Unresolved condition dependencies [{name}] in the \
             {section} block of the template"
        )
    } else {
        condition_not_defined(name)
    }
}

/// How a reference to a condition the template does not declare is refused.
fn condition_not_defined(name: &str) -> String {
    format!("Template format error: Condition {name} is not defined.")
}

/// How an `Fn::If` SELECTING on a condition the template does not declare is refused.
///
/// A selection is not a declaration: the function itself is what could not be resolved, so the
/// refusal is reported for `Fn::If` and names the condition its first argument asked for —
/// unlike the `Condition` member of a resource or an output, which is a DECLARATION the
/// service cannot read and says so ([`condition_not_defined`]). Fixed text around the one
/// variable part, the condition name the template's own expression names.
fn unresolved_condition_in_fn_if(name: &str) -> String {
    format!("Template error: unresolved condition dependency {name} in {}", template::FN_IF)
}

// ---------------------------------------------------------------------------
// What the template's own conditions leave out
// ---------------------------------------------------------------------------

/// `Some(message)` for a declaration the deployment KEEPS that depends on a resource the
/// template's own conditions leave OUT.
///
/// The `Conditions` block is evaluated before the declarations are read, and a resource whose
/// condition does not hold is no part of the template that is deployed ("you can … create
/// resources conditionally"). A declaration that IS kept and refers to one of them therefore
/// depends on nothing: the dependency is unresolved, and the create is refused for it rather
/// than deployed with a value nothing could fill. This is not a template-FORMAT error — the
/// document is well formed and the name IS declared — so the refusal states the unresolved
/// dependency on its own ([`unresolved_resource_dependency`]).
///
/// A condition this pass cannot decide leaves its resource in place, exactly as the deployment
/// leaves it ([`super::template::is_created`]): a reference is refused only where the
/// exclusion is certain.
fn excluded_dependency_refusal(template: &Template, resolved: &Resolution<'_>) -> Option<String> {
    // The block is resolved ONCE here, and every reader below reads the verdict off it.
    let verdicts = condition_verdicts(&template.conditions, resolved);
    let excluded: BTreeSet<&str> = template
        .resources
        .iter()
        .filter(|resource| is_excluded(resource.condition.as_deref(), &verdicts))
        .map(|resource| resource.logical_id.as_str())
        .collect();
    if excluded.is_empty() {
        return None;
    }
    let deployed = Deployed {
        excluded: &excluded,
        verdicts: &verdicts,
    };
    kept_declarations(template, &verdicts)
        .iter()
        .find_map(|(section, node)| reads_excluded(node, section, &deployed, 0))
}

/// What the document the deployment really reads is decided from: which resources its
/// conditions leave out, and the verdict each of those conditions reached.
struct Deployed<'a> {
    excluded: &'a BTreeSet<&'a str>,
    verdicts: &'a ConditionVerdicts,
}

/// Whether a declaration's own `Condition` is one this pass has decided does NOT hold. A
/// declaration naming no condition, and one whose condition this pass cannot decide, are both
/// kept.
fn is_excluded(condition: Option<&str>, verdicts: &ConditionVerdicts) -> bool {
    condition.is_some_and(|condition| verdicts.get(condition) == Some(&Some(false)))
}

/// The declarations the deployment keeps, each with the section the refusals report it by: the
/// resources and outputs whose own conditions hold. The `Conditions` block itself is not among
/// them — a condition may read no resource at all, which
/// [`conditions_resource_refusal`] is what reports.
fn kept_declarations(
    template: &Template,
    verdicts: &ConditionVerdicts,
) -> Vec<(&'static str, Value)> {
    let mut kept: Vec<(&'static str, Value)> = Vec::new();
    for resource in &template.resources {
        if !is_excluded(resource.condition.as_deref(), verdicts) {
            kept.push((RESOURCES, evaluated_declaration(&resource.declaration)));
        }
    }
    for output in &template.outputs {
        if is_excluded(output.condition.as_deref(), verdicts) {
            continue;
        }
        kept.push((OUTPUTS, output.value.clone()));
        if let Some(name) = &output.export_name {
            kept.push((OUTPUTS, name.clone()));
        }
    }
    kept
}

/// [`excluded_dependency_refusal`] over one node: the first reference the deployment really
/// MAKES to an excluded resource, however it is spelled — a `Ref`, the resource an
/// `Fn::GetAtt` reads an attribute off, or an `Fn::Sub` variable standing for either.
///
/// An `Fn::If` is read down the branch its condition CHOOSES, as every other pass over the
/// document the deployment reads is: the branch a condition
/// does not choose is no part of that document, so a reference standing there is one the
/// deployment never makes — which is how a template may name a resource one phase creates and
/// another leaves out. A selection this pass cannot decide reads NEITHER branch, so nothing is
/// refused for a reference that may never be made.
fn reads_excluded(
    node: &Value,
    section: &str,
    deployed: &Deployed<'_>,
    depth: usize,
) -> Option<String> {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return None;
    }
    match node {
        Value::Array(items) => items
            .iter()
            .find_map(|item| reads_excluded(item, section, deployed, depth + 1)),
        Value::Object(members) => {
            for (key, member) in members {
                if key == template::FN_IF {
                    if let Some(branch) = chosen_branch(member, deployed) {
                        if let Some(message) =
                            reads_excluded(branch, section, deployed, depth + 1)
                        {
                            return Some(message);
                        }
                    }
                    continue;
                }
                let named: Option<String> = match (key.as_str(), member) {
                    ("Ref", Value::String(name)) => Some(name.clone()),
                    (template::FN_GET_ATT, argument) => {
                        get_att_resource(argument).map(str::to_owned)
                    }
                    // An `Fn::Sub` variable stands for what a `Ref` or an `Fn::GetAtt` stands
                    // for, which is the same dependency under another spelling.
                    ("Fn::Sub", argument) => substituted_names(argument)
                        .into_iter()
                        .find(|name| deployed.excluded.contains(name.as_str())),
                    _ => None,
                };
                if let Some(name) = named {
                    if deployed.excluded.contains(name.as_str()) {
                        return Some(unresolved_resource_dependency(&name, section));
                    }
                }
                if let Some(message) = reads_excluded(member, section, deployed, depth + 1) {
                    return Some(message);
                }
            }
            None
        }
        _ => None,
    }
}

/// The branch one `Fn::If` chooses — "Fn::If: [condition_name, value_if_true,
/// value_if_false]" — or `None` for an argument that is no such selection and for a condition
/// this pass cannot decide.
fn chosen_branch<'a>(argument: &'a Value, deployed: &Deployed<'_>) -> Option<&'a Value> {
    let branches = argument.as_array()?;
    let name = branches.first()?.as_str()?;
    let holds = (*deployed.verdicts.get(name)?)?;
    branches.get(if holds { 1 } else { 2 })
}

// ---------------------------------------------------------------------------
// The `Conditions` block: what a condition may be computed from
// ---------------------------------------------------------------------------

/// `Some(message)` for a `Conditions` block whose conditions read a RESOURCE of the same
/// template, naming every logical id they read.
///
/// A condition decides WHETHER a resource is created, so it is evaluated before any resource
/// of the template exists: "you can only reference other conditions and values from the
/// Parameters and Mappings sections". A reference naming a DECLARED resource is therefore one
/// the block cannot resolve, however it is spelled — a `Ref`, the resource an `Fn::GetAtt`
/// reads an attribute off, or an `Fn::Sub` variable standing for either — and it is the
/// reference rather than the resource that is wrong, so a name the template declares no
/// resource under stays the unresolved dependency [`unresolved_refusal`] reports.
fn conditions_resource_refusal(template: &Template) -> Option<String> {
    let resources: BTreeSet<&str> = template
        .resources
        .iter()
        .map(|resource| resource.logical_id.as_str())
        .collect();
    let mut read: Vec<String> = Vec::new();
    resources_read_in(&template.conditions, &resources, 0, &mut read);
    (!read.is_empty()).then(|| conditions_read_resources(&read))
}

/// [`conditions_resource_refusal`] over one node: every declared resource the node reads, in
/// the order the document reads them and each reported once.
fn resources_read_in(
    node: &Value,
    resources: &BTreeSet<&str>,
    depth: usize,
    read: &mut Vec<String>,
) {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return;
    }
    match node {
        Value::Array(items) => {
            for item in items {
                resources_read_in(item, resources, depth + 1, read);
            }
        }
        Value::Object(members) => {
            for (key, member) in members {
                match (key.as_str(), member) {
                    // "Ref returns the value of the specified parameter or resource": a name
                    // the template declares a RESOURCE under is read as that resource.
                    ("Ref", Value::String(name)) => note_resource(name, resources, read),
                    // "Fn::GetAtt returns the value of an attribute from a resource in the
                    // template": its first argument names nothing but a resource.
                    (template::FN_GET_ATT, argument) => {
                        if let Some(name) = get_att_resource(argument) {
                            note_resource(name, resources, read);
                        }
                    }
                    // An `Fn::Sub` variable stands for what a `Ref` or an `Fn::GetAtt` stands
                    // for, unless the substitution's own map supplies it.
                    ("Fn::Sub", argument) => {
                        for name in substituted_resources(argument, resources) {
                            note_resource(&name, resources, read);
                        }
                    }
                    _ => {}
                }
                resources_read_in(member, resources, depth + 1, read);
            }
        }
        _ => {}
    }
}

/// The declared resources one `Fn::Sub` reads, honouring the substitution's own variable map
/// exactly as [`substitution_refusal`] does.
fn substituted_resources(argument: &Value, resources: &BTreeSet<&str>) -> Vec<String> {
    substituted_names(argument)
        .into_iter()
        .filter(|name| resources.contains(name.as_str()))
        .collect()
}

/// The names one `Fn::Sub` reads that its own variable map does not supply, each as the name a
/// `Ref` would carry: the bare variable, or the first segment of a dotted reference, which is
/// the resource an `Fn::GetAtt` would read the attribute off.
fn substituted_names(argument: &Value) -> Vec<String> {
    let Some((source, variables)) = (match argument {
        Value::String(source) => Some((source.as_str(), None)),
        Value::Array(parts) => parts
            .first()
            .and_then(Value::as_str)
            .map(|source| (source, parts.get(1).and_then(Value::as_object))),
        _ => None,
    }) else {
        return Vec::new();
    };
    template::substitution_names(source)
        .into_iter()
        .filter(|(name, path)| !supplied(variables, name, path.as_deref()))
        .map(|(name, _)| name)
        .collect()
}

/// Every condition the `Conditions` block declares, with the verdict the values THIS request
/// fixes give it: `Some(true)`/`Some(false)` for one this pass decides, and `None` for one it
/// cannot — an operand it does not resolve, a name no condition is declared under, a chain that
/// comes back to itself ([`condition_cycle_refusal`] is what refuses that), or a block past the
/// work one pass spends on it.
///
/// Resolved ONCE per pass, which is what makes the block's cost linear in its own size: every
/// condition is evaluated a single time however many others name it, and every later reader —
/// which declarations the deployment keeps, which branch an `Fn::If` chooses — reads the answer
/// off this map rather than evaluating the block again.
type ConditionVerdicts = BTreeMap<String, Option<bool>>;

/// The most condition nodes one pass evaluates. The `Conditions` block is caller-sized, so the
/// work of resolving it is bounded outright as well as by the memo above: a block past the
/// budget leaves its remaining conditions undecided, which the pass already treats as "cannot
/// decide" and refuses nothing for.
const MAX_CONDITION_EVALUATION_STEPS: usize = 20_000;

/// [`ConditionVerdicts`] for one template's block, over the values this request puts in force.
///
/// The hops BETWEEN conditions are walked iteratively, over an explicit worklist in dependency
/// order, so a block declaring a chain of conditions that each name the next costs no native
/// stack at all: a condition's own expression is evaluated only once every condition it names
/// already carries a verdict, and that evaluation then reads each of them off the memo. What
/// recurses is one expression's own tree, bounded by [`template::MAX_TEMPLATE_DEPTH`] as every
/// other walk over a template node is. A chain that comes back to a condition still being
/// resolved leaves that condition undecided — no evaluation order satisfies it, and refusing it
/// is [`condition_cycle_refusal`]'s own job.
fn condition_verdicts(conditions: &Value, resolved: &Resolution<'_>) -> ConditionVerdicts {
    let mut resolver = Resolver {
        resolved,
        verdicts: ConditionVerdicts::new(),
        budget: MAX_CONDITION_EVALUATION_STEPS,
    };
    let Some(declared) = conditions.as_object() else {
        return resolver.verdicts;
    };
    // What each condition NAMES, read once per condition: the graph the resolution order
    // follows.
    let mut names: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (name, expression) in declared {
        let mut named: Vec<&str> = Vec::new();
        conditions_named_in(expression, 0, &mut named);
        names.insert(name.as_str(), named);
    }
    let mut resolving: BTreeSet<&str> = BTreeSet::new();
    for start in declared.keys() {
        // Each entry is a condition and whether what it names has been queued ahead of it.
        let mut pending: Vec<(&str, bool)> = vec![(start.as_str(), false)];
        while let Some((name, queued)) = pending.pop() {
            if resolver.verdicts.contains_key(name) {
                continue;
            }
            if resolver.spend().is_none() {
                break;
            }
            if queued {
                resolving.remove(name);
                let verdict = declared
                    .get(name)
                    .and_then(|expression| resolver.boolean_verdict(expression, 0));
                resolver.verdicts.insert(name.to_owned(), verdict);
                continue;
            }
            if resolving.contains(name) {
                // Reached again while it is still being resolved: the chain closes on itself,
                // so this condition has no verdict at all.
                resolver.verdicts.insert(name.to_owned(), None);
                continue;
            }
            resolving.insert(name);
            pending.push((name, true));
            for next in names.get(name).into_iter().flatten() {
                if !resolver.verdicts.contains_key(*next) {
                    pending.push((next, false));
                }
            }
        }
    }
    resolver.verdicts
}

/// The evaluation of one `Conditions` block: what its operands resolve against, the verdicts
/// reached so far and the work left to spend on the rest.
struct Resolver<'a> {
    resolved: &'a Resolution<'a>,
    verdicts: ConditionVerdicts,
    budget: usize,
}

impl Resolver<'_> {
    /// The verdict already reached for the condition `name`, and `None` for one this pass has
    /// not decided. A pure read of the memo: the order [`condition_verdicts`] resolves the
    /// block in is what puts the answer there first.
    fn verdict_of(&self, name: &str) -> Option<bool> {
        self.verdicts.get(name).copied().flatten()
    }

    /// The verdict one boolean expression carries: the condition functions are what a condition
    /// is built from ([`CONDITION_FUNCTIONS`]), over operands the request's own parameter values
    /// and the pseudo parameters it fixes resolve ([`Resolution`]).
    fn boolean_verdict(&mut self, node: &Value, depth: usize) -> Option<bool> {
        if depth > template::MAX_TEMPLATE_DEPTH {
            return None;
        }
        self.spend()?;
        let members = node.as_object()?;
        if members.len() != 1 {
            return None;
        }
        let (function, argument) = members.iter().next()?;
        match function.as_str() {
            // "Fn::Equals compares if two values are equal."
            "Fn::Equals" => {
                let operands = argument.as_array()?;
                let left = self.operand_text(operands.first()?)?;
                let right = self.operand_text(operands.get(1)?)?;
                Some(left == right)
            }
            // "Fn::Not returns true for a condition that evaluates to false."
            "Fn::Not" => {
                Some(!self.boolean_verdict(argument.as_array()?.first()?, depth + 1)?)
            }
            // "Fn::And returns true if all the specified conditions evaluate to true."
            "Fn::And" => {
                let mut holds = true;
                for operand in argument.as_array()? {
                    holds &= self.boolean_verdict(operand, depth + 1)?;
                }
                Some(holds)
            }
            // "Fn::Or returns true if any one of the specified conditions evaluate to true."
            "Fn::Or" => {
                let mut holds = false;
                for operand in argument.as_array()? {
                    holds |= self.boolean_verdict(operand, depth + 1)?;
                }
                Some(holds)
            }
            // "Condition: … the name of a condition that evaluates to true or false." Read off
            // the memo, which the resolution order has already filled for it.
            CONDITION => self.verdict_of(argument.as_str()?),
            _ => None,
        }
    }

    /// The text one operand of a condition carries: a scalar states the text it spells, and a
    /// `Ref` the value this request fixes for the name it carries. Anything else is an operand
    /// this pass does not resolve.
    fn operand_text(&mut self, node: &Value) -> Option<String> {
        self.spend()?;
        match node {
            Value::String(text) => Some(text.clone()),
            Value::Bool(flag) => Some(flag.to_string()),
            Value::Number(number) => Some(number.to_string()),
            Value::Object(members) if members.len() == 1 => {
                let (function, argument) = members.iter().next()?;
                if function != "Ref" {
                    return None;
                }
                self.resolved.value_of(argument.as_str()?)
            }
            _ => None,
        }
    }

    /// One node's worth of the work this pass spends on the block, or `None` once it is spent.
    fn spend(&mut self) -> Option<()> {
        self.budget = self.budget.checked_sub(1)?;
        Some(())
    }
}

/// Record one name as a resource the block read, where it names a declared resource and is not
/// already recorded.
fn note_resource(name: &str, resources: &BTreeSet<&str>, read: &mut Vec<String>) {
    if resources.contains(name) && !read.iter().any(|noted| noted == name) {
        read.push(name.to_owned());
    }
}

/// How a `Conditions` block reading resources is refused: the logical ids it read, bracketed,
/// and then the clause saying the block cannot read them. FIXED text around the ids, which are
/// the offending logical ids of the template the request carried.
fn conditions_read_resources(read: &[String]) -> String {
    format!(
        "Template format error: Unresolved dependencies [{}]. Cannot reference resources in \
         the Conditions block of the template",
        read.join(", ")
    )
}

/// `Some(message)` for a `Conditions` block in which a condition depends — directly, or through
/// the other conditions it names — on ITSELF.
///
/// A condition is evaluated by evaluating the conditions it names, so a chain that comes back to
/// a condition still being evaluated has no value at any of its members: no evaluation order
/// satisfies it, exactly as no creation order satisfies a cycle among resources
/// ([`cycle_refusal`]). The block is resolved in the order the body declares it
/// ([`super::declaration_order`]), and the refusal names the EDGE that closed the cycle — the
/// condition being resolved, and the one it named that was already being resolved — which is the
/// pair whose author has to break the chain.
fn condition_cycle_refusal(deployed: &str, template: &Template) -> Option<String> {
    let conditions = template.conditions.as_object()?;
    let declared = super::declaration_order::section_keys(deployed, CONDITIONS);
    let mut order: Vec<&str> = declared
        .iter()
        .map(String::as_str)
        .filter(|name| conditions.contains_key(*name))
        .collect();
    // ...and then any the body does not declare, which is where an expansion's own conditions
    // stand ([`super::declaration_order`]).
    for name in conditions.keys() {
        if !order.contains(&name.as_str()) {
            order.push(name.as_str());
        }
    }
    let mut settled: BTreeSet<&str> = BTreeSet::new();
    for name in order {
        let mut resolving: Vec<&str> = Vec::new();
        if let Some(message) = closing_condition_edge(name, conditions, &mut resolving, &mut settled)
        {
            return Some(message);
        }
    }
    None
}

/// How long a chain of conditions this pass follows: a condition is resolved by resolving the
/// conditions it names, so the walk's own depth is caller-controlled. The bound keeps a
/// caller-sized `Conditions` block from driving the walk arbitrarily deep; a chain longer than
/// this is left unjudged rather than refused, exactly as a condition this pass cannot decide
/// is.
const MAX_RESOLVED_CONDITION_CHAIN: usize = 256;

/// [`condition_cycle_refusal`] over one condition: the first edge, reached from `name`, that
/// names a condition `resolving` is already resolving.
///
/// `settled` carries the conditions already resolved without a cycle, so each is walked once
/// however many others name it.
fn closing_condition_edge<'a>(
    name: &'a str,
    conditions: &'a ::serde_json::Map<String, Value>,
    resolving: &mut Vec<&'a str>,
    settled: &mut BTreeSet<&'a str>,
) -> Option<String> {
    if settled.contains(name) || resolving.len() >= MAX_RESOLVED_CONDITION_CHAIN {
        return None;
    }
    let Some(expression) = conditions.get(name) else {
        // A name no condition is declared under names nothing to resolve; the unresolved
        // dependency it is stays [`unresolved_refusal`]'s to report.
        return None;
    };
    resolving.push(name);
    let mut named: Vec<&str> = Vec::new();
    conditions_named_in(expression, 0, &mut named);
    for next in named {
        if resolving.contains(&next) {
            return Some(circular_condition_dependency(name, next));
        }
        if let Some(message) = closing_condition_edge(next, conditions, resolving, settled) {
            return Some(message);
        }
    }
    resolving.pop();
    settled.insert(name);
    None
}

/// The conditions one condition's expression names, in the order it names them: a condition
/// names another by its logical name, as `{"Condition": "<name>"}`, however deeply the
/// expression nests the reference.
fn conditions_named_in<'a>(node: &'a Value, depth: usize, named: &mut Vec<&'a str>) {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return;
    }
    match node {
        Value::Array(items) => {
            for item in items {
                conditions_named_in(item, depth + 1, named);
            }
        }
        Value::Object(members) => {
            for (key, member) in members {
                if key == CONDITION {
                    if let Some(name) = member.as_str() {
                        if !named.contains(&name) {
                            named.push(name);
                        }
                    }
                }
                conditions_named_in(member, depth + 1, named);
            }
        }
        _ => {}
    }
}

/// How a chain of conditions that comes back to one still being resolved is refused: the two
/// conditions the closing edge runs between, worded as the service words it — fixed text around
/// the pair, which is the offending pair of the template the request carried, and no closing
/// period.
fn circular_condition_dependency(from: &str, to: &str) -> String {
    format!("Template format error: Found circular condition dependency between {from} and {to}")
}

// ---------------------------------------------------------------------------
// Export names: what an output's `Export.Name` may be computed from
// ---------------------------------------------------------------------------

/// `Some(message)` for an output whose `Export.Name` is computed from something an export name
/// may not depend on, naming the output that declared it.
///
/// An export name is the handle OTHER stacks import a value by, so CloudFormation fixes it
/// from the template, the parameter values in force and the stack's own pseudo parameters
/// alone: "the Name field of Export must not depend on any resources, imported values, or
/// Fn::GetAZs". A `Ref` to a declared RESOURCE, any `Fn::GetAtt` (whose first argument names
/// nothing but a resource), an `Fn::ImportValue` and an `Fn::GetAZs` are each such a
/// dependency, however deeply the name's expression nests one — while an `Fn::Sub` or an
/// `Fn::Join` over parameters and pseudo parameters is a name CloudFormation can fix, so those
/// are left alone.
///
/// The output reported is the FIRST one the body declares ([`super::declaration_order`]),
/// which is where its author reads it.
fn export_name_refusal(body: &str, template: &Template) -> Option<String> {
    let resources: BTreeSet<&str> = template
        .resources
        .iter()
        .map(|resource| resource.logical_id.as_str())
        .collect();
    super::declaration_order::as_declared(
        body,
        super::declaration_order::OUTPUTS,
        &template.outputs,
        |output| output.key.as_str(),
    )
    .into_iter()
    .find(|output| {
        output
            .export_name
            .as_ref()
            .is_some_and(|name| reads_the_deployment(name, &resources, 0))
    })
    .map(|output| malformed_export_name(&output.key))
}

/// `Some(message)` for an output declaring no `Value` at all.
///
/// "Value (required): The value of the property returned by the `DescribeStacks` operation" —
/// an output IS the value it publishes, so a declaration stating none declares no output, which
/// the template format refuses in words of its own: FIXED text naming the member rather than the
/// declaration, exactly as the service words it. A member stated EMPTY states no value object
/// either.
fn output_value_required_refusal(document: &Value) -> Option<String> {
    let outputs = document.get(OUTPUTS)?.as_object()?;
    outputs
        .values()
        .any(|declaration| matches!(declaration.get(VALUE), None | Some(Value::Null)))
        .then(|| OUTPUT_VALUE_REQUIRED.to_string())
}

/// The member of an output declaration that states the value it publishes.
const VALUE: &str = "Value";

/// How an output declaring none is refused. FIXED text, as the service words it: nothing of the
/// template reaches it, and it ends no sentence.
const OUTPUT_VALUE_REQUIRED: &str =
    "Template format error: Every Outputs member must contain a Value object";

/// `Some(message)` for an output whose `Export` states no `Name`, naming that output.
///
/// "Export: the name of the resource output to be exported for a cross-stack reference" — the
/// name IS the handle other stacks import the value by, so an export stating none publishes
/// nothing under any name, and the declaration is refused rather than accepted and then
/// exported namelessly.
///
/// The output reported is the FIRST one the body declares ([`super::declaration_order`]), which
/// is where its author reads it; the declarations are read from the document rather than from
/// the parsed outputs, because an export stating no name is exactly what the parsed output
/// cannot tell from one declaring no export at all.
fn export_name_required_refusal(deployed: &str, document: &Value) -> Option<String> {
    let outputs = document.get(OUTPUTS)?.as_object()?;
    let declared =
        super::declaration_order::section_keys(deployed, super::declaration_order::OUTPUTS);
    let position: BTreeMap<&str, usize> = declared
        .iter()
        .enumerate()
        .map(|(at, key)| (key.as_str(), at))
        .collect();
    let mut keys: Vec<&String> = outputs.keys().collect();
    // Stable, so an output whose declaration order is not known keeps its place after the ones
    // whose is.
    keys.sort_by_key(|key| position.get(key.as_str()).copied().unwrap_or(usize::MAX));
    keys.into_iter()
        .find(|key| outputs.get(*key).is_some_and(states_a_nameless_export))
        .map(|key| export_name_required(key.as_str()))
}

/// Whether one output declaration states an `Export` naming nothing: an export stated as
/// something other than a mapping, or as one carrying no `Name` member at all.
fn states_a_nameless_export(declaration: &Value) -> bool {
    let Some(export) = declaration.get(EXPORT) else {
        return false;
    };
    matches!(export.get(NAME), None | Some(Value::Null))
}

/// The output member that publishes its value for other stacks to import.
const EXPORT: &str = "Export";

/// `Some(message)` for an output whose `Export.Name` carries a character an export name may
/// not, naming that output.
///
/// An export name is the handle other stacks import a value by, and the handle is spelled from
/// a fixed alphabet: "the Name field of every Export member must be specified and consist only
/// of alphanumeric characters, colons, or hyphens", which is the rule the refusal itself
/// states. A name stated EMPTY states no handle either, so it is refused the same way.
///
/// Only a name the DOCUMENT fixes is read — a `Name` stated as text; one an expression computes
/// is held to what it may read by [`export_name_refusal`]. The output reported is the FIRST one
/// the body declares ([`super::declaration_order`]), which is where its author reads it.
fn export_name_characters_refusal(deployed: &str, template: &Template) -> Option<String> {
    super::declaration_order::as_declared(
        deployed,
        super::declaration_order::OUTPUTS,
        &template.outputs,
        |output| output.key.as_str(),
    )
    .into_iter()
    .find(|output| {
        output
            .export_name
            .as_ref()
            .and_then(Value::as_str)
            .is_some_and(|name| !spelled_as_an_export_name(name))
    })
    .map(|output| export_name_characters(&output.key))
}

/// Whether one export name is spelled from the alphabet an export name is spelled from.
fn spelled_as_an_export_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == ':' || character == '-')
}

/// How an output whose export name is spelled with anything else is refused: the OUTPUT is
/// named — that is the declaration whose author has to change it — followed by the clause
/// stating what every export name has to be, as the service words it.
fn export_name_characters(key: &str) -> String {
    format!(
        "Template format error: Output {key} is malformed. The Name field of every Export \
         member must be specified and consist only of alphanumeric characters, colons, or \
         hyphens."
    )
}

/// The most characters an export name may carry, which its own refusal states.
const EXPORT_NAME_MAX_CHARS: usize = 256;

/// `Some(message)` for an output whose `Export.Name` is longer than an export name may be,
/// naming that output.
///
/// Read the same way the alphabet rule reads it ([`export_name_characters_refusal`]): only a
/// name the document fixes is measured, and the output reported is the first the body declares.
fn export_name_length_refusal(deployed: &str, template: &Template) -> Option<String> {
    super::declaration_order::as_declared(
        deployed,
        super::declaration_order::OUTPUTS,
        &template.outputs,
        |output| output.key.as_str(),
    )
    .into_iter()
    .find(|output| {
        output
            .export_name
            .as_ref()
            .and_then(Value::as_str)
            .is_some_and(|name| name.chars().count() > EXPORT_NAME_MAX_CHARS)
    })
    .map(|output| export_name_too_long(&output.key))
}

/// How an output whose export name is longer than that is refused: the OUTPUT is named, then
/// the clause stating the bound, as the service words it.
fn export_name_too_long(key: &str) -> String {
    format!(
        "Template format error: Output {key} is malformed. The Name field of every Export \
         member must not be longer than {EXPORT_NAME_MAX_CHARS} characters."
    )
}

/// The member of it that states the name they import it by.
const NAME: &str = "Name";

/// How an output whose export names nothing is refused: the OUTPUT is named — that is the
/// declaration whose author has to change it — followed by the clause stating what every export
/// has to carry, as the service words it.
fn export_name_required(key: &str) -> String {
    format!(
        "Template format error: Output {key} is malformed. The Name field of every Export \
         member is required."
    )
}

/// How an output whose `Export.Name` depends on one of them is refused: the OUTPUT is named —
/// that is the declaration whose author has to change it — followed by the clause stating what
/// such a name may not read, as the service words it.
fn malformed_export_name(key: &str) -> String {
    format!(
        "Template format error: Output {key} is malformed.  The Name field of Export must not \
         depend on any resources, imported values, or Fn::GetAZs."
    )
}

/// `Some(message)` for an `Outputs` section publishing the same export NAME twice or more,
/// naming each name it declares more than once.
///
/// An export name is the single handle other stacks import a value by — "the Name value can't
/// use Ref or GetAtt functions" and it must be unique — so two outputs publishing under one
/// name publish no determinate value under it: the template is refused rather than deployed
/// with one of the two silently winning the export.
///
/// Only the names the DOCUMENT fixes are compared, a `Name` stated as text: a name an
/// expression computes is held to what it may read by [`export_name_refusal`], and two such
/// expressions are not shown to collide by the document alone. The names are reported in the
/// order the body declares the outputs that publish them
/// ([`super::declaration_order`]), which is where their author reads them.
///
/// A rule about what the DEPLOYMENT would publish rather than about the document's own
/// declarations, so only a body submitted for deployment is held to it.
fn duplicate_export_name_refusal(deployed: &str, template: &Template) -> Option<String> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut duplicated: Vec<&str> = Vec::new();
    for output in super::declaration_order::as_declared(
        deployed,
        super::declaration_order::OUTPUTS,
        &template.outputs,
        |output| output.key.as_str(),
    ) {
        let Some(name) = output.export_name.as_ref().and_then(Value::as_str) else {
            continue;
        };
        if !seen.insert(name) && !duplicated.contains(&name) {
            duplicated.push(name);
        }
    }
    (!duplicated.is_empty()).then(|| duplicate_export_names(&duplicated))
}

/// How a template publishing one export name twice is refused: the SECTION is named — the
/// collision is between its declarations rather than inside one of them — then the names it
/// declares more than once, and the sentence stating what each export needs, as the service
/// words it.
fn duplicate_export_names(names: &[&str]) -> String {
    format!(
        "Template format error: The Outputs section contains duplicate Export names: [{}]. \
         Specify a unique name for each export.",
        names.join(", ")
    )
}

/// `Some(message)` for an output whose `Value` is stated as something no string can be read
/// from.
///
/// "Value (required): The value of the property returned by the `DescribeStacks` operation" —
/// an output's value is TEXT, which is what the operation that reports it returns, so a value
/// stated as a list or as a mapping that is no intrinsic function states no value of that
/// output. A scalar states the text it spells, and a function stands for the text it returns.
///
/// FIXED text naming the member rather than the output, exactly as the service words it: the
/// rule is about the `Value` field every output declares.
fn output_value_refusal(template: &Template) -> Option<String> {
    template
        .outputs
        .iter()
        .any(|output| !well_stated_output_value(&output.value))
        .then(|| OUTPUT_VALUE_NOT_A_STRING.to_string())
}

/// Whether one output's `Value` is stated as something a string can be read from: a scalar, or
/// an intrinsic function which returns one — "the Value field of every Outputs member must
/// evaluate to a String", so a function whose value is a LIST
/// ([`LIST_VALUED_FUNCTIONS`]) states no value of an output, while one that JOINS such a list
/// into text does. A member stated EMPTY states no value rather than a malformed one, as an
/// empty section does ([`template::section_map`]).
fn well_stated_output_value(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => true,
        Value::Object(members) => {
            string_typed(value)
                && !members
                    .keys()
                    .next()
                    .is_some_and(|name| LIST_VALUED_FUNCTIONS.contains(&name.as_str()))
        }
        Value::Array(_) => false,
    }
}

/// The intrinsic functions whose value is a LIST rather than text: "Fn::GetAZs returns an array
/// of Availability Zones", "Fn::Cidr returns an array of CIDR address blocks" and "Fn::Split
/// splits a string into a list of string values".
const LIST_VALUED_FUNCTIONS: [&str; 3] = [template::FN_GET_AZS, FN_CIDR, FN_SPLIT];

/// How an output whose `Value` is stated as something else is refused. FIXED text, as the
/// service words it: nothing of the template reaches it.
const OUTPUT_VALUE_NOT_A_STRING: &str =
    "Template format error: The Value field of every Outputs member must evaluate to a String.";

/// `Some(message)` for an `Fn::ImportValue` whose own argument is computed from something it may
/// not depend on, wherever in the deployed document the function stands.
///
/// The argument of an `Fn::ImportValue` is the export NAME it imports by, and CloudFormation
/// resolves it before anything of this stack exists: "you can't use the short form of
/// Fn::ImportValue... the value must not depend on any resources, imported values, or
/// Fn::GetAZs". So a name computed from a resource of the same template, from another import or
/// from the Region's Availability Zones is refused — the same dependency class an output's
/// `Export.Name` may not read ([`reads_the_deployment`], the one place that class lives), in
/// words of this function's own.
fn import_value_refusal(template: &Template) -> Option<String> {
    let resources: BTreeSet<&str> = template
        .resources
        .iter()
        .map(|resource| resource.logical_id.as_str())
        .collect();
    sections(template).find_map(|(_, node)| import_argument_in(&node, &resources, 0))
}

/// [`import_value_refusal`] over one node.
fn import_argument_in(
    node: &Value,
    resources: &BTreeSet<&str>,
    depth: usize,
) -> Option<String> {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return None;
    }
    match node {
        Value::Array(items) => items
            .iter()
            .find_map(|item| import_argument_in(item, resources, depth + 1)),
        Value::Object(members) => members.iter().find_map(|(key, member)| {
            if key == template::FN_IMPORT_VALUE && reads_the_deployment(member, resources, 0) {
                return Some(IMPORTED_NAME_DEPENDENCY.to_string());
            }
            import_argument_in(member, resources, depth + 1)
        }),
        _ => None,
    }
}

/// How an `Fn::ImportValue` whose argument reads one of them is refused. FIXED text, as the
/// service words it: the function is named and nothing of the template reaches it.
const IMPORTED_NAME_DEPENDENCY: &str =
    "Template error: the attribute in Fn::ImportValue must not depend on any resources, \
     imported values, or Fn::GetAZs";

/// Whether an expression reads something an export name may not depend on: a resource the
/// template declares, a value another stack exports, or the Availability Zones of a Region.
fn reads_the_deployment(node: &Value, resources: &BTreeSet<&str>, depth: usize) -> bool {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return false;
    }
    match node {
        Value::Array(items) => items
            .iter()
            .any(|item| reads_the_deployment(item, resources, depth + 1)),
        Value::Object(members) => members.iter().any(|(key, member)| {
            let reads = match key.as_str() {
                // "Fn::GetAtt returns the value of an attribute from a resource in the
                // template", and the other two read what no template states at all.
                template::FN_GET_ATT | template::FN_IMPORT_VALUE | template::FN_GET_AZS => true,
                // "Ref returns the value of the specified parameter or resource": only a
                // name the template declares a RESOURCE under is a dependency on one.
                "Ref" => member
                    .as_str()
                    .is_some_and(|name| resources.contains(name)),
                // An `Fn::Sub` variable names what a `Ref` names (`${Name}`) or what an
                // `Fn::GetAtt` reads (`${Name.Attribute}`), so it is read the same way. What
                // the substitution's own variable map supplies is read below, as any other
                // node of the expression is.
                "Fn::Sub" => substitution_reads_a_resource(member, resources),
                _ => false,
            };
            reads || reads_the_deployment(member, resources, depth + 1)
        }),
        _ => false,
    }
}

/// Whether one `Fn::Sub`'s source string reads a resource: a `${Name.Attribute}` reference, or
/// a `${Name}` naming a declared resource, that the substitution's own variable map does not
/// supply.
fn substitution_reads_a_resource(argument: &Value, resources: &BTreeSet<&str>) -> bool {
    let (source, variables) = match argument {
        Value::String(source) => (source.as_str(), None),
        Value::Array(parts) => match parts.first().and_then(Value::as_str) {
            Some(source) => (source, parts.get(1).and_then(Value::as_object)),
            None => return false,
        },
        _ => return false,
    };
    template::substitution_names(source)
        .into_iter()
        .any(|(name, path)| {
            !supplied(variables, &name, path.as_deref())
                && (path.is_some() || resources.contains(name.as_str()))
        })
}

// ---------------------------------------------------------------------------
// Mappings: the lookups a template's `Fn::FindInMap`s really make
// ---------------------------------------------------------------------------

/// `Some(message)` for an `Fn::FindInMap` whose keys the `Mappings` section does not carry
/// and that names no `DefaultValue` to fall back to.
///
/// Only a lookup whose three keys the DOCUMENT decides is checked: a key an expression
/// supplies (a `Ref` to a parameter) is one the request decides, and a lookup nested inside
/// another is resolved here so the outer one can be checked too.
fn mapping_refusal(template: &Template, resolved: &Resolution<'_>) -> Option<String> {
    sections(template)
        .find_map(|(_, node)| mapping_in(&node, &template.mappings, resolved, 0))
}

/// [`mapping_refusal`] over one node.
fn mapping_in(
    node: &Value,
    mappings: &Value,
    resolved: &Resolution<'_>,
    depth: usize,
) -> Option<String> {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return None;
    }
    match node {
        Value::Array(items) => items
            .iter()
            .find_map(|item| mapping_in(item, mappings, resolved, depth + 1)),
        Value::Object(members) => {
            for (key, member) in members {
                if key == template::FN_FIND_IN_MAP {
                    if let Some(message) = lookup_refusal(member, mappings, resolved, depth) {
                        return Some(message);
                    }
                }
                if let Some(message) = mapping_in(member, mappings, resolved, depth + 1) {
                    return Some(message);
                }
            }
            None
        }
        _ => None,
    }
}

/// `Some(message)` when ONE `Fn::FindInMap`'s lookup misses and it carries no default.
///
/// The miss is diagnosed where it happens: a lookup naming a map the `Mappings` section does
/// not declare at all is reported for that MAP — the section is where its author has to add
/// it — while one whose map is declared but whose keys that map does not carry is reported
/// for the lookup it made.
fn lookup_refusal(
    argument: &Value,
    mappings: &Value,
    resolved: &Resolution<'_>,
    depth: usize,
) -> Option<String> {
    let keys = argument.as_array()?;
    if keys.len() < 3 {
        // Its arity is reported by the rule that owns arity.
        return None;
    }
    let map = static_text(&keys[0], mappings, resolved, depth)?;
    let top = static_text(&keys[1], mappings, resolved, depth)?;
    let second = static_text(&keys[2], mappings, resolved, depth)?;
    if found_in(mappings, &map, &top, &second).is_some() || carries_default(keys) {
        return None;
    }
    if mappings.get(map.as_str()).is_none() {
        return Some(mapping_not_present(&map));
    }
    Some(format!(
        "Template error: Unable to get mapping for {map}::{top}::{second}"
    ))
}

/// How a lookup into a map the template does not declare is refused: the map it named, taken
/// from the intrinsic, inside fixed text naming the section that would have to declare it.
fn mapping_not_present(map: &str) -> String {
    format!(
        "Template error: Mapping named '{map}' is not present in the 'Mappings' section of \
         template."
    )
}

/// Whether an `Fn::FindInMap`'s arguments name a `DefaultValue` for the lookup to fall back
/// to: "the value to be returned if the key is not found".
fn carries_default(keys: &[Value]) -> bool {
    keys.get(3)
        .and_then(|options| options.get(template::FIND_IN_MAP_DEFAULT_VALUE))
        .is_some()
}

/// The value a `Mappings` lookup finds, or `None` when the section carries no such entry.
fn found_in<'a>(mappings: &'a Value, map: &str, top: &str, second: &str) -> Option<&'a Value> {
    let found = mappings.get(map)?.get(top)?.get(second)?;
    (!found.is_null()).then_some(found)
}

/// The text a scalar template value spells, and nothing for a value that is not one.
fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

/// The text an `Fn::FindInMap` key spells, where the TEMPLATE and the REQUEST decide it: a
/// literal, a `Ref` whose value this request fixes, or another `Fn::FindInMap` whose own
/// lookup resolves. `None` for a key something else decides, which this check has nothing
/// to say about.
fn static_text(
    value: &Value,
    mappings: &Value,
    resolved: &Resolution<'_>,
    depth: usize,
) -> Option<String> {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return None;
    }
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Object(members) if members.len() == 1 => {
            let (name, argument) = members.iter().next()?;
            match name.as_str() {
                "Ref" => resolved.value_of(argument.as_str()?),
                template::FN_FIND_IN_MAP => {
                    let keys = argument.as_array()?;
                    if keys.len() < 3 {
                        return None;
                    }
                    let map = static_text(&keys[0], mappings, resolved, depth + 1)?;
                    let top = static_text(&keys[1], mappings, resolved, depth + 1)?;
                    let second = static_text(&keys[2], mappings, resolved, depth + 1)?;
                    match found_in(mappings, &map, &top, &second).and_then(scalar_text) {
                        Some(found) => Some(found),
                        None => keys
                            .get(3)
                            .and_then(|options| {
                                options.get(template::FIND_IN_MAP_DEFAULT_VALUE)
                            })
                            .and_then(|default| {
                                static_text(default, mappings, resolved, depth + 1)
                            }),
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Fn::Select: the element a selection really reads
// ---------------------------------------------------------------------------

/// The function that reads ONE element out of a list, as a template names it.
const FN_SELECT: &str = "Fn::Select";

/// The function that makes a list out of one string, whose length a selection can be read
/// off.
const FN_SPLIT: &str = "Fn::Split";

/// How a selection past the end of its list is refused: "Fn::Select returns a single object
/// from a list of objects by index", and an index no element stands at selects nothing.
///
/// Fixed text — the function's name, the two spaces after it, and the rest of the sentence —
/// around one variable part: the index the template asked for, taken from the template.
///
/// ONE wording site for the class: the pass below refuses a selection the SUBMITTED document
/// and the request already decide, and the deployment reports this same sentence for one only
/// the account's own state decides ([`super::template::zone_selection_failure`]).
pub(crate) fn cannot_select_nonexistent_value(index: usize) -> String {
    format!("Template error: Fn::Select  cannot select nonexistent value at index {index}")
}

/// `Some(message)` for an `Fn::Select` that reads past the END of the list it selects from,
/// where the template and the request fix both the index and that list's length.
///
/// Only a selection the DOCUMENT and the REQUEST decide is checked, exactly as the `Mappings`
/// lookups are: an index or a list an expression this rule cannot resolve supplies is left to
/// the deployment, and so is a selection inside an `Fn::If`, whose branch a condition chooses
/// and whose unselected half is never evaluated at all ([`selection_in`]).
fn selection_refusal(template: &Template, resolved: &Resolution<'_>) -> Option<String> {
    sections(template).find_map(|(_, node)| selection_in(&node, template, resolved, 0))
}

/// [`selection_refusal`] over one node.
///
/// An `Fn::If` node is not walked INTO: which of its two values the deployment evaluates is
/// the condition's to decide, and a selection in the half it does not choose is no part of the
/// document that deploys — so such a selection is left to the deployment rather than refused
/// here.
fn selection_in(
    node: &Value,
    template: &Template,
    resolved: &Resolution<'_>,
    depth: usize,
) -> Option<String> {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return None;
    }
    match node {
        Value::Array(items) => items
            .iter()
            .find_map(|item| selection_in(item, template, resolved, depth + 1)),
        Value::Object(members) => {
            if members.len() == 1 && members.contains_key(template::FN_IF) {
                return None;
            }
            for (key, member) in members {
                if key == FN_SELECT {
                    if let Some(message) =
                        selected_index_refusal(member, template, resolved, depth)
                    {
                        return Some(message);
                    }
                }
                if let Some(message) = selection_in(member, template, resolved, depth + 1) {
                    return Some(message);
                }
            }
            None
        }
        _ => None,
    }
}

/// `Some(message)` when ONE `Fn::Select` names an index past the end of its list.
///
/// `None` for anything this rule does not decide: an argument that is not the documented
/// `[index, [objects]]` pair (its arity is reported by the rule that owns arity), an index that
/// is no non-negative whole number (which selects no element at all, and is that function's own
/// rule), and a list whose length neither the document nor the request fixes
/// ([`selected_list_length`]).
fn selected_index_refusal(
    argument: &Value,
    template: &Template,
    resolved: &Resolution<'_>,
    depth: usize,
) -> Option<String> {
    let [index, values] = match argument.as_array()?.as_slice() {
        [index, values] => [index, values],
        _ => return None,
    };
    let index: usize = static_text(index, &template.mappings, resolved, depth)?
        .trim()
        .parse()
        .ok()?;
    let length = selected_list_length(values, template, resolved, depth)?;
    (index >= length).then(|| cannot_select_nonexistent_value(index))
}

/// How many elements the list an `Fn::Select` reads from HAS, where the template and the
/// request fix that, and `None` for a list something else decides.
///
/// The lists a selection's length can be read off are the ones the document states and the
/// ones the documented list-valued functions produce: a literal array, an `Fn::Split` whose
/// delimiter and source both resolve, the Availability Zones of a Region `Fn::GetAZs` lists
/// (the one table this tree keeps them in, [`template::availability_zones`]), a `Ref` to a
/// parameter declared with a LIST type (whose value in force is "an array of literal strings
/// that are separated by commas"), and a `Mappings` entry that is itself a list ("the value
/// can be a String or a List of Strings").
fn selected_list_length(
    value: &Value,
    template: &Template,
    resolved: &Resolution<'_>,
    depth: usize,
) -> Option<usize> {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return None;
    }
    match value {
        Value::Array(items) => Some(items.len()),
        Value::Object(members) if members.len() == 1 => {
            let (name, argument) = members.iter().next()?;
            match name.as_str() {
                // "Fn::Split splits a string into a list of string values": [delimiter,
                // string]. An empty delimiter splits nothing.
                FN_SPLIT => {
                    let parts = argument.as_array()?;
                    let [delimiter, source] = match parts.as_slice() {
                        [delimiter, source] => [delimiter, source],
                        _ => return None,
                    };
                    let delimiter =
                        static_text(delimiter, &template.mappings, resolved, depth + 1)?;
                    let source = static_text(source, &template.mappings, resolved, depth + 1)?;
                    (!delimiter.is_empty())
                        .then(|| source.split(delimiter.as_str()).count())
                }
                // "Fn::GetAZs returns an array that lists Availability Zones for a specified
                // Region … you can specify "" (empty string) … to get all Availability Zones
                // for the Region the stack is created in."
                template::FN_GET_AZS => {
                    let requested = if argument.is_null() {
                        String::new()
                    } else {
                        static_text(argument, &template.mappings, resolved, depth + 1)?
                    };
                    let region = if requested.is_empty() {
                        resolved.region
                    } else {
                        requested.as_str()
                    };
                    Some(template::availability_zones(region).len())
                }
                // A `Ref` to a parameter declared with a list type resolves to that list.
                "Ref" => {
                    let name = argument.as_str()?;
                    let declared = template
                        .parameters
                        .iter()
                        .find(|parameter| parameter.key == name)?;
                    if !template::is_list_type(declared.declared_type.as_deref()) {
                        return None;
                    }
                    Some(resolved.value_of(name)?.split(',').count())
                }
                // "The value can be a String or a List of Strings", and a list-valued entry
                // is what a selection reads an element out of.
                template::FN_FIND_IN_MAP => {
                    let keys = argument.as_array()?;
                    if keys.len() < 3 {
                        return None;
                    }
                    let map = static_text(&keys[0], &template.mappings, resolved, depth + 1)?;
                    let top = static_text(&keys[1], &template.mappings, resolved, depth + 1)?;
                    let second = static_text(&keys[2], &template.mappings, resolved, depth + 1)?;
                    found_in(&template.mappings, &map, &top, &second)?
                        .as_array()
                        .map(Vec::len)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Dependency cycles
// ---------------------------------------------------------------------------

/// `Some(message)` when the declared resources depend on each other in a cycle, naming the
/// resources that form it: no creation order satisfies such a template, so CloudFormation
/// refuses it instead of creating a resource whose references cannot be resolved.
///
/// The members are listed in the order the resource INDEX yields them
/// ([`as_the_index_yields_them`]) — a cycle has no first member of its own, every one of
/// them being reached from every other, so the list is not the chain the walk happened to
/// take. Everything that decides it comes from the request, namely its logical ids, so one
/// body is refused with one list on every run and whatever order the relation was walked
/// in. The order a body DECLARES its resources in decides nothing here, and is not
/// available to this rule anyway: a template is read into a document whose object members
/// are sorted ([`super::template::document`]), so the declarations' own order is gone
/// before any rule sees them.
fn cycle_refusal(template: &Template) -> Option<String> {
    let dependencies = template::direct_dependencies(template);
    let cycle = cycle_through(&dependencies)?;
    Some(format!(
        "Circular dependency between resources: [{}]",
        as_the_index_yields_them(&cycle).join(", ")
    ))
}

/// How many slots the index that orders the list holds.
///
/// A resource graph is keyed by logical id, and the list is walked off that index slot by
/// slot. Sixteen slots is the width recorded refusals are consistent with, and the width
/// such an index keeps for a cycle of the size one template may declare.
const INDEX_SLOTS: u32 = 16;

/// One cycle's logical ids as the refusal lists them: in the order the index they are keyed
/// by hands them out, which is by slot ([`index_slot`]) rather than by id.
///
/// Recorded behaviour, and NOT the ids' own sort order: one recorded refusal lists its pair
/// of ids ascending and another lists its pair descending, and both are the order an index
/// keyed by those ids' hashes walks them in. Two ids that share a slot are listed in id
/// order, the one tie-break the request does not decide — the order they were keyed in is
/// the body's declaration order, which no rule here can see.
fn as_the_index_yields_them(cycle: &[String]) -> Vec<String> {
    let mut listed = cycle.to_vec();
    listed.sort_by(|left, right| {
        index_slot(left)
            .cmp(&index_slot(right))
            .then_with(|| left.cmp(right))
    });
    listed
}

/// The slot the index puts one logical id in: its hash mixed with its own high half — an
/// index spreads the high bits down before it masks, or two ids differing only above the
/// mask would land in one slot — and then masked to the slot count.
fn index_slot(logical_id: &str) -> u32 {
    let hash = id_hash(logical_id);
    (hash ^ (hash >> 16)) & (INDEX_SLOTS - 1)
}

/// The hash a logical id is keyed by: every UTF-16 code unit of it folded into the running
/// value times 31, wrapping at 32 bits — the hash the service's own index keys a string by,
/// so the same id lands in the same slot here as there.
fn id_hash(logical_id: &str) -> u32 {
    logical_id.encode_utf16().fold(0u32, |hash, unit| {
        hash.wrapping_mul(31).wrapping_add(u32::from(unit))
    })
}

/// The resources of one cycle in the dependency relation, each followed by the resource it
/// depends on, or `None` for a relation that has none.
///
/// Walked from each resource in logical-id order, so one template yields one answer; which
/// resources this hands back is what the refusal names, and the order they are LISTED in is
/// [`as_the_index_yields_them`]'s.
fn cycle_through(dependencies: &BTreeMap<String, BTreeSet<String>>) -> Option<Vec<String>> {
    let mut settled: BTreeSet<&str> = BTreeSet::new();
    for start in dependencies.keys() {
        let mut path: Vec<&str> = Vec::new();
        if let Some(cycle) = walk(start, dependencies, &mut settled, &mut path) {
            return Some(cycle);
        }
    }
    None
}

/// Depth-first walk from `logical_id`, reporting the cycle it closes.
///
/// `settled` holds the resources already walked with no cycle under them, so the whole
/// relation is walked once however many resources point at the same one; `path` is the
/// chain being walked, which is what a cycle is read off. The recursion is bounded by the
/// resources one template may declare ([`super::template::MAX_RESOURCES_PER_TEMPLATE`]),
/// which the quota rule refuses a body past before anything reads it.
fn walk<'a>(
    logical_id: &'a str,
    dependencies: &'a BTreeMap<String, BTreeSet<String>>,
    settled: &mut BTreeSet<&'a str>,
    path: &mut Vec<&'a str>,
) -> Option<Vec<String>> {
    if let Some(position) = path.iter().position(|walked| *walked == logical_id) {
        return Some(path[position..].iter().map(|id| (*id).to_string()).collect());
    }
    if settled.contains(logical_id) {
        return None;
    }
    path.push(logical_id);
    if let Some(needs) = dependencies.get(logical_id) {
        for dependency in needs {
            if let Some(cycle) = walk(dependency, dependencies, settled, path) {
                return Some(cycle);
            }
        }
    }
    path.pop();
    settled.insert(logical_id);
    None
}

// ---------------------------------------------------------------------------
// The sections every rule above walks
// ---------------------------------------------------------------------------

/// The sections of a read template that carry expressions, each with the name the refusals
/// report it by: every resource's declaration WITHOUT its `Metadata` ("the Metadata
/// attribute ... CloudFormation does not evaluate intrinsic functions in it"), every
/// output's value and export name, and the `Conditions` section.
fn sections(template: &Template) -> impl Iterator<Item = (&'static str, Value)> + '_ {
    let resources = template
        .resources
        .iter()
        .map(|resource| (RESOURCES, evaluated_declaration(&resource.declaration)));
    let outputs = template.outputs.iter().flat_map(|output| {
        [
            Some((OUTPUTS, output.value.clone())),
            output.export_name.clone().map(|name| (OUTPUTS, name)),
        ]
    });
    resources
        .chain(outputs.flatten())
        .chain([(CONDITIONS, template.conditions.clone())])
}

/// One resource's declaration as the rules above read it: everything but `Metadata`, which
/// is the one resource attribute whose contents CloudFormation does not evaluate, so a key
/// or an object inside it that merely LOOKS like an intrinsic is no declaration about this
/// template.
fn evaluated_declaration(declaration: &Value) -> Value {
    let Some(members) = declaration.as_object() else {
        return declaration.clone();
    };
    Value::Object(
        members
            .iter()
            .filter(|(key, _)| key.as_str() != METADATA)
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

/// The resource attribute CloudFormation evaluates nothing in.
const METADATA: &str = "Metadata";

// ---------------------------------------------------------------------------
// The `Rules` section
// ---------------------------------------------------------------------------

/// The template member that declares the rules a deployment's parameter values are
/// asserted against.
const RULES: &str = "Rules";

/// `Some(reason)` for a template a request may SUBMIT but whose deployment cannot be
/// carried out, worded as the failure that deployment records.
///
/// Three rules answer here rather than refusing the request, because none is a question
/// about the request's own shape:
///
/// * a `Rules` assertion the parameter values in force do not satisfy ([`rules_failure`]);
/// * an `Fn::ForEach` in a section the declared transform does not define it for — the
///   template is well-formed and the loop IS one of that transform's functions, so what
///   fails is the transform's own application;
/// * a document the SAM macro cannot process ([`super::sam::transform_failure`]) — the same
///   case: a transform either processes a template or fails on it, and its failure is the
///   deployment's, not the request's.
///
/// The operation that reads a failure here answers its caller normally and then ends the
/// operation it opened in the service's failure state, which for a create is followed by the
/// rollback that create's `OnFailure` asks for.
pub fn deployment_failure(body: &str, parameters: &BTreeMap<String, String>) -> Option<String> {
    deployment_refusal(body, parameters).map(|refusal| refusal.reason)
}

/// The same verdict with WHICH of the three stages reached it, for a caller that reports a
/// failure differently per stage: the Serverless MACRO's refusal is a failure of PERFORMING a
/// macro over the document, so the operation that read it reports the macro's diagnostic where
/// that stage's failures are reported ([`super::StoredStack::fail_transition_on_template`]),
/// while a directive CloudFormation itself refuses where it stands, and an assertion over the
/// parameter values, are its own refusals of the deployment.
///
/// One evaluation answers both, so the flag and the reason can never come from different
/// stages, and the caller-sized document is read once.
pub fn deployment_refusal(
    body: &str,
    parameters: &BTreeMap<String, String>,
) -> Option<DeploymentRefusal> {
    if let Some(reason) = for_each_placement_failure(body) {
        return Some(DeploymentRefusal {
            reason,
            by_the_macro: false,
        });
    }
    if let Some(reason) = super::sam::transform_failure(body) {
        return Some(DeploymentRefusal {
            reason,
            by_the_macro: true,
        });
    }
    rules_failure(body, parameters).map(|reason| DeploymentRefusal {
        reason,
        by_the_macro: false,
    })
}

/// Why a deployment cannot be carried out: the failure it records, and whether the MACRO is
/// what refused the document ([`deployment_refusal`]).
#[derive(Debug, Clone)]
pub struct DeploymentRefusal {
    pub reason: String,
    pub by_the_macro: bool,
}

/// `Some(reason)` for an `Fn::ForEach` the declared transform cannot apply where it stands.
fn for_each_placement_failure(body: &str) -> Option<String> {
    let document = template::document(body)?;
    let sections = document.as_object()?;
    sections.iter().find_map(|(section, node)| {
        (!FOR_EACH_SECTIONS.contains(&section.as_str()) && holds_for_each(node, 0))
            .then(for_each_not_supported)
    })
}

/// Whether a subtree carries an `Fn::ForEach` loop.
fn holds_for_each(node: &Value, depth: usize) -> bool {
    if depth > template::MAX_TEMPLATE_DEPTH {
        return false;
    }
    match node {
        Value::Array(items) => items.iter().any(|item| holds_for_each(item, depth + 1)),
        Value::Object(members) => members.iter().any(|(key, member)| {
            key.starts_with(template::FOR_EACH_PREFIX) || holds_for_each(member, depth + 1)
        }),
        _ => false,
    }
}

/// `Some(reason)` when a `Rules` assertion does not hold for the parameter values a
/// deployment runs with, worded as the failure that deployment records.
///
/// "Rules ... validates a parameter or a combination of parameters passed to a template
/// during a stack creation or stack update": the assertions are checked against the VALUES
/// in force, so this is a property of the deployment rather than of the request — the stack
/// operation that reads a failure here fails and rolls back, with the rule's own
/// `AssertDescription` as the reason the caller is told.
///
/// The sentence is the fixed text, the `AssertDescription` character for character, and this
/// service's own sentence end: the description is the SUBMITTER's text and is reproduced as it
/// was written, so one that ends in its own punctuation keeps it and the period terminating
/// CloudFormation's sentence lands after it. That is what leaves room for the rollback clause
/// to follow without re-punctuating anything ([`super::rollback_requested`]).
///
/// An assertion this service cannot evaluate from the parameters alone holds: a rule is a
/// guard on the values, and nothing here fails a deployment over an expression it did not
/// understand.
pub fn rules_failure(body: &str, parameters: &BTreeMap<String, String>) -> Option<String> {
    let document = template::document(body)?;
    let rules = document.get(RULES)?.as_object()?;
    for (_name, rule) in rules {
        // "RuleCondition (optional): Determines when a rule takes effect."
        let applies = match rule.get("RuleCondition") {
            Some(condition) => assertion_holds(condition, parameters, 0).unwrap_or(false),
            None => true,
        };
        if !applies {
            continue;
        }
        let Some(assertions) = rule.get("Assertions").and_then(Value::as_array) else {
            continue;
        };
        for assertion in assertions {
            let Some(assert) = assertion.get("Assert") else {
                continue;
            };
            if assertion_holds(assert, parameters, 0) == Some(false) {
                let description = assertion
                    .get("AssertDescription")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                return Some(format!(
                    "Parameter validation failed: assertion error: {description}."
                ));
            }
        }
    }
    None
}

/// Whether one rule expression holds for the parameter values in force, or `None` for one
/// this service cannot evaluate from those values alone.
///
/// The rule functions are the documented ones that read nothing but the parameters:
/// `Fn::Equals`, `Fn::Not`, `Fn::And`, `Fn::Or`, `Fn::Contains`, `Fn::EachMemberEquals` and
/// `Fn::EachMemberIn`. The ones that read the account's own resources (`Fn::RefAll`,
/// `Fn::ValueOf`, `Fn::ValueOfAll`) are not evaluated here, so an assertion using one is
/// not one this service judges.
fn assertion_holds(
    expression: &Value,
    parameters: &BTreeMap<String, String>,
    depth: usize,
) -> Option<bool> {
    if depth > template::MAX_INTRINSIC_DEPTH {
        return None;
    }
    if let Some(flag) = expression.as_bool() {
        return Some(flag);
    }
    let members = expression.as_object()?;
    if members.len() != 1 {
        return None;
    }
    let (name, argument) = members.iter().next()?;
    let arguments = argument.as_array();
    match name.as_str() {
        "Fn::Equals" => {
            let arguments = arguments?;
            if arguments.len() != 2 {
                return None;
            }
            let left = rule_value(&arguments[0], parameters, depth)?;
            let right = rule_value(&arguments[1], parameters, depth)?;
            Some(left == right)
        }
        "Fn::Not" => {
            let arguments = arguments?;
            if arguments.len() != 1 {
                return None;
            }
            Some(!assertion_holds(&arguments[0], parameters, depth + 1)?)
        }
        "Fn::And" | "Fn::Or" => {
            let arguments = arguments?;
            let all = name == "Fn::And";
            let mut holds = all;
            for argument in arguments {
                let evaluated = assertion_holds(argument, parameters, depth + 1)?;
                holds = if all {
                    holds && evaluated
                } else {
                    holds || evaluated
                };
            }
            Some(holds)
        }
        // "Fn::Contains: Returns true if a specified string matches at least one value in
        // a list": [list_of_strings, value]. The candidates are indexed once, so the
        // comparison is logarithmic in the list rather than a scan per member.
        "Fn::Contains" => {
            let arguments = arguments?;
            if arguments.len() != 2 {
                return None;
            }
            let candidates: BTreeSet<String> =
                rule_values(&arguments[0], parameters, depth)?.into_iter().collect();
            let value = rule_value(&arguments[1], parameters, depth)?;
            Some(candidates.contains(&value))
        }
        // "Fn::EachMemberEquals: Returns true if a specified string matches all values in
        // a list": [list_of_strings, value].
        "Fn::EachMemberEquals" => {
            let arguments = arguments?;
            if arguments.len() != 2 {
                return None;
            }
            let members = rule_values(&arguments[0], parameters, depth)?;
            let value = rule_value(&arguments[1], parameters, depth)?;
            Some(members.iter().all(|member| *member == value))
        }
        // "Fn::EachMemberIn: Returns true if each member in a list of strings matches at
        // least one value in a second list of strings":
        // [strings_to_check, strings_to_match]. The second list is indexed once, so the
        // work is the sum of the two lengths rather than their product.
        "Fn::EachMemberIn" => {
            let arguments = arguments?;
            if arguments.len() != 2 {
                return None;
            }
            let checked = rule_values(&arguments[0], parameters, depth)?;
            let against: BTreeSet<String> =
                rule_values(&arguments[1], parameters, depth)?.into_iter().collect();
            Some(checked.iter().all(|member| against.contains(member)))
        }
        _ => None,
    }
}

/// One value a rule expression compares: a literal, or a `Ref` to a parameter the
/// deployment carries a value for.
fn rule_value(
    value: &Value,
    parameters: &BTreeMap<String, String>,
    depth: usize,
) -> Option<String> {
    if depth > template::MAX_INTRINSIC_DEPTH {
        return None;
    }
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Object(members) if members.len() == 1 => {
            let (name, argument) = members.iter().next()?;
            (name == "Ref")
                .then(|| parameters.get(argument.as_str()?).cloned())
                .flatten()
        }
        _ => None,
    }
}

/// The list of values a rule expression reads: a literal list, or a `Ref` to a parameter
/// whose value is "an array of literal strings that are separated by commas".
///
/// `None` for a list past [`super::template::MAX_RESOLVED_LIST_LEN`], the bound every list
/// this service resolves is held to: both the list's LENGTH and the request-supplied text it
/// is split from are the caller's to choose, so the split is stopped at the bound rather
/// than materialising as many strings as a body holds commas — and an assertion over a list
/// past it is one this service does not judge.
fn rule_values(
    value: &Value,
    parameters: &BTreeMap<String, String>,
    depth: usize,
) -> Option<Vec<String>> {
    if depth > template::MAX_INTRINSIC_DEPTH {
        return None;
    }
    match value {
        Value::Array(items) => {
            if items.len() > template::MAX_RESOLVED_LIST_LEN {
                return None;
            }
            items
                .iter()
                .map(|item| rule_value(item, parameters, depth + 1))
                .collect()
        }
        other => {
            let text = rule_value(other, parameters, depth + 1)?;
            // One past the bound is enough to know it is past it, so nothing larger is
            // ever built.
            let items: Vec<String> = text
                .split(',')
                .take(template::MAX_RESOLVED_LIST_LEN + 1)
                .map(|item| item.trim().to_string())
                .collect();
            (items.len() <= template::MAX_RESOLVED_LIST_LEN).then_some(items)
        }
    }
}
