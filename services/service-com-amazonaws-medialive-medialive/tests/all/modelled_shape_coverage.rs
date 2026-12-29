// SPDX-License-Identifier: CC0-1.0

//! This crate's shape declarations against the OPERATION CLOSURES of the model documents
//! they are generated from — the other half of the invariant a refresh has to leave
//! standing.
//!
//! RULE: every structure and union an operation of this service reaches — through its input,
//! its output, its errors and transitively through their members — is declared by
//! `src/ops/types/`, and never twice; and this crate declares no structure or union no
//! operation reaches.
//!
//! Why this is not `crate::type_declarations_against_the_model`: that suite starts from the
//! crate's SOURCE and asks whether each declaration agrees with a model document, so a shape
//! a refresh adds to the closure and no module declares is invisible to it — the declaration
//! simply is not there, and the member it carries silently never reaches the wire. This suite
//! starts from the MODEL and asks the question the other way round, which is the direction a
//! refresh moves: the generator rewrites one type module per operation plus the shared one,
//! so a refresh that widens a closure can leave a module it did not rewrite short of a shape.
//!
//! The rows are the closures themselves, walked out of the two documents the crate ships
//! rather than listed here, so the next refresh is judged the same way whichever operation it
//! widens.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use crate::type_declarations_against_the_model::declarations;

/// The published snapshot the `@generated` type modules are rendered from, and the overlay
/// beside it the hand-written modules are rendered from (see
/// `smithy-model/LOCAL-ADDITIONS.md`). Both embedded at COMPILE time from the copies the
/// crate ships, so the closure is walked over the same documents codegen reads.
const SNAPSHOT: &str = include_str!("../../smithy-model/com-amazonaws-medialive-medialive.json");
const OVERLAY: &str = include_str!("../../smithy-model/local-additions.json");

/// The shape types this crate renders as a Rust item of its own. An enum or a simple shape
/// renders as the field's own type (a `String`, a number) rather than a declaration, and a
/// list or map renders as the Rust collection, so neither is a row here.
const DECLARED_TYPES: [&str; 2] = ["structure", "union"];

/// The prefix of a shape id this model declares. A target outside it (`smithy.api#Unit` on an
/// operation with no input or output, `smithy.api#String`) is not a shape this crate renders.
const NAMESPACE: &str = "com.amazonaws.medialive#";

/// The shapes one model document declares, by shape id.
fn shapes(model: &str, which: &str) -> Map<String, Value> {
    let parsed: Value = serde_json::from_str(model)
        .unwrap_or_else(|error| panic!("expected {which} to be Smithy JSON: {error}"));
    parsed["shapes"]
        .as_object()
        .cloned()
        .unwrap_or_else(|| panic!("expected {which} to carry a shapes object, got {parsed:?}"))
}

/// The shape ids one shape REFERS to: its members' targets, a list's member target and a
/// map's key and value targets. The shape's own type decides which of those it has, so all
/// are read and the absent ones contribute nothing.
fn referenced(shape: &Value) -> Vec<String> {
    let mut targets = Vec::new();
    let mut push = |value: Option<&Value>| {
        if let Some(target) = value.and_then(|entry| entry.get("target")).and_then(Value::as_str) {
            targets.push(target.to_string());
        }
    };
    if let Some(members) = shape.get("members").and_then(Value::as_object) {
        for member in members.values() {
            push(Some(member));
        }
    }
    push(shape.get("member"));
    push(shape.get("key"));
    push(shape.get("value"));
    targets
}

/// The shape ids one operation shape starts from: its input, its output and each error it
/// declares.
fn roots_of(operation: &Value) -> Vec<String> {
    let mut roots = Vec::new();
    for key in ["input", "output"] {
        if let Some(target) = operation
            .get(key)
            .and_then(|entry| entry.get("target"))
            .and_then(Value::as_str)
        {
            roots.push(target.to_string());
        }
    }
    if let Some(errors) = operation.get("errors").and_then(Value::as_array) {
        for error in errors {
            if let Some(target) = error.get("target").and_then(Value::as_str) {
                roots.push(target.to_string());
            }
        }
    }
    roots
}

/// Every structure and union this service's operations reach, walked transitively from each
/// operation's input, output and errors.
///
/// The operations are read out of the document as the shapes of type `operation`, so an
/// operation a refresh adds is walked without editing this suite.
fn reachable_structures() -> BTreeSet<String> {
    let snapshot = shapes(SNAPSHOT, "the model snapshot");

    let mut pending: Vec<String> = Vec::new();
    let mut operations = 0usize;
    for shape in snapshot.values() {
        if shape.get("type").and_then(Value::as_str) == Some("operation") {
            operations += 1;
            pending.extend(roots_of(shape));
        }
    }
    assert!(
        operations > 0,
        "expected the model snapshot to declare at least one operation shape"
    );

    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut reached: BTreeSet<String> = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !id.starts_with(NAMESPACE) || !seen.insert(id.clone()) {
            continue;
        }
        let Some(shape) = snapshot.get(&id) else {
            panic!("expected the snapshot to declare {id:?}, which one of its shapes targets");
        };
        if shape
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| DECLARED_TYPES.contains(&kind))
        {
            reached.insert(id.clone());
        }
        pending.extend(referenced(shape));
    }
    assert!(
        !reached.is_empty(),
        "expected this service's operations to reach at least one structure"
    );
    reached
}

/// The modules declaring each shape id, by shape id, read out of the crate's own source.
fn declared_by_shape() -> BTreeMap<String, Vec<String>> {
    let mut by_shape: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for declaration in declarations() {
        by_shape
            .entry(declaration.shape)
            .or_default()
            .push(declaration.module);
    }
    by_shape
}

/// The source of every type module, concatenated.
///
/// A shape reaches the wire through two mechanisms in this crate: the derive, which names the
/// shape by its ID (`#[smithy_macros::smithy(shape = "…")]`), and a schema written out by
/// hand, which names it by its LOCAL name in the macro that builds the schema (see
/// `crate::written_out_schemas_follow_the_model` for why those exist). Both spellings are
/// quoted literals, so both are found here.
fn type_module_source() -> String {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ops/types");
    let mut sources = String::new();
    let entries = std::fs::read_dir(&directory).unwrap_or_else(|error| {
        panic!(
            "expected this crate's {} to be readable: {error}",
            directory.display()
        )
    });
    for entry in entries {
        let path = entry.expect("a directory entry").path();
        if path.extension().is_some_and(|extension| extension == "rs") {
            sources.push_str(&std::fs::read_to_string(&path).unwrap_or_else(|error| {
                panic!("expected {} to be readable: {error}", path.display())
            }));
        }
    }
    assert!(
        !sources.is_empty(),
        "expected this crate to declare its shapes in {}, which holds no module",
        directory.display()
    );
    sources
}

/// RULE: every structure and union this service's operations reach is declared by one of the
/// crate's type modules.
///
/// A shape in a closure that no module declares is a shape the wire never carries: the member
/// targeting it has no type to render, so the response simply stops reporting it. A refresh
/// rewrites the module of each operation whose own shapes moved plus the shared one — never
/// the modules of the other operations a widened shape is also reached from — so this is
/// checked over EVERY closure, not the refreshed ones.
#[test]
fn every_structure_an_operation_reaches_is_declared_by_a_type_module() {
    let sources = type_module_source();

    let undeclared: Vec<String> = reachable_structures()
        .into_iter()
        .filter(|shape| {
            let local = shape
                .strip_prefix(NAMESPACE)
                .expect("a reachable shape carries this service's namespace");
            !sources.contains(&format!("\"{shape}\"")) && !sources.contains(&format!("\"{local}\""))
        })
        .collect();

    assert!(
        undeclared.is_empty(),
        "expected every structure this service's operations reach to be declared under \
         src/ops/types/, these are declared nowhere: {undeclared:?}"
    );
}

/// RULE: a structure the crate declares through the DERIVE is declared exactly once, so one
/// member list decides what reaches the wire.
///
/// Two declarations of one shape resolve through the same glob re-export of `types/mod.rs`.
/// Checked here against the model's closures rather than against the source alone, which is
/// what `crate::type_declarations_against_the_model` does.
#[test]
fn every_structure_an_operation_reaches_is_derived_at_most_once() {
    let declared = declared_by_shape();

    let duplicated: Vec<(String, Vec<String>)> = reachable_structures()
        .into_iter()
        .filter_map(|shape| {
            declared
                .get(&shape)
                .filter(|modules| modules.len() > 1)
                .map(|modules| (shape, modules.clone()))
        })
        .collect();

    assert!(
        duplicated.is_empty(),
        "expected every structure this service's operations reach to be declared once, these \
         are declared in more than one module: {duplicated:?}"
    );
}

/// RULE: this crate declares no structure or union no operation of the service reaches.
///
/// A declaration left behind by a refresh that NARROWED a closure is a type nothing serves,
/// and — where the shape itself is gone from the model — one the generator can no longer
/// render at all. The overlay's own shapes are judged by the same rule: the overlay shadows
/// shapes the operations reach, so each of its ids is in the closure too.
#[test]
fn every_declared_structure_is_one_an_operation_reaches() {
    let snapshot = shapes(SNAPSHOT, "the model snapshot");
    let overlay = shapes(OVERLAY, "the overlay model");
    let reachable = reachable_structures();

    let mut stale: Vec<(String, Vec<String>)> = Vec::new();
    for (shape, modules) in declared_by_shape() {
        let declared_as = snapshot
            .get(&shape)
            .or_else(|| overlay.get(&shape))
            .and_then(|entry| entry.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if DECLARED_TYPES.contains(&declared_as.as_str()) && !reachable.contains(&shape) {
            stale.push((shape, modules));
        }
    }

    assert!(
        stale.is_empty(),
        "expected every structure this crate declares to be one an operation of the service \
         reaches, these are reached by none: {stale:?}"
    );
}

/// RULE: a shape the crate declares from the OVERLAY shadows a shape of the snapshot that the
/// operations reach — the overlay extends the model this service serves, it does not add a
/// type beside it.
///
/// This is what makes the two documents one model: a member the overlay adds reaches the wire
/// only through a shape an operation already carries.
#[test]
fn every_overlay_structure_shadows_a_snapshot_structure_in_a_closure() {
    let snapshot = shapes(SNAPSHOT, "the model snapshot");
    let overlay = shapes(OVERLAY, "the overlay model");
    let reachable = reachable_structures();

    let shadowing: Vec<String> = overlay
        .iter()
        .filter(|(_, shape)| {
            shape
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|kind| DECLARED_TYPES.contains(&kind))
        })
        .map(|(id, _)| id.clone())
        .collect();
    assert!(
        !shadowing.is_empty(),
        "expected the overlay to declare at least one structure, it declares none"
    );

    for shape in shadowing {
        assert!(
            snapshot.contains_key(&shape),
            "case {shape:?}: expected the overlay's structure to shadow one the snapshot \
             declares, the snapshot declares no such shape"
        );
        assert!(
            reachable.contains(&shape),
            "case {shape:?}: expected the overlay's structure to shadow one this service's \
             operations reach, no closure reaches it"
        );
    }
}
