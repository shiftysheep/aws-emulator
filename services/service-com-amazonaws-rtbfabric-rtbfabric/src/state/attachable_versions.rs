// SPDX-License-Identifier: CC0-1.0

//! Which module version a flow may attach, and what settings it may attach it
//! with — the one application of the rule every write that fills a link's flows
//! is held to.
//!
//! A flow's module names the version it attaches by ARN
//! (`smithy_query(query="shape", shape="FlowModule")`), and the member states the
//! requirement on it: the version "must be ACTIVE and available to you (see
//! ListAvailableModuleVersions)", while a version that is already in the link's
//! flows may be KEPT after it is deprecated — "but you can't give it a higher
//! share of traffic". Its two sibling members are stated against the SAME
//! version: `selectedActions` is "chosen from the version's
//! configurableActions", required where the version exposes more than one and
//! omitted where it exposes none, and `configurationValues` is validated
//! "against the version's configurationSchema", a value that fails it being
//! rejected with `ValidationException`.
//!
//! So a stated configuration is resolved against the ONE catalog the module
//! reads answer from ([`super::modules`]) — a version no read of the catalog
//! reports is a version nothing can attach — and the comparison lives here once
//! rather than in the handler, beside the records it is checked against: what a
//! link may attach is a property of the link and of the catalog, not of the
//! operation that fills it, exactly as the bound on how MANY modules it may hold
//! is ([`super::flow_modules`]).
//!
//! Every check is made BEFORE anything is written, so a configuration that
//! fails it leaves the link's flows as they were. The work is bounded by the
//! model's own limits on the request, which the centralized request walk applies
//! before any handler runs: a configuration holds at most one flow, a pipeline
//! at most 8 modules in at most 8 phases, and one module's `ConfigurationValues`
//! at most 10240 characters.

use ::serde_json::Value;

use crate::ops::types::{Flow, FlowModule, FlowPipeline};

use super::{find_available_module, AvailableModuleVersion, MODULE_VERSION_STATUS_ACTIVE};

/// The share of a flow's requests a module runs on when the configuration states
/// none: "The percentage of the flow's requests that the module runs on. […] The
/// default is 100." (`smithy_query(query="shape", shape="FlowModule")`,
/// `activationPercentage`).
const FULL_ACTIVATION: f32 = 100.0;

/// Every module of every pipeline the configuration `flows` states, in the order
/// it states them.
///
/// Whichever shape a pipeline has: a sequential pipeline runs the modules it
/// lists, and a phased one runs the modules of each of its phases, so what the
/// link would hold is the modules of all of them together. The one walk of a
/// stated configuration, so the rule below and the bound on how many modules a
/// link may hold ([`super::modules_in_flows`]) count the same modules.
pub fn stated_modules(flows: &[Flow]) -> impl Iterator<Item = &FlowModule> {
    flows
        .iter()
        .flat_map(|flow| -> Box<dyn Iterator<Item = &FlowModule> + '_> {
            match &flow.pipeline {
                FlowPipeline::Sequential(pipeline) => Box::new(pipeline.modules.iter()),
                FlowPipeline::Phased(pipeline) => Box::new(
                    pipeline
                        .phases
                        .iter()
                        .flat_map(|phase| phase.modules.iter()),
                ),
            }
        })
}

/// `Ok(())` when every module of the stated configuration `stated` attaches a
/// version the catalog reports as attachable, with settings that version admits;
/// otherwise the words the refusal states.
///
/// `held` is the configuration the link holds now, which is what decides the one
/// case a version in a terminal status may still be attached in: a version that
/// is ALREADY in the link's flows is kept, at no greater share of the flow's
/// traffic than it already holds.
pub fn refuse_unattachable_modules(stated: &[Flow], held: &[Flow]) -> Result<(), String> {
    for module in stated_modules(stated) {
        let arn = module.module_version_arn.as_str();
        let Some(version) = catalog_version(arn) else {
            return Err(unavailable_message(&module.name, arn));
        };
        if version.status != MODULE_VERSION_STATUS_ACTIVE {
            refuse_unkeepable_version(module, version, held)?;
        }
        refuse_unselectable_actions(module, version)?;
        refuse_unsatisfied_configuration(module, version)?;
    }
    Ok(())
}

/// The catalog version a `ModuleVersionArn` names, or `None` when no read of the
/// catalog reports one: a module the catalog does not hold, a version it does not
/// hold, and a version in a status its readers do not report are the same answer
/// here, exactly as they are for the two module reads that resolve a version
/// ([`AvailableModule::listed_version`](super::AvailableModule::listed_version)).
///
/// The ARN's Region field is not part of the lookup: this emulator holds ONE
/// catalog and every module read answers from it whichever Region the caller
/// addressed, so a version is the same version under either Region's ARN.
fn catalog_version(arn: &str) -> Option<&'static AvailableModuleVersion> {
    let (module_id, version) = arn_resource(arn)?;
    find_available_module(module_id).and_then(|module| module.listed_version(version))
}

/// The module and the version a `ModuleVersionArn` names, read off its fields:
/// `arn:<partition>:rtbfabric:<region>::modules/<moduleId>/versions/<version>`,
/// with an EMPTY account field, since "a module's ARN doesn't carry its owner's
/// account" (`smithy_query(query="shape", shape="ModuleVersionArn")`).
///
/// The six fields come from the ONE parse of a caller-supplied ARN this project
/// holds (`::service_common::arn`), which `super::tagged_resource` reads this
/// service's other caller-supplied ARNs with: an ARN of another service's
/// namespace, or text that is no ARN at all, names no version here. The Region
/// field is the one field not compared: this emulator holds ONE catalog and
/// every module read answers from it whichever Region the caller addressed, so a
/// version is the same version under either Region's ARN.
///
/// Total: a string outside that shape names no version, and is answered for as a
/// version the catalog does not hold rather than panicking on a caller's string.
fn arn_resource(arn: &str) -> Option<(&str, &str)> {
    let parsed = ::service_common::arn::parse_of(arn, super::ARN_VENDOR)?;
    if !parsed.account.is_empty() || parsed.resource_type() != MODULE_RESOURCE_TYPE {
        return None;
    }
    let (module_id, version) = parsed
        .resource
        .strip_prefix(MODULE_RESOURCE_TYPE)?
        .strip_prefix('/')?
        .split_once(MODULE_VERSION_PATH)?;
    (!module_id.is_empty() && !version.is_empty()).then_some((module_id, version))
}

/// The type of resource a `ModuleVersionArn` names, as its resource field spells
/// it.
const MODULE_RESOURCE_TYPE: &str = "modules";

/// What separates the module from the version in that resource field.
const MODULE_VERSION_PATH: &str = "/versions/";

/// The one case a version in a status that is not `ACTIVE` may still be attached:
/// the link's flows already attach it, and the configuration does not give it a
/// higher share of the flow's traffic than it already holds.
fn refuse_unkeepable_version(
    module: &FlowModule,
    version: &AvailableModuleVersion,
    held: &[Flow],
) -> Result<(), String> {
    let arn = module.module_version_arn.as_str();
    let share_held = stated_modules(held)
        .filter(|kept| kept.module_version_arn == arn)
        .map(activation_share)
        .max_by(f32::total_cmp);
    let Some(share_held) = share_held else {
        return Err(not_attachable_message(&module.name, arn, version.status));
    };
    if activation_share(module) > share_held {
        return Err(higher_share_message(
            &module.name,
            arn,
            version.status,
            share_held,
        ));
    }
    Ok(())
}

/// The share of a flow's requests a module runs on, as the configuration states
/// it or as the member's documented default fills it ([`FULL_ACTIVATION`]).
fn activation_share(module: &FlowModule) -> f32 {
    module.activation_percentage.unwrap_or(FULL_ACTIVATION)
}

/// The capabilities a module may turn on are the version's own
/// `configurableActions`: a selection outside them is refused, a version
/// exposing more than one requires the selection, and a version exposing none
/// admits no selection at all.
fn refuse_unselectable_actions(
    module: &FlowModule,
    version: &AvailableModuleVersion,
) -> Result<(), String> {
    let arn = module.module_version_arn.as_str();
    let exposed = version.configurable_actions;
    // A selection of NO capability chooses none, exactly as stating no selection
    // at all does, so the two are held to the same rule rather than the empty
    // list passing a comparison it states nothing for.
    let selected = module
        .selected_actions
        .as_deref()
        .filter(|selected| !selected.is_empty());
    match selected {
        // A version exposing exactly one capability has it as the default, so a
        // configuration that states none attaches that one.
        None => {
            if exposed.len() > 1 {
                return Err(selection_required_message(&module.name, arn, exposed));
            }
        }
        Some(selected) => {
            if exposed.is_empty() {
                return Err(no_action_exposed_message(&module.name, arn));
            }
            if let Some(outside) = selected
                .iter()
                .find(|action| !exposed.contains(&action.as_str()))
            {
                return Err(unexposed_action_message(
                    &module.name,
                    arn,
                    outside,
                    exposed,
                ));
            }
        }
    }
    Ok(())
}

/// The parameters a module states have to satisfy the version's own
/// `configurationSchema`: a version carrying no schema takes no parameters, and
/// a stated value is a JSON document the schema is applied to.
fn refuse_unsatisfied_configuration(
    module: &FlowModule,
    version: &AvailableModuleVersion,
) -> Result<(), String> {
    let arn = module.module_version_arn.as_str();
    // A configuration that states no value asks for the version's own defaults,
    // which is what the member says to do where the schema is empty or fully
    // defaulted — so there is nothing to apply the schema to.
    let Some(stated) = module.configuration_values.as_deref() else {
        return Ok(());
    };
    let Some(schema) = version.configuration_schema else {
        return Err(no_configuration_message(&module.name, arn));
    };
    // "Module parameters as a JSON string" (`smithy_query(query="shape",
    // shape="ConfigurationValues")`): read by `serde_json`, which is total over
    // the caller's text and bounded in nesting by its own recursion limit, so a
    // malformed or deeply nested value is this refusal rather than a panic.
    let Ok(values) = ::serde_json::from_str::<Value>(stated) else {
        return Err(malformed_configuration_message(&module.name, arn));
    };
    match schema_violation(schema, &values) {
        None => Ok(()),
        Some(finding) => Err(violates_schema_message(&module.name, arn, &finding)),
    }
}

/// The dialect a version's `configurationSchema` is read under: "validated
/// against the version's configurationSchema (JSON Schema draft-07)"
/// (`smithy_query(query="shape", shape="ConfigurationValues")`). A schema that
/// declares a dialect of its own keeps it.
const CONFIGURATION_SCHEMA_DRAFT: ::boon::Draft = ::boon::Draft::V7;

/// What applying a version's schema to the stated parameters found, or `None`
/// when the parameters satisfy it.
///
/// The schema is the catalog's own text rather than anything a caller sends, so a
/// schema this evaluator cannot compile is a defect in the catalog and not a
/// refusal the caller earns: nothing is known about the parameters then, they are
/// taken as stated, and the catalog entry is reported in the log so the defect is
/// visible. That every schema the catalog holds DOES compile is pinned by
/// `every_catalog_schema_compiles` below, so the path is a guard rather than a
/// state this emulator ships in.
fn schema_violation(schema: &str, values: &Value) -> Option<String> {
    let (index, schemas) = compiled_schema(schema)?;
    let failed = schemas.validate(values, index).err()?;
    // A document can fail a schema in several places at once while the refusal
    // carries one text, so what is reported is the DEEPEST first finding: the
    // keyword applied to the most specific node, which is the one naming the
    // parameter a caller has to change.
    let mut leaf = &failed;
    while let Some(cause) = leaf.causes.first() {
        leaf = cause;
    }
    let node = leaf.instance_location.to_string();
    let node = if node.is_empty() {
        ROOT_NODE.to_string()
    } else {
        node
    };
    Some(format!("{} at {node}", finding(&leaf.kind)))
}

/// A version's `configurationSchema`, compiled: the compiled schema and the set
/// it was compiled into, which the evaluation borrows from. `None` for a schema
/// this evaluator cannot compile, which is reported as it is found.
fn compiled_schema(schema: &str) -> Option<(::boon::SchemaIndex, ::boon::Schemas)> {
    let mut compiler = ::boon::Compiler::new();
    // The only schema resource is the version's own document; see
    // [`NoSchemaResources`].
    compiler.use_loader(Box::new(NoSchemaResources));
    compiler.set_default_draft(CONFIGURATION_SCHEMA_DRAFT);
    let mut schemas = ::boon::Schemas::new();
    let compiled = ::serde_json::from_str(schema)
        .ok()
        .and_then(|document: Value| {
            compiler.add_resource(SCHEMA_RESOURCE_URL, document).ok()?;
            compiler.compile(SCHEMA_RESOURCE_URL, &mut schemas).ok()
        });
    match compiled {
        Some(compiled) => Some((compiled, schemas)),
        None => {
            ::tracing::warn!(
                "a module version's configurationSchema is not a schema this emulator can \
                 compile, so the configurationValues stated for that version are taken as sent"
            );
            None
        }
    }
}

/// What one error class of the evaluator's report says.
///
/// A declared type and a required property are the two classes a module's
/// parameters fail on with a wording of their own; every other class is reported
/// with the evaluator's own text, since a wording invented per keyword here would
/// be one no validator produced.
fn finding(kind: &::boon::ErrorKind) -> String {
    match kind {
        ::boon::ErrorKind::Type { got, want } => format!(
            "{got} found, {} expected",
            want.iter()
                .map(|allowed| allowed.to_string())
                .collect::<Vec<String>>()
                .join(" or ")
        ),
        ::boon::ErrorKind::Required { want } => match want.first() {
            Some(property) => format!("required property '{property}' not found"),
            None => kind.to_string(),
        },
        other => other.to_string(),
    }
}

/// The URL the version's schema is compiled as a resource under. The catalog's
/// schemas reference nothing outside themselves, so the one resource of a
/// compilation needs one identity and no caller-supplied text reaches it.
const SCHEMA_RESOURCE_URL: &str = "https://rtbfabric.amazonaws.com/configuration-schema";

/// The node a violation of the stated parameters as a WHOLE is reported at,
/// written as the root JSON pointer.
const ROOT_NODE: &str = "/";

/// The schema resources a compiled schema resolves a reference against: NOTHING
/// but the document the compilation was handed.
///
/// Registering this REPLACES the loader the compiler comes with, so a reference
/// the catalog's own document does not satisfy resolves to an error instead of
/// reaching the host's filesystem or network.
#[derive(Debug)]
struct NoSchemaResources;

impl ::boon::UrlLoader for NoSchemaResources {
    fn load(&self, _url: &str) -> Result<Value, Box<dyn ::std::error::Error>> {
        ::tracing::warn!(
            "a module version's configurationSchema references a schema resource outside its \
             own document, which this emulator resolves nothing for"
        );
        Err("this emulator resolves no schema resource outside the module version's own \
             configurationSchema"
            .into())
    }
}

/// The words the refusal states for a version no read of the catalog reports:
/// the flow module that stated it and the ARN it stated, both from the request,
/// and the read that answers what IS attachable.
fn unavailable_message(module_name: &str, arn: &str) -> String {
    format!(
        "the module version {arn} stated by flow module {module_name} is not available to you: \
         see ListAvailableModuleVersions for the versions you can attach"
    )
}

/// The words the refusal states for a version the catalog reports in a status
/// that can no longer be attached, on a link whose flows do not already attach
/// it: the status comes from the catalog, the rest from the request.
fn not_attachable_message(module_name: &str, arn: &str, status: &str) -> String {
    format!(
        "the module version {arn} stated by flow module {module_name} is {status} and can only \
         be kept where the link's flows already attach it: see ListAvailableModuleVersions for \
         an {MODULE_VERSION_STATUS_ACTIVE} version"
    )
}

/// The words the refusal states for a kept version the configuration gives a
/// higher share of the flow's traffic than it already holds: the share comes from
/// the link's own flows.
fn higher_share_message(module_name: &str, arn: &str, status: &str, share_held: f32) -> String {
    format!(
        "the module version {arn} stated by flow module {module_name} is {status} and cannot be \
         given a higher share of the flow's traffic than the activationPercentage of \
         {share_held} it already holds"
    )
}

/// The words the refusal states where the version exposes more than one
/// capability and the configuration chooses none of them.
fn selection_required_message(module_name: &str, arn: &str, exposed: &[&str]) -> String {
    format!(
        "selectedActions is required for flow module {module_name}: the module version {arn} \
         exposes the configurableActions {}",
        exposed.join(", ")
    )
}

/// The words the refusal states where the configuration chooses a capability the
/// version does not expose.
fn unexposed_action_message(
    module_name: &str,
    arn: &str,
    outside: &str,
    exposed: &[&str],
) -> String {
    format!(
        "selectedActions states {outside} for flow module {module_name}, which is not one of \
         the configurableActions {} the module version {arn} exposes",
        exposed.join(", ")
    )
}

/// The words the refusal states where the version exposes no capability at all
/// and the configuration chooses one.
fn no_action_exposed_message(module_name: &str, arn: &str) -> String {
    format!(
        "selectedActions must be omitted for flow module {module_name}: the module version \
         {arn} exposes no configurableAction"
    )
}

/// The words the refusal states where the version carries no schema and the
/// configuration states parameters for it.
fn no_configuration_message(module_name: &str, arn: &str) -> String {
    format!(
        "configurationValues must be omitted for flow module {module_name}: the module version \
         {arn} carries no configurationSchema"
    )
}

/// The words the refusal states where the stated parameters are not a JSON
/// document. The value itself is never echoed — a caller learns WHICH module's
/// parameters were refused, not their own text back.
fn malformed_configuration_message(module_name: &str, arn: &str) -> String {
    format!(
        "configurationValues stated for flow module {module_name} is not a JSON document, so it \
         cannot be validated against the configurationSchema of the module version {arn}"
    )
}

/// The words the refusal states where the stated parameters do not satisfy the
/// version's schema: the finding about the violating node, as the evaluator words
/// it, and the node it was found at.
fn violates_schema_message(module_name: &str, arn: &str, finding: &str) -> String {
    format!(
        "configurationValues stated for flow module {module_name} does not satisfy the \
         configurationSchema of the module version {arn}: {finding}"
    )
}

#[cfg(test)]
mod tests {
    use ::serde_json::{json, Value};

    use super::{
        arn_resource, compiled_schema, refuse_unattachable_modules,
        refuse_unsatisfied_configuration, stated_modules, FULL_ACTIVATION,
        MODULE_VERSION_STATUS_ACTIVE,
    };
    use crate::ops::types::{
        Flow, FlowModule, FlowPhase, FlowPipeline, PhasedPipeline, SequentialPipeline,
    };
    use crate::state::{
        find_available_module, listed_modules, AvailableModule, AvailableModuleVersion,
        MODULE_VERSION_STATUS_DEPRECATED,
    };

    /// The Region a stated ARN names. A module belongs to no account and this
    /// emulator holds one catalog, so the Region is the caller's own.
    const REGION: &str = "us-west-2";

    /// The ARN of `version` of `module`, as the modelled `ModuleVersionArn`
    /// spells it.
    fn arn(module_id: &str, version: &str) -> String {
        format!("arn:aws:rtbfabric:{REGION}::modules/{module_id}/versions/{version}")
    }

    /// The first catalog module holding a version in `status`, and that version.
    fn catalog_entry(status: &str) -> (&'static AvailableModule, &'static AvailableModuleVersion) {
        listed_modules()
            .into_iter()
            .find_map(|module| {
                module
                    .listed_versions()
                    .into_iter()
                    .find(|version| version.status == status)
                    .map(|version| (module, version))
            })
            .unwrap_or_else(|| panic!("the catalog holds a {status} version"))
    }

    /// A catalog module version carrying a `configurationSchema`, and its module.
    fn with_schema() -> (&'static AvailableModule, &'static AvailableModuleVersion) {
        listed_modules()
            .into_iter()
            .find_map(|module| {
                module
                    .listed_versions()
                    .into_iter()
                    .find(|version| {
                        version.status == MODULE_VERSION_STATUS_ACTIVE
                            && version.configuration_schema.is_some()
                    })
                    .map(|version| (module, version))
            })
            .expect("the catalog holds an attachable version carrying a configurationSchema")
    }

    /// A flow module attaching `module_version_arn`, with no setting beyond it.
    fn module(name: &str, module_version_arn: &str) -> FlowModule {
        FlowModule {
            name: name.to_string(),
            module_version_arn: module_version_arn.to_string(),
            ..FlowModule::default()
        }
    }

    /// A configuration of one flow whose pipeline runs `modules` in list order.
    fn sequential(modules: Vec<FlowModule>) -> Vec<Flow> {
        vec![Flow {
            name: "Main".to_string(),
            pipeline: FlowPipeline::Sequential(SequentialPipeline { modules }),
        }]
    }

    /// A configuration of one flow whose phases each run one of `modules`.
    fn phased(modules: Vec<FlowModule>) -> Vec<Flow> {
        vec![Flow {
            name: "Main".to_string(),
            pipeline: FlowPipeline::Phased(PhasedPipeline {
                phases: modules
                    .into_iter()
                    .map(|module| FlowPhase {
                        modules: vec![module],
                    })
                    .collect(),
            }),
        }]
    }

    /// Every version the catalog reports is attachable where the configuration
    /// chooses the capabilities that version exposes, and a version no read of
    /// the catalog reports is refused — whichever shape of pipeline states it.
    ///
    /// The rows are the catalog's own entries rather than one example: each
    /// `ACTIVE` version of each module, stated with the capabilities it exposes,
    /// beside a module the catalog does not hold and a version the module does
    /// not hold.
    #[test]
    fn only_a_version_the_catalog_reports_attachable_is_attached() {
        for module_entry in listed_modules() {
            for version in module_entry.listed_versions() {
                let stated = arn(module_entry.module_id, version.version);
                let mut attached = module("Main", &stated);
                attached.selected_actions = Some(
                    version
                        .configurable_actions
                        .iter()
                        .map(|action| (*action).to_string())
                        .collect(),
                );
                let case = format!("{}@{}", module_entry.module_id, version.version);
                let answered = refuse_unattachable_modules(&sequential(vec![attached]), &[]);
                if version.status == MODULE_VERSION_STATUS_ACTIVE {
                    assert_eq!(
                        answered,
                        Ok(()),
                        "case {case:?}: expected an {MODULE_VERSION_STATUS_ACTIVE} version of a \
                         catalog module to be attachable, got {answered:?}"
                    );
                } else {
                    assert!(
                        answered.is_err(),
                        "case {case:?}: expected a {} version to be refused on a link whose \
                         flows do not attach it, got {answered:?}",
                        version.status
                    );
                }
            }
        }

        let held = listed_modules()
            .first()
            .expect("the catalog holds a module")
            .module_id;
        // Each row is a version a configuration states that no read of the
        // catalog reports: an unheld module, an unheld version of a held module,
        // an ARN whose resource field names neither, and the empty text.
        for (case, stated) in [
            ("a module the catalog does not hold", arn("module-nosuch", "9.9.9")),
            ("a version the module does not hold", arn(held, "9.9.9")),
            ("an ARN naming no version at all", "arn:aws:rtbfabric:us-west-2::modules".to_string()),
            ("no ARN at all", String::new()),
        ] {
            let refused = refuse_unattachable_modules(&sequential(vec![module("Main", &stated)]), &[]);
            assert!(
                refused.is_err(),
                "case {case:?}: expected {stated:?} to be refused, got {refused:?}"
            );
            let phased_refusal =
                refuse_unattachable_modules(&phased(vec![module("Main", &stated)]), &[]);
            assert_eq!(
                phased_refusal, refused,
                "case {case:?}: expected a phased pipeline to be held to the same rule, got \
                 {phased_refusal:?}"
            );
        }
    }

    /// A version the catalog reports in a terminal status is kept where the
    /// link's flows already attach it, and only at no greater share of the flow's
    /// traffic than it already holds.
    #[test]
    fn a_deprecated_version_is_kept_but_not_given_a_higher_share() {
        let (module_entry, deprecated) = catalog_entry(MODULE_VERSION_STATUS_DEPRECATED);
        let stated = arn(module_entry.module_id, deprecated.version);
        let keep = |share: Option<f32>| {
            let mut kept = module("Main", &stated);
            kept.activation_percentage = share;
            kept.selected_actions = Some(
                deprecated
                    .configurable_actions
                    .iter()
                    .map(|action| (*action).to_string())
                    .collect(),
            );
            sequential(vec![kept])
        };

        // Each row is the share the link's flows already hold the version at and
        // the share the change states for it, with whether the change is taken:
        // the member's default fills an unstated share with the whole of the
        // flow's traffic ([`FULL_ACTIVATION`]).
        for (case, held, next, accepted) in [
            ("the same share", Some(25.0), Some(25.0), true),
            ("a lower share", Some(25.0), Some(10.0), true),
            ("a higher share", Some(25.0), Some(60.0), false),
            ("the whole of the traffic, as held", None, None, true),
            ("a share below the default it held", None, Some(1.0), true),
            (
                "the default, above the share it held",
                Some(FULL_ACTIVATION - 1.0),
                None,
                false,
            ),
        ] {
            let answered = refuse_unattachable_modules(&keep(next), &keep(held));
            assert_eq!(
                answered.is_ok(),
                accepted,
                "case {case:?}: expected a {MODULE_VERSION_STATUS_DEPRECATED} version held at \
                 {held:?} and stated at {next:?} to be {}, got {answered:?}",
                if accepted { "kept" } else { "refused" }
            );
        }

        // The same version on a link whose flows attach ANOTHER version of the
        // same module is not a kept version.
        let other = module_entry
            .listed_versions()
            .into_iter()
            .find(|version| version.version != deprecated.version)
            .expect("the module holds another listed version");
        let elsewhere = sequential(vec![module(
            "Main",
            &arn(module_entry.module_id, other.version),
        )]);
        let refused = refuse_unattachable_modules(&keep(None), &elsewhere);
        assert!(
            refused.is_err(),
            "expected a {MODULE_VERSION_STATUS_DEPRECATED} version the link's flows do not \
             attach to be refused, got {refused:?}"
        );
    }

    /// The capabilities a module turns on are the version's own: a selection
    /// outside them is refused, a version exposing more than one requires the
    /// selection, and a version exposing exactly one takes it as the default.
    #[test]
    fn selected_actions_are_chosen_from_the_versions_configurable_actions() {
        for module_entry in listed_modules() {
            for version in module_entry
                .listed_versions()
                .into_iter()
                .filter(|version| version.status == MODULE_VERSION_STATUS_ACTIVE)
            {
                let stated = arn(module_entry.module_id, version.version);
                let case = format!("{}@{}", module_entry.module_id, version.version);
                let attach = |selected: Option<Vec<String>>| {
                    let mut attached = module("Main", &stated);
                    attached.selected_actions = selected;
                    refuse_unattachable_modules(&sequential(vec![attached]), &[])
                };

                let exposed: Vec<String> = version
                    .configurable_actions
                    .iter()
                    .map(|action| (*action).to_string())
                    .collect();
                assert_eq!(
                    attach(Some(exposed.clone())),
                    Ok(()),
                    "case {case:?}: expected every configurableAction the version exposes to be \
                     selectable"
                );
                for action in &exposed {
                    assert_eq!(
                        attach(Some(vec![action.clone()])),
                        Ok(()),
                        "case {case:?}: expected the configurableAction {action:?} to be \
                         selectable on its own"
                    );
                }

                // A capability of the modelled `ConfigurableAction` enum
                // (`smithy_query(query="shape", shape="ConfigurableAction")`)
                // that this version does not expose.
                let unexposed = ["FILTER", "ENRICH_REQUEST_EXT", "ENRICH_REQUEST_HEADERS", "OBSERVE"]
                    .into_iter()
                    .find(|action| !version.configurable_actions.contains(action));
                if let Some(unexposed) = unexposed {
                    let refused = attach(Some(vec![unexposed.to_string()]));
                    assert!(
                        refused.is_err(),
                        "case {case:?}: expected the unexposed capability {unexposed:?} to be \
                         refused, got {refused:?}"
                    );
                }

                let stated_none = attach(None);
                let stated_empty = attach(Some(Vec::new()));
                assert_eq!(
                    stated_empty, stated_none,
                    "case {case:?}: expected a selection of no capability to be held to the \
                     same rule as stating none, got {stated_empty:?} against {stated_none:?}"
                );
                if version.configurable_actions.len() > 1 {
                    assert!(
                        stated_none.is_err(),
                        "case {case:?}: expected a version exposing {} capabilities to require \
                         selectedActions, got {stated_none:?}",
                        version.configurable_actions.len()
                    );
                } else {
                    assert_eq!(
                        stated_none,
                        Ok(()),
                        "case {case:?}: expected the one capability the version exposes to be \
                         the default"
                    );
                }
            }
        }
    }

    /// The parameters a module states are validated against the version's own
    /// schema: a document the schema admits is attached, one it does not is
    /// refused, text that is no JSON document at all is refused, and a version
    /// carrying no schema takes no parameters.
    #[test]
    fn configuration_values_are_validated_against_the_versions_schema() {
        let (module_entry, version) = with_schema();
        let stated = arn(module_entry.module_id, version.version);
        let schema = version
            .configuration_schema
            .expect("the version carries a configurationSchema");
        let attach = |values: Option<&str>| {
            let mut attached = module("Main", &stated);
            attached.selected_actions = Some(
                version
                    .configurable_actions
                    .iter()
                    .map(|action| (*action).to_string())
                    .collect(),
            );
            attached.configuration_values = values.map(str::to_string);
            refuse_unattachable_modules(&sequential(vec![attached]), &[])
        };

        // The rows are documents the catalog's own schema admits and documents it
        // does not, read off that schema: it is an object of named properties,
        // each of a declared type, admitting no property it does not name.
        let document = ::serde_json::from_str::<Value>(schema)
            .expect("the catalog's configurationSchema is a JSON document");
        let named = document["properties"]
            .as_object()
            .and_then(|properties| properties.keys().next().cloned())
            .expect("the schema names a property");
        let (admitted, mistyped) = admitted_and_mistyped(&document["properties"][&named]);
        // A schema requiring a property of its own is not satisfied by a document
        // stating none, so what the empty object earns is read off the schema too.
        let requires_nothing = document.get("required").is_none();
        for (case, values, accepted) in [
            ("no parameters at all", None, true),
            ("the empty object", Some("{}".to_string()), requires_nothing),
            (
                "a value of the type the schema declares for the named property",
                Some(format!(r#"{{"{named}":{admitted}}}"#)),
                true,
            ),
            (
                "a value of another type for the named property",
                Some(format!(r#"{{"{named}":{mistyped}}}"#)),
                false,
            ),
            (
                "a property the schema does not name",
                Some(r#"{"nosuchProperty":true}"#.to_string()),
                false,
            ),
            (
                "an array where the schema declares an object",
                Some("[]".to_string()),
                false,
            ),
            ("text that is no JSON document", Some("{".to_string()), false),
        ] {
            let answered = attach(values.as_deref());
            assert_eq!(
                answered.is_ok(),
                accepted,
                "case {case:?}: expected {values:?} to be {}, got {answered:?}",
                if accepted { "attached" } else { "refused" }
            );
        }

        // A version carrying no schema takes no parameters at all. Every entry
        // of the published catalog carries one, so the rule is stated against a
        // version RECORD carrying none rather than against a catalog entry.
        let bare = AvailableModuleVersion {
            version: "1.0.0",
            status: MODULE_VERSION_STATUS_ACTIVE,
            permissions: &["FILTER"],
            configurable_actions: &[],
            configuration_schema: None,
            release_notes: None,
            created_at: 0,
            updated_at: 0,
        };
        let mut stated_none = module("Main", &stated);
        assert_eq!(
            refuse_unsatisfied_configuration(&stated_none, &bare),
            Ok(()),
            "expected a version carrying no configurationSchema to be attachable with no \
             parameters"
        );
        stated_none.configuration_values = Some("{}".to_string());
        let refused = refuse_unsatisfied_configuration(&stated_none, &bare);
        assert!(
            refused.is_err(),
            "expected parameters stated for a version carrying no configurationSchema to be \
             refused, got {refused:?}"
        );
    }

    /// A value the declared schema of one property admits, and one it does not.
    ///
    /// Read off the property's own declaration rather than written per module, so
    /// the rows hold for whatever the catalog publishes: the admitted value takes
    /// the declared type at the lowest bound the declaration states, and the
    /// mistyped one takes another type altogether. Where the declared type is a
    /// string, the filler is alphanumeric, which every pattern the catalog
    /// declares admits.
    fn admitted_and_mistyped(property: &Value) -> (Value, Value) {
        match property["type"].as_str().unwrap_or_default() {
            "array" => (json!(["example.com"]), json!("not-a-list")),
            "object" => (json!({}), json!("not-an-object")),
            "boolean" => (json!(true), json!("not-a-boolean")),
            "integer" | "number" => (
                json!(property["minimum"].as_i64().unwrap_or_default()),
                json!("not-a-number"),
            ),
            _ => {
                let shortest = property["minLength"].as_u64().unwrap_or(1).max(1);
                (
                    json!("a".repeat(usize::try_from(shortest).unwrap_or(1))),
                    json!(7),
                )
            }
        }
    }

    /// The resource field of a `ModuleVersionArn` names the module and the
    /// version, and nothing else resolves: the reading is total over a caller's
    /// text.
    #[test]
    fn an_arn_resolves_only_the_module_and_version_it_names() {
        let held = listed_modules()
            .first()
            .expect("the catalog holds a module")
            .module_id;
        // Each row is an ARN a configuration could state and what its resource
        // field names.
        for (case, stated, expected) in [
            (
                "a version of a catalog module",
                arn(held, "1.2.3"),
                Some((held, "1.2.3")),
            ),
            (
                "another Region's ARN of the same version",
                format!("arn:aws:rtbfabric:eu-west-1::modules/{held}/versions/1.2.3"),
                Some((held, "1.2.3")),
            ),
            (
                "a module ARN, which names no version",
                format!("arn:aws:rtbfabric:{REGION}::modules/{held}"),
                None,
            ),
            ("no ARN at all", String::new(), None),
            (
                "an ARN of another resource of this service",
                format!("arn:aws:rtbfabric:{REGION}:123456789012:gateway/rtb-gw-abc"),
                None,
            ),
            (
                "an ARN of another service's namespace",
                format!("arn:aws:rtbfabricx:{REGION}::modules/{held}/versions/1.2.3"),
                None,
            ),
            (
                "the same resource field carried by no ARN at all",
                format!("not-an-arn::modules/{held}/versions/1.2.3"),
                None,
            ),
            (
                "an account field, which a module's ARN does not carry",
                format!("arn:aws:rtbfabric:{REGION}:123456789012:modules/{held}/versions/1.2.3"),
                None,
            ),
            (
                "no partition at all",
                format!("arn::rtbfabric:{REGION}::modules/{held}/versions/1.2.3"),
                None,
            ),
            (
                "another partition's ARN of the same version",
                format!("arn:aws-us-gov:rtbfabric:{REGION}::modules/{held}/versions/1.2.3"),
                Some((held, "1.2.3")),
            ),
        ] {
            let read = arn_resource(&stated);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {stated:?} to name {expected:?}, got {read:?}"
            );
        }
        assert!(
            find_available_module(held).is_some(),
            "expected the catalog to resolve the module a row names"
        );
    }

    /// Every `configurationSchema` the catalog holds is a schema this evaluator
    /// compiles, so no version of it is validated by nothing.
    #[test]
    fn every_catalog_schema_compiles() {
        let mut compiled = 0_usize;
        for module_entry in listed_modules() {
            for version in module_entry.listed_versions() {
                let Some(schema) = version.configuration_schema else {
                    continue;
                };
                let case = format!("{}@{}", module_entry.module_id, version.version);
                assert!(
                    compiled_schema(schema).is_some(),
                    "case {case:?}: expected the version's configurationSchema to compile under \
                     the dialect the model names"
                );
                compiled += 1;
            }
        }
        assert!(
            compiled > 0,
            "expected the catalog to hold a version carrying a configurationSchema"
        );
    }

    /// Every module of a stated configuration is held to the rule, whichever
    /// pipeline states it: the walk reaches the modules of a sequential pipeline
    /// and of every phase of a phased one.
    #[test]
    fn every_module_of_every_pipeline_is_examined() {
        let (module_entry, version) = catalog_entry(MODULE_VERSION_STATUS_ACTIVE);
        let good = arn(module_entry.module_id, version.version);
        let bad = arn("module-nosuch", "9.9.9");
        let names = |flows: &[Flow]| -> Vec<String> {
            stated_modules(flows)
                .map(|module| module.name.clone())
                .collect()
        };

        let sequential_flows = sequential(vec![
            module("First", &good),
            module("Second", &good),
            module("Third", &bad),
        ]);
        assert_eq!(
            names(&sequential_flows),
            vec![
                "First".to_string(),
                "Second".to_string(),
                "Third".to_string()
            ],
            "expected the walk to reach every module of a sequential pipeline"
        );
        assert!(
            refuse_unattachable_modules(&sequential_flows, &[]).is_err(),
            "expected a configuration whose LAST module is unattachable to be refused"
        );

        let phased_flows = phased(vec![module("First", &bad), module("Second", &good)]);
        assert_eq!(
            names(&phased_flows),
            vec!["First".to_string(), "Second".to_string()],
            "expected the walk to reach the modules of every phase"
        );
        assert!(
            refuse_unattachable_modules(&phased_flows, &[]).is_err(),
            "expected a configuration whose FIRST phase is unattachable to be refused"
        );

        assert_eq!(
            refuse_unattachable_modules(&[], &[]),
            Ok(()),
            "expected a configuration of no flow at all to state no module to examine"
        );
    }
}
