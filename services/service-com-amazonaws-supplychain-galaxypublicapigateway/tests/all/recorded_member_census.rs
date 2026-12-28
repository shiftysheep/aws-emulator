// SPDX-License-Identifier: CC0-1.0

//! The census each hand-written wire module states, measured against the shapes that module
//! actually answers through and against the Smithy model ON DISK.
//!
//! THE RULE UNDER TEST: a wire module's header states how many members this service reports that
//! the on-disk model does not declare, and that number is the count of distinct member NAMES it
//! reports beyond the model across the modelled shapes the module writes — one name counted once,
//! however many of the module's shapes carry it.
//!
//! WHY THAT IS PINNED HERE. `#[smithy_macros::smithy(shape = ...)]` admits exactly the model's
//! member list, so a shape whose wire form carries a member the model omits has its member list,
//! its wire names and its positions written out by hand (`ops::types::flow_wire`,
//! `ops::types::instance_wire`, `ops::types::flow_execution_wire`). The header of such a module is
//! the census a later reader — or a model refresh that moves those members into place — works
//! from, and nothing fails when it drifts from the member list under it. This suite is what fails
//! instead.
//!
//! WHICH MEMBERS ARE BEYOND THE MODEL IS READ OFF THE MODEL, never restated here: a member the
//! model does not declare on the shape the schema names is exactly one the service reports beyond
//! it, so each row below names only a module and the schemas its shapes are answered through, and
//! the census and the namespacing are both measured from the model on disk and from those schemas.
//!
//! The rows span the class the rule generalises over: a module whose census is one member, one
//! whose census is two, and one whose census is four spread over several shapes and counted by
//! name rather than by occurrence; a reported member that is a scalar, a structure and a list; and
//! shapes that are wholly this service's, which the model declares no shape for and which
//! therefore contribute no census member at all.
//!
//! THE SECOND RULE UNDER TEST: a header states a property as its shape's ALONE only when that
//! property holds of exactly one of this crate's hand-written wire modules, and where more than
//! one module has it each of their headers names the others. Whether a module has the property is
//! measured from the model as well, so the rows for that rule span a module that has it and
//! states its census, and one that does not have it at all — `event_load_wire.rs`, which writes a
//! member list the model declares every entry of.

use std::collections::BTreeSet;

use aws_smithy_schema::Schema;
use serde_json::Value;
use service_com_amazonaws_supplychain_galaxypublicapigateway::ops::types::{
    event_load_wire, flow_execution_wire, flow_wire, instance_wire,
};

/// The model this crate is built from: the very file `smithy_macros::smithy_model!` reads, so what
/// is asserted here cannot disagree with what the crate compiled against.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json"
);

/// The directory the hand-written wire modules live in.
const TYPES_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/ops/types");

/// The namespace the model declares this service's own shapes in.
const SERVICE_NAMESPACE: &str = "com.amazonaws.supplychain";

/// The English numerals a census can be stated in, smallest first: the forms the wire-module
/// headers write their counts in (`flow_execution_wire.rs`, `instance_wire.rs`, `flow_wire.rs`
/// state "one", "two" and "four"), with the rest of the range a census could grow into.
const NUMERALS: [&str; 11] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
];

/// The phrase a wire-module header states its census with.
const CENSUS_PHRASE: &str = "such member";

/// The phrase a wire-module header claims a property as its shape's ALONE with; the clause naming
/// the property claimed follows it.
const UNIQUENESS_CLAIM: &str = "the one structure of this service whose WIRE form";

/// The wholly recorded shapes' schemas, held in a static each so a row can name them beside the
/// schema statics the modules declare for their modelled shapes.
static TRIGGER_OPTIONS_SCHEMA: &Schema = &flow_wire::DataIntegrationFlowTriggerOptions::SCHEMA;
static EXECUTION_ARGUMENTS_SCHEMA: &Schema =
    &flow_execution_wire::DataIntegrationFlowExecutionArguments::SCHEMA;

/// One wire module under test: its source file, which carries the census, and the schemas the
/// shapes it writes are answered through, which carry the member lists the census counts.
struct Case {
    /// The module's file name under `src/ops/types`.
    file: &'static str,
    /// Every schema the module declares, modelled and wholly recorded alike.
    schemas: Vec<&'static Schema>,
}

/// The modules that hand-write a shape whose wire form carries a member the model does not
/// declare, each with every schema it declares.
fn cases() -> Vec<Case> {
    vec![
        Case {
            file: "flow_wire.rs",
            schemas: vec![
                flow_wire::DATA_INTEGRATION_FLOW_SCHEMA,
                flow_wire::DATA_INTEGRATION_FLOW_SOURCE_WIRE_SCHEMA,
                flow_wire::DATA_INTEGRATION_FLOW_TARGET_WIRE_SCHEMA,
                flow_wire::DATA_INTEGRATION_FLOW_DATASET_SOURCE_WIRE_SCHEMA,
                flow_wire::DATA_INTEGRATION_FLOW_DATASET_TARGET_WIRE_SCHEMA,
                TRIGGER_OPTIONS_SCHEMA,
            ],
        },
        Case {
            file: "instance_wire.rs",
            schemas: vec![instance_wire::INSTANCE_SCHEMA],
        },
        Case {
            file: "flow_execution_wire.rs",
            schemas: vec![
                flow_execution_wire::DATA_INTEGRATION_FLOW_EXECUTION_WIRE_SCHEMA,
                EXECUTION_ARGUMENTS_SCHEMA,
            ],
        },
    ]
}

/// Every module in `src/ops/types` that hand-writes a shape's schema and codec because that
/// shape's wire form and the model's member list differ: the census modules, plus the one whose
/// difference is a member the model declares `@required` and the wire leaves out.
fn wire_modules() -> Vec<Case> {
    let mut modules = cases();
    modules.push(Case {
        file: "event_load_wire.rs",
        schemas: vec![event_load_wire::DATA_INTEGRATION_EVENT_DATASET_TARGET_DETAILS_SCHEMA],
    });
    modules
}

/// One property a hand-written wire module's shapes can have: the clause a header names it with
/// after [`UNIQUENESS_CLAIM`], and whether it holds of a module, measured from the model.
struct Property {
    /// The clause a header states the property with.
    clause: &'static str,
    /// Whether a module's shapes have the property.
    holds: fn(&Value, &Case) -> bool,
}

/// The property a wire-module header can state as its shape's alone and that is measurable from
/// the member lists the modules write: reporting a member the model does not declare.
fn properties() -> Vec<Property> {
    vec![Property {
        clause: "carries members the on-disk model does not declare",
        holds: |model, case| !reported_beyond_the_model(model, case).is_empty(),
    }]
}

/// The model, parsed.
fn model() -> Value {
    let text = std::fs::read_to_string(MODEL_PATH)
        .unwrap_or_else(|error| panic!("the model at {MODEL_PATH} must be readable: {error}"));
    serde_json::from_str(&text).expect("the model must parse as JSON")
}

/// The members the model declares on the service's `local` shape, or `None` when it declares no
/// such shape at all.
fn modelled_members(model: &Value, local: &str) -> Option<BTreeSet<String>> {
    let shape = model
        .get("shapes")
        .and_then(|shapes| shapes.get(format!("{SERVICE_NAMESPACE}#{local}")))?;
    Some(
        shape
            .get("members")
            .and_then(Value::as_object)
            .map(|members| members.keys().cloned().collect())
            .unwrap_or_default(),
    )
}

/// The wire names a schema's members carry, in the order the schema names them.
fn member_names(schema: &'static Schema) -> Vec<&'static str> {
    schema
        .members()
        .iter()
        .copied()
        .map(|member| {
            member
                .member_name()
                .expect("a struct member names a member")
        })
        .collect()
}

/// The module's own source text.
fn source(case: &Case) -> String {
    let path = format!("{TYPES_DIR}/{}", case.file);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("case {:?}: {path} must be readable: {error}", case.file))
}

/// The module header: the `//!` lines the file opens with, joined into one line of prose.
fn header(case: &Case) -> String {
    let text = source(case);
    let mut prose = String::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix("//!") {
            prose.push_str(rest.trim());
            prose.push(' ');
        } else if !(trimmed.is_empty() || trimmed.starts_with("//")) {
            break;
        }
    }
    prose
}

/// The census the module's header states: the numeral standing before the phrase it states the
/// count with.
fn stated_census(case: &Case) -> usize {
    let prose = header(case);
    let (before, _) = prose.split_once(CENSUS_PHRASE).unwrap_or_else(|| {
        panic!(
            "case {:?}: the module header must state its census as \"<numeral> {CENSUS_PHRASE}\", \
             got {prose:?}",
            case.file
        )
    });
    let numeral = before
        .split_whitespace()
        .next_back()
        .unwrap_or_else(|| panic!("case {:?}: nothing stands before {CENSUS_PHRASE:?}", case.file))
        .to_ascii_lowercase();
    NUMERALS
        .iter()
        .position(|candidate| *candidate == numeral)
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the census stated as one of {NUMERALS:?}, got {numeral:?}",
                case.file
            )
        })
}

/// The distinct member names the module reports beyond the model: on each MODELLED shape it
/// writes, the members the model does not declare on that shape. A shape the model declares
/// nothing of is wholly this service's and contributes none.
fn reported_beyond_the_model(model: &Value, case: &Case) -> BTreeSet<String> {
    let mut reported = BTreeSet::new();
    for schema in case.schemas.iter().copied() {
        let local = schema.shape_id().shape_name();
        let Some(modelled) = modelled_members(model, local) else {
            continue;
        };
        for name in member_names(schema) {
            if !modelled.contains(name) {
                reported.insert(name.to_string());
            }
        }
    }
    reported
}

/// The modules whose shapes have `property`, measured from the model.
fn holders_of<'a>(model: &Value, modules: &'a [Case], property: &Property) -> Vec<&'a str> {
    modules
        .iter()
        .filter(|case| (property.holds)(model, case))
        .map(|case| case.file)
        .collect()
}

/// The modules whose header claims `property` as its own shape's alone.
fn claimants_of<'a>(modules: &'a [Case], property: &Property) -> Vec<&'a str> {
    let claim = format!("{UNIQUENESS_CLAIM} {}", property.clause);
    modules
        .iter()
        .filter(|case| header(case).contains(&claim))
        .map(|case| case.file)
        .collect()
}

/// RULE: the census a wire module's header states is the number of distinct member names the
/// module reports beyond the model — so a module naming four such members states four, however
/// many of its shapes carry each name.
#[test]
fn the_stated_census_counts_every_member_name_reported_beyond_the_model() {
    let model = model();
    for case in cases() {
        let file = case.file;
        let reported = reported_beyond_the_model(&model, &case);
        let stated = stated_census(&case);
        assert_eq!(
            stated,
            reported.len(),
            "case {file:?}: the header states {stated} member(s) beyond the model, but the \
             module reports {} of them: {reported:?}",
            reported.len()
        );
    }
}

/// RULE: every member name a wire module reports beyond the model is named in the header that
/// counts them, so the census and the names under it agree on which members they are.
#[test]
fn every_member_reported_beyond_the_model_is_named_in_the_header() {
    let model = model();
    for case in cases() {
        let file = case.file;
        let prose = header(&case);
        for name in reported_beyond_the_model(&model, &case) {
            assert!(
                prose.contains(&format!("`{name}`")),
                "case {file:?}: member {name:?} is reported beyond the model, so expected the \
                 header to name it, got {prose:?}"
            );
        }
    }
}

/// RULE: a member a modelled shape carries beyond the model is named in a namespace of its own and
/// every member the model declares is named in the service's — so a member the model has STARTED
/// declaring fails here rather than going on being reported beyond it.
#[test]
fn a_member_beyond_the_model_is_named_outside_the_models_namespace() {
    let model = model();
    for case in cases() {
        let file = case.file;
        for schema in &case.schemas {
            let local = schema.shape_id().shape_name();
            let Some(modelled) = modelled_members(&model, local) else {
                // Wholly this service's: the model declares no shape of that name, so the shape
                // itself and every member of it are named outside the model's namespace.
                assert_ne!(
                    schema.shape_id().namespace(),
                    SERVICE_NAMESPACE,
                    "case {file:?}: the model declares no shape {SERVICE_NAMESPACE}#{local}, so \
                     expected it named outside {SERVICE_NAMESPACE:?}, got {:?}",
                    schema.shape_id().namespace()
                );
                for member in schema.members() {
                    let name = member.member_name().expect("a struct member names a member");
                    assert_ne!(
                        member.shape_id().namespace(),
                        SERVICE_NAMESPACE,
                        "case {file:?}: member {local}${name} is this service's own, so expected \
                         it named outside {SERVICE_NAMESPACE:?}, got {:?}",
                        member.shape_id().namespace()
                    );
                }
                continue;
            };
            for member in schema.members() {
                let name = member.member_name().expect("a struct member names a member");
                let namespace = member.shape_id().namespace();
                if modelled.contains(name) {
                    assert_eq!(
                        namespace, SERVICE_NAMESPACE,
                        "case {file:?}: the model declares {local}${name}, so expected it named \
                         in {SERVICE_NAMESPACE:?}, got {namespace:?}"
                    );
                } else {
                    assert_ne!(
                        namespace, SERVICE_NAMESPACE,
                        "case {file:?}: the model does not declare {local}${name}, so expected it \
                         named outside {SERVICE_NAMESPACE:?}, got {namespace:?}"
                    );
                }
            }
        }
    }
}

/// RULE: on a modelled shape, every member reported beyond the model comes AFTER every member the
/// model declares — the model's own members keep the positions its order gives them, so a refresh
/// that declares one more member appends it at the next position instead of renumbering a member
/// the codec already dispatches reads on.
#[test]
fn a_member_beyond_the_model_comes_after_every_member_the_model_declares() {
    let model = model();
    for case in cases() {
        let file = case.file;
        for schema in case.schemas.iter().copied() {
            let local = schema.shape_id().shape_name();
            let Some(modelled) = modelled_members(&model, local) else {
                continue;
            };
            let names = member_names(schema);
            let beyond: Vec<bool> = names.iter().map(|name| !modelled.contains(*name)).collect();
            let first_beyond = beyond.iter().position(|reported| *reported);
            let last_modelled = beyond.iter().rposition(|reported| !*reported);
            if let (Some(first), Some(last)) = (first_beyond, last_modelled) {
                assert!(
                    first > last,
                    "case {file:?}: on {local}, expected every member beyond the model after \
                     every member the model declares, got one beyond it at position {first} and \
                     one the model declares at position {last} in {names:?}"
                );
            }
        }
    }
}

/// RULE: a wire module's header states a property as its shape's ALONE only when that property
/// holds of exactly one of this crate's hand-written wire modules — so the census a reader works
/// from sends them to every module that has it, not to one of several.
#[test]
fn a_property_is_claimed_as_one_shapes_alone_only_when_one_module_has_it() {
    let model = model();
    let modules = wire_modules();
    for property in properties() {
        let clause = property.clause;
        let holders = holders_of(&model, &modules, &property);
        let claimants = claimants_of(&modules, &property);
        for claimant in &claimants {
            assert!(
                holders.contains(claimant),
                "case {claimant:?}: its header claims to be the one structure that {clause}, but \
                 measured against the model its shapes do not; the modules that do are {holders:?}"
            );
        }
        assert!(
            claimants.is_empty() || holders.len() == 1,
            "case {claimants:?}: {} module(s) {clause} ({holders:?}), so expected no header to \
             claim it as one shape's alone, got {} claiming it",
            holders.len(),
            claimants.len()
        );
    }
}

/// RULE: when more than one wire module has a property, each of those modules' headers names the
/// other modules that have it, so a reader following the census from any one of them reaches all
/// of them.
#[test]
fn a_module_sharing_a_property_names_every_other_module_that_has_it() {
    let model = model();
    let modules = wire_modules();
    for property in properties() {
        let clause = property.clause;
        let holders = holders_of(&model, &modules, &property);
        if holders.len() < 2 {
            continue;
        }
        for case in modules.iter().filter(|case| holders.contains(&case.file)) {
            let file = case.file;
            let prose = header(case);
            for other in holders.iter().filter(|other| **other != file) {
                assert!(
                    prose.contains(other),
                    "case {file:?}: {other:?} {clause} too, so expected this header to name it, \
                     got {prose:?}"
                );
            }
        }
    }
}
