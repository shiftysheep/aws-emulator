// SPDX-License-Identifier: CC0-1.0

//! The committed `Cargo.lock` against the committed manifests: every dependency the
//! workspace declares is locked, and each component the workspace pins DELIBERATELY is
//! locked as ONE copy at or past the release its manifests require.
//!
//! Why this is a test at all: resolution runs with `--locked`, so a dependency the lock does
//! not carry stops a build before a crate compiles — but `--locked` says nothing about HOW
//! MANY copies of a component the lock holds, or at which release. A second copy of an
//! engine, an interpreter or a codec is a second component shipped in every binary; an
//! older copy of one is a release a published advisory may still apply to. Both of those a
//! lockfile refresh can introduce silently, and neither is reported by building.
//!
//! Why it lives in THIS crate: the rule is about two committed files, so the suite needs no
//! service mounted and no router started. This crate's test target links this crate alone,
//! while the router's links every service crate of the workspace at once, where a text-only
//! suite spends a link budget it has no need of.
//!
//! The readers below take the two generated files as TEXT rather than through a TOML or
//! semver crate, so this suite adds no dependency to a crate every service links. They are
//! conservative by construction — a declaration form or a requirement form they do not
//! recognise is skipped rather than failed — and
//! [`the_readers_report_a_lock_that_omits_a_dependency_or_holds_two_copies`] is what pins
//! that they do report a lock that breaks either rule.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// One component the workspace pins deliberately.
#[derive(Debug)]
struct Pinned {
    /// The name the lock knows the crate by.
    name: &'static str,
    /// The manifest that states the pin and its reason, relative to the workspace root, so a
    /// reader of a failure goes straight to it.
    pinned_in: &'static str,
    /// The lowest release a build of this workspace may link. `None` leaves the floor to the
    /// requirements the manifests themselves declare; a floor is stated here for a component
    /// no manifest requirement can state one for — one reached only transitively, one pinned
    /// at a release LINE rather than a version, and one whose only declaration is the root's,
    /// which a fix may not edit.
    floor: Option<&'static str>,
    /// The first release this workspace may NOT link, where there is one: the release line
    /// the crates around it are not built against, or that this toolchain cannot compile. A
    /// floor alone would let a resolve walk onto it.
    below: Option<&'static str>,
    /// Whether the manifest named above DECLARES the crate itself. A component reached only
    /// transitively is declared by none, so its requirement rules have nothing to read and the
    /// lock entry is where its release is pinned; where a manifest does declare it, that
    /// declaration has to be found, or the requirement rules would pass by reading nothing.
    declared_by_its_manifest: bool,
    /// Whether the manifest named above has to state the requirement EXACTLY (`=x.y.z`): a
    /// caret requirement on these a resolve may walk forward, onto a release the crates
    /// around it are not built against.
    exact: bool,
}

/// The components the workspace pins deliberately, each with the manifest that states the
/// pin.
///
/// Source: the `[dependencies]` comments of those manifests — every entry here is a crate
/// one of them names with a reason for the release line it names, and every `floor` is the
/// release that comment gives as the first this workspace may link. A component reached only
/// TRANSITIVELY is listed too (the curve arithmetic under the signature crate, the C library
/// under the SQL engine, the arithmetic crates under the Python guest's integers): the lock
/// entry is the only place it can be pinned, and one copy of it is what makes the parent's
/// own pin mean anything.
const PINNED_COMPONENTS: &[Pinned] = &[
    // The SQL engine the data planes run statements through, and the C library under it:
    // the release whose bundled library carries neither the recursive-trigger defect the
    // earlier line shipped nor its reported overflow.
    Pinned {
        name: "rusqlite",
        pinned_in: "services/common/Cargo.toml",
        floor: Some("0.41.0"),
        below: None,
        declared_by_its_manifest: true,
        exact: false,
    },
    Pinned {
        name: "libsqlite3-sys",
        pinned_in: "services/common/Cargo.toml",
        floor: Some("0.39.0"),
        below: None,
        declared_by_its_manifest: false,
        exact: false,
    },
    // The SQL reader the control planes parse a statement with.
    Pinned {
        name: "sqlparser",
        pinned_in: "services/common/Cargo.toml",
        floor: None,
        below: None,
        declared_by_its_manifest: true,
        exact: false,
    },
    // The Python guest: the interpreter, its native-module pool and its frozen standard
    // library, all of one release line.
    Pinned {
        name: "rustpython-vm",
        pinned_in: "services/python-guest-substrate/Cargo.toml",
        floor: Some("0.6.0"),
        below: Some("0.7.0"),
        declared_by_its_manifest: true,
        exact: false,
    },
    Pinned {
        name: "rustpython-stdlib",
        pinned_in: "services/python-guest-substrate/Cargo.toml",
        floor: Some("0.6.0"),
        below: Some("0.7.0"),
        declared_by_its_manifest: true,
        exact: false,
    },
    Pinned {
        name: "rustpython-pylib",
        pinned_in: "services/python-guest-substrate/Cargo.toml",
        floor: Some("0.6.0"),
        below: Some("0.7.0"),
        declared_by_its_manifest: true,
        exact: false,
    },
    // The parser crates that interpreter is BUILT AGAINST, every one of them pinned exactly
    // at 0.16.5 by that manifest: 0.16.10 renamed what the 0.6 code generator calls, so a
    // copy at or past it does not compile against the pinned interpreter.
    Pinned {
        name: "rustpython-ruff_python_ast",
        pinned_in: "services/python-guest-substrate/Cargo.toml",
        floor: Some("0.16.5"),
        below: Some("0.16.10"),
        declared_by_its_manifest: true,
        exact: true,
    },
    Pinned {
        name: "rustpython-ruff_python_parser",
        pinned_in: "services/python-guest-substrate/Cargo.toml",
        floor: Some("0.16.5"),
        below: Some("0.16.10"),
        declared_by_its_manifest: true,
        exact: true,
    },
    Pinned {
        name: "rustpython-ruff_python_trivia",
        pinned_in: "services/python-guest-substrate/Cargo.toml",
        floor: Some("0.16.5"),
        below: Some("0.16.10"),
        declared_by_its_manifest: true,
        exact: true,
    },
    Pinned {
        name: "rustpython-ruff_source_file",
        pinned_in: "services/python-guest-substrate/Cargo.toml",
        floor: Some("0.16.5"),
        below: Some("0.16.10"),
        declared_by_its_manifest: true,
        exact: true,
    },
    Pinned {
        name: "rustpython-ruff_text_size",
        pinned_in: "services/python-guest-substrate/Cargo.toml",
        floor: Some("0.16.5"),
        below: Some("0.16.10"),
        declared_by_its_manifest: true,
        exact: true,
    },
    // The guest's arbitrary-precision arithmetic: the release the interpreter is built
    // against, below the line whose declared `rust-version` is ahead of this toolchain. The
    // crates under the pinned one are released as one line, so they carry the same bound.
    Pinned {
        name: "malachite-bigint",
        pinned_in: "services/python-guest-substrate/Cargo.toml",
        floor: Some("0.12.0"),
        below: Some("0.15.0"),
        declared_by_its_manifest: true,
        exact: true,
    },
    Pinned {
        name: "malachite-base",
        pinned_in: "services/python-guest-substrate/Cargo.toml",
        floor: Some("0.12.0"),
        below: Some("0.15.0"),
        declared_by_its_manifest: false,
        exact: false,
    },
    Pinned {
        name: "malachite-nz",
        pinned_in: "services/python-guest-substrate/Cargo.toml",
        floor: Some("0.12.0"),
        below: Some("0.15.0"),
        declared_by_its_manifest: false,
        exact: false,
    },
    Pinned {
        name: "malachite-q",
        pinned_in: "services/python-guest-substrate/Cargo.toml",
        floor: Some("0.12.0"),
        below: Some("0.15.0"),
        declared_by_its_manifest: false,
        exact: false,
    },
    // The Ed25519 signature crate the key services sign with, and the curve arithmetic
    // under it — the release line without the incorrect scalar multiplication.
    Pinned {
        name: "ed25519-dalek",
        pinned_in: "services/service-com-amazonaws-kms-trentservice/Cargo.toml",
        floor: Some("3.0.0"),
        below: None,
        declared_by_its_manifest: true,
        exact: false,
    },
    Pinned {
        name: "curve25519-dalek",
        pinned_in: "services/service-com-amazonaws-kms-trentservice/Cargo.toml",
        floor: Some("5.1.0"),
        below: None,
        declared_by_its_manifest: false,
        exact: false,
    },
    // The ONE JSON implementation the whole workspace reads and writes documents with. The
    // floor is stated HERE because the only declaration of it is the root manifest's bare
    // caret on major 1, which a fix may not edit: the releases below this one let a borrowed
    // raw value hand over text that is not a single JSON value and let a document past the
    // reader's nesting ceiling through.
    Pinned {
        name: "serde_json",
        pinned_in: "Cargo.toml",
        floor: Some("1.0.157"),
        below: None,
        declared_by_its_manifest: true,
        exact: false,
    },
];

/// The directories whose immediate children hold a manifest the workspace resolves from.
const MANIFEST_DIRECTORIES: &[&str] = &["services", "core", "vendor"];

/// A dependency as a manifest declares it: the key it is declared under, the name the lock
/// knows it by, the manifest it was read from, and the requirement text when the declaration
/// states one.
///
/// The two names differ for a RENAMED crate (`name = { package = "other" }`) and for a
/// dependency inherited from the root's `[workspace.dependencies]`, where the root's own
/// declaration is what names the crate the lock carries.
#[derive(Debug, Clone)]
struct Declared {
    key: String,
    locked_name: String,
    manifest: String,
    requirement: Option<String>,
    /// Whether the declaration was read from a `[dependencies.<name>]` SUB-TABLE, a form this
    /// reader takes the name out of but no requirement: a pinned component declared that way
    /// would pass the requirement rules below by being unreadable rather than by being right,
    /// so [`no_manifest_declares_a_dependency_in_a_form_the_reader_cannot_read`] pins that no
    /// manifest of this workspace uses it.
    subtable: bool,
}

/// The workspace root: this crate sits at `services/smithy-model-embed`.
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("the workspace root resolves from this crate's manifest directory")
}

/// Every manifest the workspace resolves from: the root's own, and one per immediate child
/// of [`MANIFEST_DIRECTORIES`] that holds one.
fn manifests(root: &Path) -> Vec<PathBuf> {
    let mut found = vec![root.join("Cargo.toml")];
    for directory in MANIFEST_DIRECTORIES {
        let Ok(entries) = fs::read_dir(root.join(directory)) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path().join("Cargo.toml"))
            .filter(|manifest| manifest.is_file())
            .collect();
        children.sort();
        found.extend(children);
    }
    found
}

/// Whether a section header names a dependency table: `[dependencies]`,
/// `[dev-dependencies]`, `[build-dependencies]`, `[workspace.dependencies]` and the
/// platform-specific forms all end in `dependencies`, and a sub-table adds `.<name>`.
fn dependency_table(header: &str) -> Option<Option<String>> {
    let path = header.trim_start_matches('[').trim_end_matches(']');
    let mut parts: Vec<&str> = path.split('.').collect();
    // A quoted `cfg(...)` key may itself hold dots; only the tail matters here.
    let last = parts.pop()?;
    if last.ends_with("dependencies") {
        return Some(None);
    }
    match parts.pop() {
        Some(previous) if previous.ends_with("dependencies") => Some(Some(last.to_string())),
        _ => None,
    }
}

/// The requirement text of one declaration's value: the quoted string a bare declaration
/// states, or the `version` key of an inline table.
fn requirement_of(value: &str) -> Option<String> {
    let quoted = |text: &str| -> Option<String> {
        let (_, rest) = text.split_once('"')?;
        let (requirement, _) = rest.split_once('"')?;
        Some(requirement.to_string())
    };
    let value = value.trim();
    if value.starts_with('"') {
        return quoted(value);
    }
    let at = value.find("version")?;
    quoted(&value[at..])
}

/// The name the LOCK knows a declaration by: the renamed crate's own name when the
/// declaration carries a `package` key, else the key it is declared under.
fn locked_name_of(key: &str, value: &str) -> String {
    let renamed = value.find("package").and_then(|at| {
        let (_, rest) = value[at..].split_once('"')?;
        let (name, _) = rest.split_once('"')?;
        Some(name.to_string())
    });
    renamed.unwrap_or_else(|| key.to_string())
}

/// Every dependency the manifest at `path` declares, by the name the lock knows it by.
fn declarations(path: &Path, manifest: &str) -> Vec<Declared> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    declarations_in(&text, manifest)
}

/// Every dependency the manifest TEXT `text` declares, by the name the lock knows it by.
///
/// A declaration that runs over several lines (an inline table carrying a feature list) is
/// joined back into one before it is read, which is what lets one reader see both forms.
/// Taking the text rather than a path is what lets the oracle below drive this reader over a
/// synthetic manifest without writing one anywhere.
fn declarations_in(text: &str, manifest: &str) -> Vec<Declared> {
    let mut declared: Vec<Declared> = Vec::new();
    let mut in_dependencies = false;
    let mut pending: Option<(String, String)> = None;
    let mut depth = 0_i64;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some((key, value)) = pending.take() {
            // Still inside a multi-line inline table: keep joining.
            let joined = format!("{value} {trimmed}");
            depth += balance(trimmed);
            if depth > 0 {
                pending = Some((key, joined));
                continue;
            }
            declared.push(Declared {
                locked_name: locked_name_of(&key, &joined),
                key,
                manifest: manifest.to_string(),
                requirement: requirement_of(&joined),
                subtable: false,
            });
            continue;
        }
        if trimmed.starts_with('[') {
            match dependency_table(trimmed) {
                Some(Some(name)) => {
                    in_dependencies = false;
                    declared.push(Declared {
                        key: name.clone(),
                        locked_name: name,
                        manifest: manifest.to_string(),
                        requirement: None,
                        subtable: true,
                    });
                }
                Some(None) => in_dependencies = true,
                None => in_dependencies = false,
            }
            continue;
        }
        if !in_dependencies || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            continue;
        }
        depth = balance(value);
        if depth > 0 {
            pending = Some((key.to_string(), value.trim().to_string()));
            continue;
        }
        declared.push(Declared {
            key: key.to_string(),
            locked_name: locked_name_of(key, value),
            manifest: manifest.to_string(),
            requirement: requirement_of(value),
            subtable: false,
        });
    }
    declared
}

/// Resolves every declaration's lock name through the ROOT manifest's own declarations, so a
/// dependency a crate inherits (`name = { workspace = true }`) is read as the crate the
/// root's `[workspace.dependencies]` entry names — which, for the vendored framework crates,
/// is a different name from the key they are inherited under.
fn resolved(declared: Vec<Declared>, locked: &BTreeMap<String, BTreeSet<String>>) -> Vec<Declared> {
    let root: BTreeMap<String, String> = declared
        .iter()
        .filter(|dependency| dependency.manifest == "Cargo.toml")
        .map(|dependency| (dependency.key.clone(), dependency.locked_name.clone()))
        .collect();
    declared
        .into_iter()
        .map(|mut dependency| {
            if !locked.contains_key(&dependency.locked_name) {
                if let Some(inherited) = root.get(&dependency.key) {
                    dependency.locked_name = inherited.clone();
                }
            }
            dependency
        })
        .collect()
}

/// How much `text` opens minus how much it closes, for the brace and bracket forms an
/// inline table may run over several lines in.
fn balance(text: &str) -> i64 {
    text.chars().fold(0, |depth, character| match character {
        '{' | '[' => depth + 1,
        '}' | ']' => depth - 1,
        _ => depth,
    })
}

/// Every package the lock carries, by name, with the versions locked for it.
fn locked_packages(lock: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut packages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut name: Option<String> = None;
    for line in lock.lines() {
        let trimmed = line.trim();
        if let Some(value) = trimmed.strip_prefix("name = ") {
            name = Some(value.trim_matches('"').to_string());
            continue;
        }
        if let Some(value) = trimmed.strip_prefix("version = ") {
            if let Some(package) = name.take() {
                packages
                    .entry(package)
                    .or_default()
                    .insert(value.trim_matches('"').to_string());
            }
        }
    }
    packages
}

/// `version` as the triple it compares by, or `None` when it is not three plain numbers —
/// a pre-release or build suffix, which no bound here can place: a release written that way
/// is REPORTED rather than compared, so no check passes on one by reading a part of it as 0.
fn readable_release(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.');
    let mut read = || -> Option<u64> {
        let part = parts.next()?;
        part.chars()
            .all(|character| character.is_ascii_digit())
            .then(|| part.parse::<u64>().ok())
            .flatten()
    };
    let (major, minor, patch) = (read()?, read().unwrap_or(0), read().unwrap_or(0));
    parts.next().is_none().then_some((major, minor, patch))
}

/// `version` as the triple it compares by, with a part that is not a number read as 0 — for
/// the places a release is only ever compared against another of the same shape, such as a
/// requirement's own floor. A LOCKED release is read through [`readable_release`] instead.
fn release(version: &str) -> (u64, u64, u64) {
    let mut parts = version
        .split(['.', '-', '+'])
        .map(|part| part.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// The release a requirement admits no copy below: the first version it names, for the
/// caret, exact and `>=` forms alike. `None` for a requirement that names none (a path or
/// workspace inheritance, or a form this reader does not recognise).
fn floor(requirement: &str) -> Option<(u64, u64, u64)> {
    let first = requirement.split(',').next()?.trim();
    let stated = first
        .trim_start_matches(['^', '=', '>', '~'])
        .trim();
    let digits: String = stated
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if digits.is_empty() || first.starts_with('<') {
        return None;
    }
    Some(release(&digits))
}

/// The two committed files, read once for the tests below.
fn committed() -> (BTreeMap<String, BTreeSet<String>>, Vec<Declared>) {
    let root = workspace_root();
    let lock = fs::read_to_string(root.join("Cargo.lock")).expect("read the workspace Cargo.lock");
    let mut declared: Vec<Declared> = Vec::new();
    for manifest in manifests(&root) {
        let relative = manifest
            .strip_prefix(&root)
            .unwrap_or(&manifest)
            .display()
            .to_string();
        declared.extend(declarations(&manifest, &relative));
    }
    assert!(
        declared.len() > 100,
        "expected the workspace's manifests to declare dependencies, read {} of them",
        declared.len()
    );
    let locked = locked_packages(&lock);
    let declared = resolved(declared, &locked);
    (locked, declared)
}

/// The names a lock omits out of `declared` — the rule `--locked` fails a build on, read
/// here so it is reported as the dependency and the manifest it was declared in.
fn unlocked_reports(
    locked: &BTreeMap<String, BTreeSet<String>>,
    declared: &[Declared],
) -> Vec<String> {
    let mut reports: Vec<String> = declared
        .iter()
        .filter(|dependency| !locked.contains_key(&dependency.locked_name))
        .map(|dependency| {
            format!(
                "case {}: expected the lock to carry {:?}, which that manifest declares, got no \
                 package of that name",
                dependency.manifest, dependency.locked_name
            )
        })
        .collect();
    reports.sort();
    reports.dedup();
    reports
}

/// What is wrong with the locked copies of `component`, if anything: a second copy, no copy
/// at all, or a copy below a release its own row or one of its manifests requires.
fn pin_reports(
    component: &Pinned,
    locked: &BTreeMap<String, BTreeSet<String>>,
    declared: &[Declared],
) -> Vec<String> {
    let (name, pinned_in) = (component.name, component.pinned_in);
    let Some(versions) = locked.get(name) else {
        return vec![format!(
            "case {name}: expected one locked copy, pinned in {pinned_in}, got none"
        )];
    };
    let mut reports: Vec<String> = Vec::new();
    if versions.len() != 1 {
        reports.push(format!(
            "case {name}: expected ONE locked copy, pinned in {pinned_in}, got {:?} — a \
             second copy is a second component in every binary this workspace links",
            versions
        ));
    }
    for version in versions {
        let Some(locked_release) = readable_release(version) else {
            reports.push(format!(
                "case {name}: expected a locked release three plain numbers wide, which is what \
                 {pinned_in}'s bound is read against, got {version:?}"
            ));
            continue;
        };
        if let Some(required) = component.floor.map(release) {
            if locked_release < required {
                reports.push(format!(
                    "case {name}: {pinned_in} names {:?} as the first release this workspace may \
                     link, got {version}",
                    component.floor.unwrap_or_default()
                ));
            }
        }
        if let Some(refused) = component.below.map(release) {
            if locked_release >= refused {
                reports.push(format!(
                    "case {name}: {pinned_in} names {:?} as the first release this workspace may \
                     NOT link, got {version}",
                    component.below.unwrap_or_default()
                ));
            }
        }
        for dependency in declared
            .iter()
            .filter(|dependency| dependency.locked_name == name)
        {
            let Some(required) = dependency.requirement.as_deref().and_then(floor) else {
                continue;
            };
            if locked_release < required {
                reports.push(format!(
                    "case {name}: {} requires {:?}, so no copy below it may be locked, got \
                     {version}",
                    dependency.manifest,
                    dependency.requirement.as_deref().unwrap_or_default()
                ));
            }
        }
    }
    reports
}

/// Whether `requirement` admits the release `version`: an exact requirement admits that one
/// release, a range admits from its floor up to the `<` bound it states, and a bare
/// requirement admits its caret range — up to the next release that may break it.
///
/// Conservative by construction: a requirement form this reader does not recognise admits
/// nothing, so it is never reported as admitting a refused release.
fn admits(requirement: &str, version: &str) -> bool {
    let wanted = release(version);
    let Some(from) = floor(requirement) else {
        return false;
    };
    if wanted < from {
        return false;
    }
    let first = requirement.split(',').next().unwrap_or_default().trim();
    if first.starts_with('=') {
        return wanted == from;
    }
    // A stated `<` bound is the ceiling the requirement itself names.
    if let Some(stated) = requirement
        .split(',')
        .map(str::trim)
        .find(|part| part.starts_with('<'))
        .map(|part| part.trim_start_matches(['<', '=']).trim())
    {
        return wanted < release(stated);
    }
    // Otherwise the caret range: up to the next major for 1.0.0 and past, up to the next
    // minor below it, which is what cargo resolves a bare requirement as.
    let ceiling = match from {
        (0, minor, _) => (0, minor + 1, 0),
        (major, _, _) => (major + 1, 0, 0),
    };
    wanted < ceiling
}

/// What is wrong with the REQUIREMENTS the service manifests state for `component`: one that
/// admits a release below the floor this workspace pins, or one that admits the release it
/// may not link. A lock is refreshed from the requirements, so a requirement admitting a
/// refused release is what puts one back in the graph.
///
/// Only the manifests under `services/` are read: the root manifest and the vendored tree
/// are not a fix's to edit, which is why a floor they cannot state is stated by the row.
fn requirement_reports(component: &Pinned, declared: &[Declared]) -> Vec<String> {
    let name = component.name;
    declared
        .iter()
        .filter(|dependency| {
            dependency.locked_name == name && dependency.manifest.starts_with("services/")
        })
        .filter_map(|dependency| {
            let requirement = dependency.requirement.as_deref()?;
            if let Some(required) = component.floor {
                if floor(requirement).is_some_and(|stated| stated < release(required)) {
                    return Some(format!(
                        "case {name}: {} states the requirement {requirement:?}, which admits a \
                         release below the {required} this workspace pins",
                        dependency.manifest
                    ));
                }
            }
            let refused = component.below?;
            admits(requirement, refused).then(|| {
                format!(
                    "case {name}: {} states the requirement {requirement:?}, which admits \
                     {refused} — the release this workspace may not link",
                    dependency.manifest
                )
            })
        })
        .collect()
}

/// What is wrong with the way `component`'s own manifest declares it: the manifest a row says
/// declares the crate does not, or states no requirement the rules below can read, or — for a
/// row that has to state it EXACTLY — states one a resolve may walk forward.
fn declaration_reports(component: &Pinned, declared: &[Declared]) -> Vec<String> {
    if !component.declared_by_its_manifest {
        return Vec::new();
    }
    let (name, pinned_in) = (component.name, component.pinned_in);
    let stated: Vec<&Declared> = declared
        .iter()
        .filter(|dependency| dependency.locked_name == name && dependency.manifest == pinned_in)
        .collect();
    if stated.is_empty() {
        return vec![format!(
            "case {name}: expected {pinned_in} to declare it, got no declaration of it there"
        )];
    }
    let mut reports: Vec<String> = stated
        .iter()
        .filter(|dependency| dependency.requirement.is_none())
        .map(|dependency| {
            format!(
                "case {name}: expected {pinned_in} to state a requirement the rules can read, got \
                 the declaration {dependency:?}"
            )
        })
        .collect();
    if component.exact {
        reports.extend(
            stated
                .iter()
                .filter(|dependency| {
                    dependency
                        .requirement
                        .as_deref()
                        .is_some_and(|requirement| !requirement.trim_start().starts_with('='))
                })
                .map(|dependency| {
                    format!(
                        "case {name}: expected {pinned_in} to pin it exactly, got the requirement \
                         {:?}, which a resolve may walk forward",
                        dependency.requirement.as_deref().unwrap_or_default()
                    )
                }),
        );
    }
    reports
}

/// What is wrong with the way `component`'s own manifest states its requirement, for a row
/// that has to state it EXACTLY: the manifest does not declare it at all, or declares it as a
/// requirement a resolve may walk forward.
fn exact_pin_reports(component: &Pinned, declared: &[Declared]) -> Vec<String> {
    if !component.exact {
        return Vec::new();
    }
    let (name, pinned_in) = (component.name, component.pinned_in);
    let stated: Vec<&Declared> = declared
        .iter()
        .filter(|dependency| dependency.locked_name == name && dependency.manifest == pinned_in)
        .collect();
    if stated.is_empty() {
        return vec![format!(
            "case {name}: expected {pinned_in} to declare it, got no declaration of it there"
        )];
    }
    stated
        .iter()
        .filter(|dependency| {
            dependency
                .requirement
                .as_deref()
                .is_none_or(|requirement| !requirement.trim_start().starts_with('='))
        })
        .map(|dependency| {
            format!(
                "case {name}: expected {pinned_in} to pin it exactly, got the requirement {:?}, \
                 which a resolve may walk forward",
                dependency.requirement.as_deref().unwrap_or_default()
            )
        })
        .collect()
}

/// The requirements no locked copy satisfies out of `declared`: the package is in the lock,
/// but every release the lock holds for it falls outside the range the manifest states.
///
/// This is the other half of what a resolve under `--locked` needs. Carrying a package of the
/// right NAME is not enough: a requirement no locked release satisfies has to be resolved
/// afresh, which rewrites the lock, which `--locked` refuses — so every target of the
/// workspace stops before anything compiles and the report names the lock rather than the
/// manifest that moved.
///
/// Conservative by construction, as the readers it is built on are: a declaration stating no
/// requirement (a path dependency, an inheritance from the root) and one stating a form
/// [`floor`] does not recognise are skipped, and a package the lock carries no copy of at all
/// is left to [`unlocked_reports`], which names that case better.
fn unsatisfied_reports(
    locked: &BTreeMap<String, BTreeSet<String>>,
    declared: &[Declared],
) -> Vec<String> {
    let mut reports: Vec<String> = declared
        .iter()
        .filter_map(|dependency| {
            let requirement = dependency.requirement.as_deref()?;
            floor(requirement)?;
            let versions = locked.get(&dependency.locked_name)?;
            if versions.iter().any(|version| admits(requirement, version)) {
                return None;
            }
            Some(format!(
                "case {}: expected a locked copy of {:?} inside the requirement {requirement:?} \
                 that manifest states, got {versions:?}",
                dependency.manifest, dependency.locked_name
            ))
        })
        .collect();
    reports.sort();
    reports.dedup();
    reports
}

#[test]
fn every_dependency_a_manifest_declares_is_carried_by_the_committed_lock() {
    let (locked, declared) = committed();
    let reports = unlocked_reports(&locked, &declared);
    assert!(
        reports.is_empty(),
        "expected the committed lock to cover every declared dependency, got {} that it does \
         not: {reports:#?}",
        reports.len()
    );
}

#[test]
fn every_declared_requirement_is_satisfied_by_a_release_the_committed_lock_holds() {
    let (locked, declared) = committed();
    // Not vacuous: the requirements are the rows of this table, so there have to be many, and
    // they have to span the forms a manifest states one in — the caret forms a resolve may
    // walk forward, and the exact and ranged forms it may not.
    let read: Vec<&Declared> = declared
        .iter()
        .filter(|dependency| {
            dependency
                .requirement
                .as_deref()
                .and_then(floor)
                .is_some_and(|_| locked.contains_key(&dependency.locked_name))
        })
        .collect();
    assert!(
        read.len() > 100,
        "expected the workspace's manifests to state requirements against locked packages, read \
         {} of them",
        read.len()
    );
    for (form, count) in [
        (
            "an exact requirement",
            read.iter()
                .filter(|dependency| {
                    dependency
                        .requirement
                        .as_deref()
                        .is_some_and(|requirement| requirement.starts_with('='))
                })
                .count(),
        ),
        (
            "a requirement stating a ceiling of its own",
            read.iter()
                .filter(|dependency| {
                    dependency
                        .requirement
                        .as_deref()
                        .is_some_and(|requirement| requirement.contains('<'))
                })
                .count(),
        ),
        (
            "a caret requirement naming a major release alone",
            read.iter()
                .filter(|dependency| {
                    dependency
                        .requirement
                        .as_deref()
                        .is_some_and(|requirement| !requirement.contains('.'))
                })
                .count(),
        ),
        (
            "a caret requirement naming a patch release",
            read.iter()
                .filter(|dependency| {
                    dependency.requirement.as_deref().is_some_and(|requirement| {
                        requirement.split('.').count() == 3 && !requirement.starts_with('=')
                    })
                })
                .count(),
        ),
    ] {
        assert!(
            count > 0,
            "case {form}: expected the requirement table to hold a row with it, got {count} of {}",
            read.len()
        );
    }

    let reports = unsatisfied_reports(&locked, &declared);
    assert!(
        reports.is_empty(),
        "expected every requirement the manifests state to be satisfied by a release the \
         committed lock holds, got {} that is not: {reports:#?}",
        reports.len()
    );
}

#[test]
fn the_reader_reports_a_requirement_no_locked_release_satisfies() {
    // A lock holding one copy of a package, two copies of another, and a release written in a
    // form no bound here places.
    let lock = "\
[[package]]\nname = \"engine\"\nversion = \"0.41.0\"\n\n\
[[package]]\nname = \"codec\"\nversion = \"0.62.2\"\n\n\
[[package]]\nname = \"codec\"\nversion = \"0.65.2\"\n\n\
[[package]]\nname = \"guest\"\nversion = \"0.4.1\"\n";
    let locked = locked_packages(lock);
    let declared = |requirement: Option<&str>, name: &str| Declared {
        key: name.to_string(),
        locked_name: name.to_string(),
        manifest: "services/sample/Cargo.toml".to_string(),
        requirement: requirement.map(str::to_string),
        subtable: false,
    };
    // Each row names what the lock holds for that package, so the case is the requirement
    // form: a satisfied one passes, one outside every locked release is reported, one of the
    // several copies satisfying it is enough, and a declaration with no readable requirement
    // or against a package the lock carries at all is left to the rules that name it better.
    for (requirement, name, reported) in [
        (Some("0.41"), "engine", false),
        (Some("=0.41.0"), "engine", false),
        (Some("0.41.1"), "engine", true),
        (Some("=0.41.1"), "engine", true),
        (Some("0.42"), "engine", true),
        (Some("1"), "engine", true),
        (Some("0.65"), "codec", false),
        (Some("0.62.2"), "codec", false),
        (Some("0.63"), "codec", true),
        (Some(">=0.3, <0.5"), "guest", false),
        (Some(">=0.5, <0.6"), "guest", true),
        (Some("*"), "engine", false),
        (None, "engine", false),
        (Some("9"), "absent", false),
    ] {
        let reports = unsatisfied_reports(&locked, &[declared(requirement, name)]);
        assert_eq!(
            !reports.is_empty(),
            reported,
            "case {requirement:?} against {name:?}: expected reported={reported}, got {reports:#?}"
        );
    }
    assert!(
        unsatisfied_reports(&locked, &[declared(Some("0.42"), "engine")])
            .iter()
            .any(|report| report.contains("services/sample/Cargo.toml")
                && report.contains("0.41.0")),
        "expected the report to name the manifest and the releases the lock holds, got {:?}",
        unsatisfied_reports(&locked, &[declared(Some("0.42"), "engine")])
    );
}

#[test]
fn each_pinned_component_is_locked_once_at_or_past_the_release_its_manifests_require() {
    let (locked, declared) = committed();
    let mut reports: Vec<String> = Vec::new();
    for component in PINNED_COMPONENTS {
        reports.extend(pin_reports(component, &locked, &declared));
    }
    assert!(
        reports.is_empty(),
        "expected one locked copy of each pinned component, at or past the release its \
         manifests require, got {} report(s): {reports:#?}",
        reports.len()
    );
}

#[test]
fn each_component_pinned_exactly_is_declared_that_way_by_the_manifest_that_pins_it() {
    let (_, declared) = committed();
    let mut reports: Vec<String> = Vec::new();
    for component in PINNED_COMPONENTS {
        reports.extend(exact_pin_reports(component, &declared));
        reports.extend(declaration_reports(component, &declared));
    }
    assert!(
        reports.is_empty(),
        "expected every pinned component to be declared by the manifest that pins it, exactly \
         where its crates are built against one release, got {} report(s): {reports:#?}",
        reports.len()
    );
    // Not vacuous: the table names the components whose release the crates around them are
    // built against, so some row has to carry that pin.
    let pinned_exactly = PINNED_COMPONENTS
        .iter()
        .filter(|component| component.exact)
        .count();
    assert!(
        pinned_exactly >= 3,
        "expected the table to name the components pinned exactly, got {pinned_exactly}"
    );
}

#[test]
fn no_service_manifest_requirement_admits_a_release_the_workspace_refuses() {
    let (_, declared) = committed();
    let mut reports: Vec<String> = Vec::new();
    for component in PINNED_COMPONENTS {
        reports.extend(requirement_reports(component, &declared));
    }
    assert!(
        reports.is_empty(),
        "expected no service manifest to state a requirement admitting a release this \
         workspace pins away from, got {} report(s): {reports:#?}",
        reports.len()
    );
    // Not vacuous: the service manifests do declare the pinned components, so the rule is
    // read over real requirements rather than over an empty set.
    let read = PINNED_COMPONENTS
        .iter()
        .filter(|component| {
            declared.iter().any(|dependency| {
                dependency.locked_name == component.name
                    && dependency.manifest.starts_with("services/")
                    && dependency.requirement.is_some()
            })
        })
        .count();
    assert!(
        read >= 5,
        "expected the service manifests to state requirements for the pinned components, got \
         {read} of {}",
        PINNED_COMPONENTS.len()
    );
}

#[test]
fn no_manifest_declares_a_dependency_in_a_form_the_reader_cannot_read() {
    let (_, declared) = committed();
    let unreadable: Vec<String> = declared
        .iter()
        .filter(|dependency| dependency.subtable)
        .map(|dependency| {
            format!(
                "case {}: {:?} is declared as a [dependencies.<name>] sub-table, a form this \
                 reader takes no requirement out of",
                dependency.manifest, dependency.key
            )
        })
        .collect();
    assert!(
        unreadable.is_empty(),
        "expected every dependency to be declared in a form the requirement rules can read, \
         got {} that is not: {unreadable:#?}",
        unreadable.len()
    );
}

#[test]
fn the_readers_report_a_lock_that_omits_a_dependency_or_holds_two_copies() {
    // A lock holding ONE copy of a component, and a manifest declaring it in each of the
    // forms the reader recognises.
    let one_copy = "\
[[package]]\nname = \"engine\"\nversion = \"0.41.0\"\n\n\
[[package]]\nname = \"other\"\nversion = \"1.0.0\"\n";
    let locked = locked_packages(one_copy);
    let declared = vec![
        Declared {
            key: "engine".to_string(),
            locked_name: "engine".to_string(),
            manifest: "a/Cargo.toml".to_string(),
            requirement: Some("0.41".to_string()),
            subtable: false,
        },
        Declared {
            key: "missing".to_string(),
            locked_name: "missing".to_string(),
            manifest: "b/Cargo.toml".to_string(),
            requirement: Some("1".to_string()),
            subtable: false,
        },
    ];

    // The lock covers one declaration and not the other, and says which manifest declared
    // what it does not carry.
    let reports = unlocked_reports(&locked, &declared);
    assert_eq!(
        reports.len(),
        1,
        "expected exactly the missing dependency to be reported, got {reports:#?}"
    );
    assert!(
        reports[0].contains("b/Cargo.toml") && reports[0].contains("missing"),
        "expected the report to name the manifest and the dependency, got {reports:#?}"
    );

    // The row under test, as the pinned-component table states one: its floor is the
    // release the manifest that pins it names.
    let engine = Pinned {
        name: "engine",
        pinned_in: "a/Cargo.toml",
        floor: Some("0.41.0"),
        below: Some("0.43.0"),
        declared_by_its_manifest: true,
        exact: false,
    };

    // One copy at the required release is no report at all…
    assert!(
        pin_reports(&engine, &locked, &declared).is_empty(),
        "expected one locked copy at the required release to pass, got {:?}",
        pin_reports(&engine, &locked, &declared)
    );

    // …a SECOND copy is one…
    let two_copies = format!("{one_copy}\n[[package]]\nname = \"engine\"\nversion = \"0.37.0\"\n");
    let reports = pin_reports(&engine, &locked_packages(&two_copies), &declared);
    assert!(
        reports.iter().any(|report| report.contains("ONE locked copy")),
        "expected a second locked copy to be reported, got {reports:#?}"
    );

    // …and so is a copy below the release the row and the manifest require.
    let older = "[[package]]\nname = \"engine\"\nversion = \"0.37.0\"\n";
    let reports = pin_reports(&engine, &locked_packages(older), &declared);
    assert!(
        reports.iter().any(|report| report.contains("requires")),
        "expected a copy below the required release to be reported, got {reports:#?}"
    );
    assert!(
        reports
            .iter()
            .any(|report| report.contains("first release this workspace may link")),
        "expected the row's own floor to be reported as well, got {reports:#?}"
    );

    // A component the lock holds no copy of at all is reported too.
    let reports = pin_reports(
        &engine,
        &locked_packages("[[package]]\nname = \"other\"\nversion = \"1.0.0\"\n"),
        &declared,
    );
    assert!(
        reports.iter().any(|report| report.contains("got none")),
        "expected a component with no locked copy to be reported, got {reports:#?}"
    );

    // A copy AT OR PAST the release the row refuses is reported: a floor alone would admit
    // it.
    let refused = "[[package]]\nname = \"engine\"\nversion = \"0.43.0\"\n";
    let reports = pin_reports(&engine, &locked_packages(refused), &declared);
    assert!(
        reports
            .iter()
            .any(|report| report.contains("may NOT link")),
        "expected a copy at the refused release to be reported, got {reports:#?}"
    );

    // A copy whose release no bound can place — a pre-release — is reported rather than
    // compared, so a bound cannot be passed by reading part of a release as nothing.
    let prerelease = "[[package]]\nname = \"engine\"\nversion = \"0.41.0-rc.1\"\n";
    let reports = pin_reports(&engine, &locked_packages(prerelease), &declared);
    assert!(
        reports
            .iter()
            .any(|report| report.contains("three plain numbers wide")),
        "expected a pre-release copy to be reported, got {reports:#?}"
    );
    for (version, readable) in [
        ("0.41.0", true),
        ("1.0.157", true),
        ("2", true),
        ("0.41.0-rc.1", false),
        ("0.41.0+build.5", false),
        ("0.41.0.1", false),
    ] {
        assert_eq!(
            readable_release(version).is_some(),
            readable,
            "case {version:?}: expected readable = {readable}"
        );
    }

    // A service manifest whose REQUIREMENT admits a release the row pins away from is
    // reported, which is the state a lock refresh resolves from — below the floor…
    let below_floor = vec![Declared {
        key: "engine".to_string(),
        locked_name: "engine".to_string(),
        manifest: "services/one/Cargo.toml".to_string(),
        requirement: Some(">=0.37, <0.43".to_string()),
        subtable: false,
    }];
    let reports = requirement_reports(&engine, &below_floor);
    assert!(
        reports
            .iter()
            .any(|report| report.contains("admits a release below")),
        "expected a requirement admitting a release below the floor to be reported, got \
         {reports:#?}"
    );
    // …and at the refused release.
    let admits_refused = vec![Declared {
        key: "engine".to_string(),
        locked_name: "engine".to_string(),
        manifest: "services/one/Cargo.toml".to_string(),
        requirement: Some(">=0.41, <0.44".to_string()),
        subtable: false,
    }];
    let reports = requirement_reports(&engine, &admits_refused);
    assert!(
        reports.iter().any(|report| report.contains("may not link")),
        "expected a requirement admitting the refused release to be reported, got {reports:#?}"
    );
    // The requirement the workspace actually states is reported by neither rule, and a
    // requirement in a manifest a fix may not edit is left to the row's own floor.
    let pinned_service = vec![
        Declared {
            key: "engine".to_string(),
            locked_name: "engine".to_string(),
            manifest: "services/one/Cargo.toml".to_string(),
            requirement: Some("0.41".to_string()),
            subtable: false,
        },
        Declared {
            key: "engine".to_string(),
            locked_name: "engine".to_string(),
            manifest: "vendor/two/Cargo.toml".to_string(),
            requirement: Some(">=0.37, <0.43".to_string()),
            subtable: false,
        },
    ];
    assert!(
        requirement_reports(&engine, &pinned_service).is_empty(),
        "expected the stated requirement to pass, got {:?}",
        requirement_reports(&engine, &pinned_service)
    );

    // What a requirement ADMITS, read the way cargo resolves one: an exact requirement is
    // one release, a stated range stops at its own ceiling, and a bare requirement is the
    // caret range — which is why a caret on 0.16 admits 0.16.10.
    for (requirement, version, admitted) in [
        ("=0.16.5", "0.16.5", true),
        ("=0.16.5", "0.16.10", false),
        ("0.16", "0.16.10", true),
        ("0.16", "0.17.0", false),
        ("1", "1.0.157", true),
        ("1", "2.0.0", false),
        (">=0.37, <0.43", "0.42.0", true),
        (">=0.37, <0.43", "0.43.0", false),
    ] {
        assert_eq!(
            admits(requirement, version),
            admitted,
            "case {requirement:?} against {version:?}: expected admitted={admitted}"
        );
    }

    // A row that has to be pinned EXACTLY is reported when its manifest states a
    // requirement a resolve may walk forward, and passes on an exact one.
    let exactly = Pinned {
        name: "engine",
        pinned_in: "a/Cargo.toml",
        floor: Some("0.41.0"),
        below: None,
        declared_by_its_manifest: true,
        exact: true,
    };
    let reports = exact_pin_reports(&exactly, &declared);
    assert!(
        reports.iter().any(|report| report.contains("pin it exactly")),
        "expected a requirement that is not exact to be reported, got {reports:#?}"
    );
    let pinned = vec![Declared {
        key: "engine".to_string(),
        locked_name: "engine".to_string(),
        manifest: "a/Cargo.toml".to_string(),
        requirement: Some("=0.41.0".to_string()),
        subtable: false,
    }];
    assert!(
        exact_pin_reports(&exactly, &pinned).is_empty(),
        "expected an exact requirement to pass, got {:?}",
        exact_pin_reports(&exactly, &pinned)
    );
    assert!(
        exact_pin_reports(&exactly, &[])
            .iter()
            .any(|report| report.contains("no declaration of it there")),
        "expected a manifest that declares it nowhere to be reported"
    );
    // And the declaration rule reports the same absence for a row its manifest must declare,
    // plus a declaration that states no requirement the rules can read.
    assert!(
        declaration_reports(&engine, &[])
            .iter()
            .any(|report| report.contains("no declaration of it there")),
        "expected a row its manifest must declare to be reported when it declares it nowhere"
    );
    let inherited = vec![Declared {
        key: "engine".to_string(),
        locked_name: "engine".to_string(),
        manifest: "a/Cargo.toml".to_string(),
        requirement: None,
        subtable: false,
    }];
    assert!(
        declaration_reports(&engine, &inherited)
            .iter()
            .any(|report| report.contains("a requirement the rules can read")),
        "expected a declaration with no readable requirement to be reported, got {:?}",
        declaration_reports(&engine, &inherited)
    );

    // The declaration reader sees every form the requirement rules read, and marks the one
    // form it cannot: a bare requirement, an inline table that runs over several lines, a
    // renamed crate, and a `[dependencies.<name>]` sub-table. Read as TEXT, so this oracle
    // writes nothing anywhere.
    let manifest = "\
[package]\nname = \"sample\"\n\n\
[dependencies]\nengine = \"0.41\"\nwide = { version = \"2\", features = [\n  \"one\",\n  \"two\",\n] }\n\
renamed = { package = \"real\", version = \"3\" }\n\n\
[dependencies.subtabled]\nversion = \"4\"\n\n\
[profile.release]\nengine = \"not a dependency\"\n";
    let read = declarations_in(manifest, "sample/Cargo.toml");
    let names: Vec<&str> = read
        .iter()
        .map(|dependency| dependency.locked_name.as_str())
        .collect();
    assert_eq!(
        names,
        vec!["engine", "wide", "real", "subtabled"],
        "expected every dependency form and nothing from another table, got {read:#?}"
    );
    assert_eq!(
        read.iter()
            .map(|dependency| dependency.requirement.clone())
            .collect::<Vec<Option<String>>>(),
        vec![
            Some("0.41".to_string()),
            Some("2".to_string()),
            Some("3".to_string()),
            None
        ],
        "expected each declaration's requirement, got {read:#?}"
    );
    assert_eq!(
        read.iter()
            .map(|dependency| dependency.subtable)
            .collect::<Vec<bool>>(),
        vec![false, false, false, true],
        "expected the sub-table form to be the one marked unreadable, got {read:#?}"
    );
}
