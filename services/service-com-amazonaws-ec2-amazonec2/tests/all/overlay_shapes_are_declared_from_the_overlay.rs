// SPDX-License-Identifier: CC0-1.0

//! Every shape this crate's overlay model restates is DECLARED from that overlay.
//!
//! THE RULE: a shape AWS answers with an element the published snapshot declares nowhere on it
//! is declared in this crate against the overlay model beside the snapshot
//! (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`) rather than
//! against the snapshot — the schema a response is written against is generated from the
//! member list of the model the declaration NAMES, so a declaration that names the snapshot
//! cannot carry the added element at all, and the shape it renders drops it from the wire.
//!
//! This holds the DECLARATIONS against the two model files, which is the half
//! `tests/all/local_model_additions.rs` (the overlay against the snapshot) and the wire suites
//! (`tests/all/dhcp_options.rs`, `tests/all/dedicated_host_capacity.rs`,
//! `tests/all/iam_instance_profile_metadata_path.rs`) leave open: a model refresh re-renders
//! the generated type modules from the snapshot, and a re-render that drops the overlay from a
//! restated shape's declaration is exactly what this pins.
//!
//! The rows are read off the two model files rather than listed by hand: every shape whose
//! restatement adds a member to the snapshot's own member list is one row, so a shape the
//! overlay restates tomorrow is covered the day it is added. They differ along what the rule
//! generalises over — which shape, how many members it restates, which operation family answers
//! it and which types module declares it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The model file every declaration of a restated shape must name.
const OVERLAY_FILE: &str = "smithy-model/local-additions.json";

/// The attribute that declares a modelled shape in this crate.
const DECLARATION: &str = "#[smithy_macros::smithy(";

/// The crate's own directory.
fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// One of the crate's two model files, parsed.
fn model(relative: &str) -> Value {
    let path = crate_dir().join(relative);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} is readable: {error}", path.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("{} is a JSON document: {error}", path.display()))
}

/// The member names `shapes` declares for `id`, or `None` when it declares no such STRUCTURE.
/// An enum's own members are the words the wire carries rather than elements of an answer, and
/// `tests/all/local_model_additions.rs` holds those equal between the two files.
fn members(shapes: &Value, id: &str) -> Option<BTreeSet<String>> {
    let shape = shapes.get("shapes")?.get(id)?;
    if shape.get("type").and_then(Value::as_str) != Some("structure") {
        return None;
    }
    let names = shape
        .get("members")?
        .as_object()?
        .keys()
        .cloned()
        .collect::<BTreeSet<String>>();
    Some(names)
}

/// Every shape the overlay restates WITH an element the snapshot declares nowhere on it, and
/// the elements it adds. A shape the overlay only restates as much of as codegen reads (the
/// enums, lists and the structures named purely as targets) adds nothing and is not a row: it
/// is declared from the snapshot like every other modelled shape.
fn restated_with_additions() -> BTreeMap<String, BTreeSet<String>> {
    let snapshot = model("smithy-model/com-amazonaws-ec2-amazonec2.json");
    let overlay = model(OVERLAY_FILE);
    let declared = overlay
        .get("shapes")
        .and_then(Value::as_object)
        .expect("the overlay declares shapes");

    let mut rows = BTreeMap::new();
    for id in declared.keys() {
        let (Some(restated), Some(published)) = (members(&overlay, id), members(&snapshot, id))
        else {
            continue;
        };
        let added: BTreeSet<String> = restated.difference(&published).cloned().collect();
        if !added.is_empty() {
            rows.insert(id.clone(), added);
        }
    }
    rows
}

/// Every `.rs` file under `directory`, recursively.
fn sources(directory: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let entries = std::fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("{} is readable: {error}", directory.display()));
    for entry in entries {
        let path = entry.expect("a readable directory entry").path();
        if path.is_dir() {
            found.extend(sources(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
    found.sort();
    found
}

/// One declaration found in the crate's source: the shape it declares, the body of its
/// attribute and the file it was read from.
struct Declaration {
    shape: String,
    attribute: String,
    file: PathBuf,
}

/// Every `#[smithy_macros::smithy(…)]` declaration in the crate's source, in file order.
fn declarations() -> Vec<Declaration> {
    let mut found = Vec::new();
    for file in sources(&crate_dir().join("src")) {
        let text = std::fs::read_to_string(&file)
            .unwrap_or_else(|error| panic!("{} is readable: {error}", file.display()));
        for (start, _) in text.match_indices(DECLARATION) {
            let rest = &text[start + DECLARATION.len()..];
            let Some(end) = rest.find(")]") else {
                continue;
            };
            let attribute = rest[..end].to_string();
            let Some(shape) = quoted(&attribute, "shape") else {
                continue;
            };
            found.push(Declaration {
                shape,
                attribute,
                file: file.clone(),
            });
        }
    }
    found
}

/// The string `key = "…"` holds in `attribute`.
fn quoted(attribute: &str, key: &str) -> Option<String> {
    let opening = attribute.find(key)?;
    let rest = &attribute[opening + key.len()..];
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let closing = rest.find('"')?;
    Some(rest[..closing].to_string())
}

#[test]
fn every_shape_the_overlay_restates_with_an_added_element_is_declared_from_the_overlay() {
    let rows = restated_with_additions();
    assert!(
        !rows.is_empty(),
        "the overlay restates at least one shape with an added element, or it would not exist"
    );
    let declarations = declarations();

    for (id, added) in &rows {
        let case = format!("{id}${}", added.iter().cloned().collect::<Vec<_>>().join("+"));
        let case = case.as_str();
        let declaring: Vec<&Declaration> = declarations
            .iter()
            .filter(|declaration| &declaration.shape == id)
            .collect();
        let [declaration] = declaring.as_slice() else {
            panic!(
                "case {case:?}: expected exactly one declaration of the shape, got {:?}",
                declaring
                    .iter()
                    .map(|declaration| declaration.file.display().to_string())
                    .collect::<Vec<_>>()
            );
        };
        assert_eq!(
            quoted(&declaration.attribute, "model").as_deref(),
            Some(OVERLAY_FILE),
            "case {case:?}: the declaration in {} must name the overlay model, because the \
             snapshot declares the added element nowhere on the shape; its attribute reads {:?}",
            declaration.file.display(),
            declaration.attribute.trim(),
        );
    }
}

#[test]
fn only_a_shape_the_overlay_restates_with_an_added_element_is_declared_from_the_overlay() {
    let rows = restated_with_additions();

    for declaration in declarations() {
        if quoted(&declaration.attribute, "model").as_deref() != Some(OVERLAY_FILE) {
            continue;
        }
        let case = format!("{} in {}", declaration.shape, declaration.file.display());
        assert!(
            rows.contains_key(&declaration.shape),
            "case {case:?}: a declaration names the overlay for a shape the overlay restates \
             with nothing the snapshot lacks, so it must be declared from the snapshot; the \
             shapes restated with an added element are {:?}",
            rows.keys().collect::<Vec<_>>()
        );
    }
}
