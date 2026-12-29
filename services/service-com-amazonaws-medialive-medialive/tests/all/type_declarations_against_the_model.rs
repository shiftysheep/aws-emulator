// SPDX-License-Identifier: CC0-1.0

//! This crate's SHAPE DECLARATIONS against the model documents they are generated from —
//! the invariant a refresh of the published model snapshot has to leave standing.
//!
//! RULE: each shape this service declares is declared EXACTLY ONCE across
//! `src/ops/types/`, from a model document that declares it, with the declared fields
//! being exactly that document's member list; and a shape whose member list this crate's
//! overlay model EXTENDS (`smithy-model/local-additions.json`, see
//! `smithy-model/LOCAL-ADDITIONS.md`) is declared from the OVERLAY, in a module the
//! scaffold generator does not rewrite.
//!
//! Why this needs its own suite: the scaffold generator renders this service's types from
//! the snapshot AND the overlay together, so a refresh can write a shape the overlay
//! extends back into the `@generated` module it would otherwise belong to, carrying the
//! member the overlay adds — a declaration that module cannot compile, because it is
//! generated against the snapshot alone, which declares neither the member nor its target.
//! That is how the last refresh showed up: a second `SdiSource` landed in
//! `shared_types.rs` beside the overlay's, and the two then resolved through the same glob
//! re-export of `types/mod.rs`.
//!
//! The rows are read out of the crate's own source and its two model documents rather than
//! listed here — every type module and every shape each declares, the thirteen shapes the
//! overlay extends included — so the next refresh is judged the same way, whichever shape
//! it collides on. `crate::overlay_model_follows_the_snapshot` pins the other half, the
//! overlay's fidelity to the snapshot it restates.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

/// The published snapshot the `@generated` type modules are rendered from, and the overlay
/// beside it the hand-written modules are rendered from. Both embedded at COMPILE time from
/// the copies the crate ships, so a declaration is checked against the same documents
/// codegen reads.
const SNAPSHOT: &str = include_str!("../../smithy-model/com-amazonaws-medialive-medialive.json");
const OVERLAY: &str = include_str!("../../smithy-model/local-additions.json");

/// The file name each model document carries in a module's `smithy_model!` invocation.
const SNAPSHOT_FILE: &str = "com-amazonaws-medialive-medialive.json";
const OVERLAY_FILE: &str = "local-additions.json";

/// The marker line a module rendered by the scaffold generator carries and a hand-written
/// module does not: a module carrying it is rewritten by the next refresh. Matched at the
/// head of a module-doc line, as the generator writes it, so a module that merely mentions
/// the marker in its prose is not taken for a generated one.
const GENERATED_MARKER: &str = "//! @generated";

/// One shape declaration found in this crate's source.
#[derive(Debug)]
pub(crate) struct Declaration {
    /// The type module's file name, as a failure reports it.
    pub(crate) module: String,
    /// The shape id the declaration names.
    pub(crate) shape: String,
    /// The model document the module's `smithy_model!` names.
    pub(crate) model_file: String,
    /// Whether the module carries the generator's marker.
    pub(crate) generated: bool,
    /// The declared fields of a structure; `None` for an enum or union, whose variants are
    /// named for the member they carry rather than being one member each.
    pub(crate) fields: Option<Vec<String>>,
}

/// The shapes one model document declares, by shape id.
fn shapes(model: &str, which: &str) -> Map<String, Value> {
    let parsed: Value = serde_json::from_str(model)
        .unwrap_or_else(|error| panic!("expected {which} to be Smithy JSON: {error}"));
    parsed["shapes"]
        .as_object()
        .cloned()
        .unwrap_or_else(|| panic!("expected {which} to carry a shapes object, got {parsed:?}"))
}

/// One shape's member names, empty for a shape that has none.
fn members(shape: &Value) -> BTreeSet<String> {
    shape
        .get("members")
        .and_then(Value::as_object)
        .map(|members| members.keys().cloned().collect())
        .unwrap_or_default()
}

/// The text between the first pair of double quotes on `line`.
fn quoted(line: &str) -> String {
    let rest = line
        .split_once('"')
        .unwrap_or_else(|| panic!("expected a quoted argument on {line:?}"))
        .1;
    rest.split_once('"')
        .unwrap_or_else(|| panic!("expected a closing quote on {line:?}"))
        .0
        .to_string()
}

/// A member or field name with its case and word separators dropped (`sdi_source` and
/// `SdiSource` both become `sdisource`), so a Rust field is compared with the model member
/// it renders WITHOUT this suite restating the generator's naming convention.
fn normalised(name: &str) -> String {
    name.trim_start_matches("r#")
        .chars()
        .filter(|c| *c != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Every shape declaration under `src/ops/types/`, read out of the crate's own source.
///
/// The modules are the rows: `mod.rs` declares no shape and is skipped, and every other
/// module names exactly one model document in a `smithy_model!` invocation and declares its
/// shapes with `#[smithy_macros::smithy(shape = …)]`.
pub(crate) fn declarations() -> Vec<Declaration> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ops/types");
    let mut modules: Vec<std::path::PathBuf> = std::fs::read_dir(&directory)
        .unwrap_or_else(|error| {
            panic!(
                "expected this crate's {} to be readable: {error}",
                directory.display()
            )
        })
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .filter(|path| path.file_name().is_some_and(|name| name != "mod.rs"))
        .collect();
    modules.sort();
    assert!(
        !modules.is_empty(),
        "expected this crate to declare its shapes in {}, which holds no module",
        directory.display()
    );

    let mut found = Vec::new();
    for path in modules {
        let module = path
            .file_name()
            .expect("a file name")
            .to_string_lossy()
            .to_string();
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("expected module {module} to be readable: {error}"));
        let generated = source
            .lines()
            .any(|line| line.trim_start().starts_with(GENERATED_MARKER));
        let lines: Vec<&str> = source.lines().collect();

        let declaring: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.trim_start().starts_with("#[smithy_macros::smithy("))
            .map(|(index, _)| index)
            .collect();
        if declaring.is_empty() {
            continue;
        }

        let named: Vec<String> = lines
            .iter()
            .filter(|line| line.trim_start().starts_with("smithy_macros::smithy_model!("))
            .map(|line| {
                quoted(line)
                    .rsplit('/')
                    .next()
                    .expect("a model path names a file")
                    .to_string()
            })
            .collect();
        assert_eq!(
            named.len(),
            1,
            "case {module:?}: expected the module to name exactly one model document to \
             generate its declarations from, it names {named:?}"
        );
        let model_file = named[0].clone();

        for index in declaring {
            let shape = quoted(lines[index]);
            let item = lines[index + 1..]
                .iter()
                .position(|line| {
                    line.starts_with("pub struct ")
                        || line.starts_with("pub enum ")
                        || line.starts_with("pub union ")
                })
                .map(|offset| index + 1 + offset)
                .unwrap_or_else(|| {
                    panic!("case {module:?}: {shape} declares no Rust item after its attribute")
                });
            let fields = lines[item].starts_with("pub struct ").then(|| {
                lines[item + 1..]
                    .iter()
                    .map(|line| line.trim())
                    .take_while(|line| *line != "}")
                    .filter(|line| line.starts_with("pub ") && line.contains(':'))
                    .map(|line| {
                        line["pub ".len()..]
                            .split_once(':')
                            .expect("a field line carries a colon")
                            .0
                            .trim()
                            .to_string()
                    })
                    .collect()
            });
            found.push(Declaration {
                module: module.clone(),
                shape,
                model_file: model_file.clone(),
                generated,
                fields,
            });
        }
    }
    assert!(
        !found.is_empty(),
        "expected this crate's type modules to declare at least one shape"
    );
    found
}

/// The shape ids the overlay EXTENDS: those it declares with more members than the snapshot
/// declares for the same id. Derived from the two documents rather than listed, so a shape
/// the overlay starts or stops shadowing is covered without editing this suite.
fn extended_shapes() -> BTreeSet<String> {
    let snapshot = shapes(SNAPSHOT, "the model snapshot");
    let overlay = shapes(OVERLAY, "the overlay model");
    overlay
        .iter()
        .filter(|(id, declared)| {
            let shadowed = snapshot.get(*id).cloned().unwrap_or(Value::Null);
            members(declared)
                .difference(&members(&shadowed))
                .next()
                .is_some()
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// RULE: each shape is declared exactly once across this crate's type modules.
///
/// Two declarations of one shape resolve through the same glob re-export of
/// `types/mod.rs`, so which member list reaches the wire stops being decided by the crate
/// at all.
#[test]
fn each_shape_is_declared_exactly_once_across_the_type_modules() {
    let mut by_shape: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for declaration in declarations() {
        by_shape
            .entry(declaration.shape.clone())
            .or_default()
            .push(declaration.module.clone());
    }
    let duplicated: Vec<(&String, &Vec<String>)> = by_shape
        .iter()
        .filter(|(_, modules)| modules.len() > 1)
        .collect();
    assert!(
        duplicated.is_empty(),
        "expected every shape to be declared once, these are declared in more than one \
         module: {duplicated:?}"
    );
}

/// RULE: a declaration is generated from a model document that DECLARES the shape, and one
/// generated from the overlay lives in a module no refresh rewrites.
///
/// A declaration naming a document that does not declare its shape cannot be generated at
/// all; one naming the overlay from a module carrying the generator's marker is lost the
/// next time the generator writes that module.
#[test]
fn each_declaration_names_the_model_document_that_declares_its_shape() {
    let snapshot = shapes(SNAPSHOT, "the model snapshot");
    let overlay = shapes(OVERLAY, "the overlay model");

    for declaration in declarations() {
        let Declaration {
            module,
            shape,
            model_file,
            generated,
            ..
        } = &declaration;
        let document = match model_file.as_str() {
            SNAPSHOT_FILE => &snapshot,
            OVERLAY_FILE => &overlay,
            other => panic!(
                "case {module:?}: the module generates its declarations from {other:?}, which \
                 is neither this crate's model snapshot nor its overlay"
            ),
        };
        assert!(
            document.contains_key(shape),
            "case {module:?}: the module declares {shape:?} from {model_file:?}, which does \
             not declare it"
        );
        if model_file == OVERLAY_FILE {
            assert!(
                !generated,
                "case {module:?}: the module declares {shape:?} from the overlay, so it must \
                 be a module a refresh leaves alone, but it carries the generator's marker"
            );
        }
    }
}

/// RULE: a shape the overlay EXTENDS is declared from the overlay, in a module the scaffold
/// generator does not rewrite.
///
/// The generator renders the service's types from the snapshot and the overlay together, so
/// a refresh can write such a shape into a `@generated` module — carrying a member that
/// module's own document does not declare, which is a declaration it cannot compile, and
/// leaving the crate with two member lists for one shape.
#[test]
fn a_shape_the_overlay_extends_is_declared_only_from_the_overlay() {
    let extended = extended_shapes();
    assert!(
        !extended.is_empty(),
        "expected the overlay to extend at least one of the snapshot's shapes, it extends \
         none"
    );

    let declarations = declarations();
    for shape in &extended {
        let declaring: Vec<&Declaration> = declarations
            .iter()
            .filter(|declaration| declaration.shape == *shape)
            .collect();
        assert_eq!(
            declaring.len(),
            1,
            "case {shape:?}: expected one declaration of a shape the overlay extends, got \
             {declaring:?}"
        );
        let declaration = declaring[0];
        assert_eq!(
            declaration.model_file, OVERLAY_FILE,
            "case {shape:?}: expected the declaration in {:?} to be generated from \
             {OVERLAY_FILE:?}, the document that declares the member the snapshot omits, got \
             {:?}",
            declaration.module, declaration.model_file
        );
        assert!(
            !declaration.generated,
            "case {shape:?}: expected the declaration to live in a module no refresh \
             rewrites, got {:?}, which carries the generator's marker",
            declaration.module
        );
    }
}

/// RULE: a structure's declared fields are exactly the members of its shape in the model
/// document it is generated from — no modelled member left off the wire, and no field the
/// document has no member for.
///
/// Compared with case and separators dropped on both sides, so the rule is the member LIST
/// rather than the generator's spelling of a name.
#[test]
fn each_structure_declares_exactly_the_members_of_its_modelled_shape() {
    let snapshot = shapes(SNAPSHOT, "the model snapshot");
    let overlay = shapes(OVERLAY, "the overlay model");

    for declaration in declarations() {
        let Some(fields) = &declaration.fields else {
            continue;
        };
        let module = &declaration.module;
        let shape = &declaration.shape;
        let document = if declaration.model_file == OVERLAY_FILE {
            &overlay
        } else {
            &snapshot
        };
        let modelled = members(
            document
                .get(shape)
                .unwrap_or_else(|| panic!("case {module:?}: {shape:?} is declared")),
        );
        let declared: BTreeSet<String> = fields.iter().map(|field| normalised(field)).collect();
        let expected: BTreeSet<String> = modelled.iter().map(|name| normalised(name)).collect();
        assert_eq!(
            declared,
            expected,
            "case {module:?}: {shape:?} declares the fields {fields:?}, which are not the \
             members {:?} its model document declares",
            modelled.iter().collect::<Vec<_>>()
        );
    }
}
