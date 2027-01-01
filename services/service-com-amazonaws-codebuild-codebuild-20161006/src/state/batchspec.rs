// SPDX-License-Identifier: CC0-1.0

//! The batch build specification: which builds a batch build is made of.
//!
//! `StartBuildBatch` starts "a batch build for a project", and which builds that batch
//! fans out into is declared by the `batch` section of the project's buildspec — the
//! section CodeBuild reads in the batch's `DOWNLOAD_BATCHSPEC` phase, and the only place
//! the identifiers of a batch's build groups are written. A `BuildGroup` reports exactly
//! those three declared members (`identifier`, `dependsOn`, `ignoreFailure`) beside the
//! summary of the build that ran for it, so this module turns the declaration into the
//! groups and nothing else: the builds themselves are minted by the handler, from the
//! project, the way a single build is — with what the entry declares for ITS build (the
//! `buildspec` it runs and the `env/variables` its environment carries) written over the
//! configuration the batch resolved ([`super::batch_group_build`]).
//!
//! The buildspec is YAML, parsed with `yaml-rust2` — the pure-Rust YAML 1.2
//! implementation the other services in this workspace read caller-supplied YAML with —
//! rather than scanned as text. YAML 1.2 is a superset of JSON, so a buildspec written
//! as JSON (the `cdk.json`-style form CodeBuild also accepts) reads through the same
//! parser.

/// One build a batchspec declares, as the `BuildGroup` members it fixes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchBuildDeclaration {
    /// The group's `identifier`, which is what the declaration is keyed by.
    pub identifier: String,
    /// The identifiers this group's build waits for — `depend-on` in the batchspec, as the
    /// buildspec reference writes that member, and `BuildGroup$dependsOn` on the wire. Empty
    /// when it waits for nothing, which is what a `build-list` entry declares.
    pub depends_on: Vec<String>,
    /// Whether a failure of this group is ignored — `ignore-failure` in the batchspec,
    /// `BuildGroup$ignoreFailure` on the wire, whose modelled default is `false`.
    pub ignore_failure: bool,
    /// The buildspec this group's build runs instead of the project's, when the entry
    /// names one (`buildspec` in the batchspec, which `StartBuild`'s
    /// `buildspecOverride` is the per-build equivalent of).
    pub buildspec: Option<String>,
    /// The variables the entry's own `env/variables` block declares, in declaration order:
    /// the environment THIS group's build runs with, which is the project's with these
    /// written over it ([`super::batch_group_build`]).
    pub variables: Vec<(String, String)>,
}

/// The batchspec member a build-graph entry names the groups it waits for under.
///
/// The buildspec reference writes it `depend-on`, which is the spelling a batchspec declares
/// a dependency with; `BuildGroup$dependsOn` is how the API reports the same member.
const DEPEND_ON_KEY: &str = "depend-on";

/// The batchspec member an entry declares the environment of ITS group under, and the
/// variables block of it — `env/variables`, as the buildspec reference writes them.
const ENV_KEY: &str = "env";
/// See [`ENV_KEY`].
const VARIABLES_KEY: &str = "variables";

/// How many build groups one batch build may fan out into here.
///
/// A batchspec is caller-supplied text, and the builds a batch declares are records this
/// store keeps, so the declaration is also a growth site: THIS NUMBER IS THE
/// EMULATOR'S. AWS bounds the same thing per batch with
/// `BatchRestrictions$maximumBuildsAllowed`, which a project may set lower, and this
/// ceiling is what bounds a batch whose configuration sets nothing.
pub const MAX_BATCH_BUILD_GROUPS: usize = 100;

/// What CodeBuild states as the reason a batchspec declares more builds than the batch
/// may fan out into, carried by the modelled `InvalidInputException`.
///
/// The only variable part is the ceiling itself, from the one constant that holds it; the
/// batchspec is the caller's own text and nothing of it reaches the wire.
pub fn too_many_batch_build_groups_message() -> String {
    format!(
        "Invalid input: a batch build may declare no more than {MAX_BATCH_BUILD_GROUPS} builds"
    )
}

/// How much of a buildspec is read for its batch section. THIS NUMBER IS THE EMULATOR'S:
/// `ProjectSource$buildspec` carries no `@length`, so the text is the caller's alone and
/// the parse below is bounded by this rather than by the model. It is far above any real
/// buildspec.
const MAX_BATCHSPEC_BYTES: usize = 64 * 1024;

/// How deeply a buildspec read here may nest. THIS NUMBER IS THE EMULATOR'S, and it is
/// what keeps the loader's own recursion in range: the loader descends once per nested
/// collection, so a document nested arbitrarily deep would exhaust the stack of the
/// thread serving the request. Far above any real buildspec, whose batch section nests a
/// handful of levels.
const MAX_BATCHSPEC_NESTING: usize = 64;

/// How many flow-collection indicators a buildspec read here may OPEN at all. THIS
/// NUMBER IS THE EMULATOR'S, and it is what bounds the loader's recursion BEFORE a
/// loader runs: a flow collection needs one `[` or `{` per level and no indentation, so a
/// document's flow nesting can be no deeper than the indicators it carries. Counted
/// without regard for quoting or comments, which can only make the count too HIGH — an
/// over-count refuses a document and never admits one — and the document's exact nesting
/// is then confirmed against [`MAX_BATCHSPEC_NESTING`] by [`structure_within_bounds`].
/// It is far above any real buildspec's flow collections, and far below a depth the
/// thread serving a request could not descend.
const MAX_BATCHSPEC_FLOW_INDICATORS: usize = 2048;

/// Whether `buildspec` is inside the SIZE, INDENTATION and FLOW-INDICATOR bounds the
/// parse below is given, checked WITHOUT parsing anything: its size, how deeply any one
/// line indents (a block collection needs one indentation step, or one `-`/`?`
/// indicator, per level, so the widest leading run bounds the block nesting), and how
/// many flow collections it opens at all ([`MAX_BATCHSPEC_FLOW_INDICATORS`], which bounds
/// the flow nesting the same way).
///
/// Together these bound every descent a parse can make before one is made. What they
/// cannot answer is the document's EXACT nesting — a `]` or `}` byte inside a quoted
/// scalar or a comment closes nothing, so a scan that decremented on one would read a
/// deep document as shallow. That question is the parser's, and
/// [`structure_within_bounds`] puts it to the parser.
///
/// The lines are the SCANNER's lines: YAML breaks a line at a line feed, at a carriage
/// return followed by one, and at a carriage return ALONE, so this scan breaks them the
/// same way. A scan that only broke at line feeds would measure a document written with
/// carriage returns alone as one long line, whose leading run is its first line's — and a
/// bound that did not see the indentation of the deepest line is no bound on the block
/// nesting the loader would descend.
fn within_size_bounds(buildspec: &str) -> bool {
    if buildspec.len() > MAX_BATCHSPEC_BYTES {
        return false;
    }
    let opened = buildspec
        .bytes()
        .filter(|byte| matches!(byte, b'[' | b'{'))
        .count();
    if opened > MAX_BATCHSPEC_FLOW_INDICATORS {
        return false;
    }
    buildspec.split(['\n', '\r']).all(|line| {
        line.bytes()
            .take_while(|byte| matches!(byte, b' ' | b'\t' | b'-' | b'?'))
            .count()
            <= MAX_BATCHSPEC_NESTING
    })
}

/// Why a buildspec could not be read as the document a build runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnreadableBuildspec {
    /// The text is not YAML, and this is what the PARSER answered about it: its own
    /// diagnostic, worded the way a build reports it.
    Diagnostic(String),
    /// The text parses as YAML, but is not read here: it holds no document, its one
    /// document is not a mapping, or it falls outside the bounds this parse is given.
    NotRead,
    /// The text IS the document a build runs, and one of the values it declares is not one
    /// that member takes — so there is no build to make of it, and this states which value:
    /// the sentence the phase that reads the specification reports.
    Invalid(String),
}

/// How a buildspec parse refusal is worded: the problem the parser named, and the line
/// of the parse MARK it named it at.
///
/// CodeBuild hands the caller its YAML parser's OWN diagnostic, so the wording is the
/// parser's and the position is the one it reports. The parser this crate reads YAML
/// with is a reimplementation of the same C scanner CodeBuild's wording comes from, so
/// most of its problems are already worded identically ("mapping values are not allowed
/// in this context"); [`CHARACTER_STARTS_NO_TOKEN`] are the ones it words its own way,
/// and each of them is the one refusal that family states as a character that can start
/// no token. Every other family passes through as this parser words it, which can be
/// shorter than the C scanner's phrasing of the same problem ("expected ',' or ']'"
/// against "did not find expected ',' or ']'").
const CANNOT_START_ANY_TOKEN: &str = "found character that cannot start any token";

/// The ways this crate's parser words [`CANNOT_START_ANY_TOKEN`]: a TAB where block
/// indentation belongs — which it words two ways, by whether the tab interrupts a scalar
/// — and any other character that opens no token.
const CHARACTER_STARTS_NO_TOKEN: [&str; 3] =
    ["tabs disallowed", "found a tab", "unexpected character"];

/// The clause a libyaml-style diagnostic states the construct it was scanning in, before
/// the problem itself.
const SCANNING_CONTEXT_PREFIX: &str = "while ";

/// The parser's diagnostic as a build reports it: the PROBLEM the parser named and the
/// line of the MARK it named it at.
///
/// A libyaml-style diagnostic states the construct the parser was scanning before the
/// problem itself ("while scanning …, <problem>"); only the problem and the source
/// position are reported, so a leading context clause of that form is dropped.
///
/// The position is the mark's line as the diagnostic numbers it, which counts the
/// document's FIRST line as line 0 — the parser here numbers the same mark from one, so
/// the line it reports is one more than the diagnostic's.
fn parser_diagnostic(error: &::yaml_rust2::ScanError) -> String {
    let info = error.info();
    let problem = info
        .starts_with(SCANNING_CONTEXT_PREFIX)
        .then(|| info.split_once(", "))
        .flatten()
        .map_or(info, |(_context, problem)| problem);
    let problem = if CHARACTER_STARTS_NO_TOKEN
        .iter()
        .any(|worded| problem.starts_with(worded))
    {
        CANNOT_START_ANY_TOKEN
    } else {
        problem
    };
    let mark_line = error.marker().line().saturating_sub(1);
    format!("{problem} at line {mark_line}")
}

/// Whether `buildspec`'s own STRUCTURE is inside the bounds the loader is given, read
/// from the parser's event stream: it nests no deeper than [`MAX_BATCHSPEC_NESTING`] and
/// it uses no YAML ALIAS.
///
/// Asked only of a document [`within_size_bounds`] has already accepted, so the descent
/// this walk itself makes is bounded before it starts: no accepted document can open more
/// than [`MAX_BATCHSPEC_FLOW_INDICATORS`] flow collections or indent further than
/// [`MAX_BATCHSPEC_NESTING`]. What this walk adds is the EXACT answer, which only the
/// parser has: it knows which bracket is structure and which is text, so the running
/// maximum of the collections it reports starting and ending is the document's real
/// nesting — counted before any TREE exists.
///
/// The ALIAS is the other question only the parser can answer: `yaml-rust2`'s loader
/// RESOLVES an alias by copying the anchored node, so by the time a tree exists the
/// expansion has already happened, and a short chain of nested aliases expands without
/// bound; the event stream reports an alias and copies nothing. An anchor no alias refers
/// to expands nothing and is accepted.
///
/// A document that does not parse is outside these bounds too, and what the parser
/// answered about it is handed back so the reading that failed can report it.
fn structure_within_bounds(buildspec: &str) -> Result<(), UnreadableBuildspec> {
    #[derive(Default)]
    struct Structure {
        depth: usize,
        deepest: usize,
        saw_alias: bool,
    }
    impl ::yaml_rust2::parser::EventReceiver for Structure {
        fn on_event(&mut self, event: ::yaml_rust2::parser::Event) {
            match event {
                ::yaml_rust2::parser::Event::SequenceStart(..)
                | ::yaml_rust2::parser::Event::MappingStart(..) => {
                    self.depth = self.depth.saturating_add(1);
                    self.deepest = self.deepest.max(self.depth);
                }
                ::yaml_rust2::parser::Event::SequenceEnd
                | ::yaml_rust2::parser::Event::MappingEnd => {
                    self.depth = self.depth.saturating_sub(1);
                }
                ::yaml_rust2::parser::Event::Alias(_) => self.saw_alias = true,
                _ => {}
            }
        }
    }

    let mut structure = Structure::default();
    ::yaml_rust2::parser::Parser::new_from_str(buildspec)
        .load(&mut structure, true)
        .map_err(|error| UnreadableBuildspec::Diagnostic(parser_diagnostic(&error)))?;
    if structure.saw_alias || structure.deepest > MAX_BATCHSPEC_NESTING {
        return Err(UnreadableBuildspec::NotRead);
    }
    Ok(())
}

/// The builds the `batch` section of `buildspec` declares, in the order it declares
/// them, reading at most one PAST [`MAX_BATCH_BUILD_GROUPS`].
///
/// The entry past the ceiling is what lets the caller of this function tell a batchspec
/// that is within the ceiling from one that exceeds it, so a batch declaring too many
/// builds is REFUSED rather than quietly fanned out into a short list.
///
/// Two of the batchspec's build types declare their builds by identifier and are read
/// here:
///
/// * `build-list` — a list of entries, each with its own `identifier`, run in parallel;
/// * `build-graph` — the same entries plus `depend-on`, which orders them.
///
/// The third, `build-matrix`, declares no identifier of its own (CodeBuild derives one
/// per combination of the matrix's values), so it declares no build group this reading
/// can name and contributes none.
///
/// A buildspec that does not parse, carries no `batch` section, declares no entry with an
/// identifier, or falls outside the bounds this parse is given
/// ([`within_parse_bounds`], [`uses_an_alias`]) yields an empty list: there is then no
/// batch to fan out, which is what the handler reports rather than inventing a group.
pub fn batch_build_declarations(buildspec: &str) -> Vec<BatchBuildDeclaration> {
    let Ok(document) = buildspec_document(buildspec) else {
        return Vec::new();
    };
    let Some(batch) = document.as_hash().and_then(|root| mapping_get(root, "batch")) else {
        return Vec::new();
    };
    let Some(batch) = batch.as_hash() else {
        return Vec::new();
    };
    ["build-list", "build-graph"]
        .into_iter()
        .filter_map(|build_type| mapping_get(batch, build_type))
        .filter_map(::yaml_rust2::Yaml::as_vec)
        .flatten()
        .filter_map(declaration_of)
        .take(MAX_BATCH_BUILD_GROUPS.saturating_add(1))
        .collect()
}

/// One batchspec entry as the build group it declares, or `None` when it names no
/// identifier — an entry CodeBuild has no way to address, and so no way to report.
fn declaration_of(entry: &::yaml_rust2::Yaml) -> Option<BatchBuildDeclaration> {
    let entry = entry.as_hash()?;
    let identifier = scalar_string(mapping_get(entry, "identifier")?)?;
    if identifier.is_empty() {
        return None;
    }
    Some(BatchBuildDeclaration {
        identifier,
        depends_on: declared_strings(mapping_get(entry, DEPEND_ON_KEY)),
        // `BuildGroup$ignoreFailure` carries the modelled default `false`, so an entry
        // that declares nothing declares a failure that is not ignored.
        ignore_failure: mapping_get(entry, "ignore-failure")
            .and_then(::yaml_rust2::Yaml::as_bool)
            .unwrap_or(false),
        buildspec: mapping_get(entry, "buildspec").and_then(scalar_string),
        variables: declared_variables(entry),
    })
}

/// The variables one batchspec entry's `env/variables` block declares, in declaration order
/// — empty for an entry that declares no environment of its own.
///
/// A value written unquoted, as a number or as a boolean is the value that variable is worth,
/// the way every other batchspec scalar is read ([`scalar_string`]).
fn declared_variables(entry: &::yaml_rust2::yaml::Hash) -> Vec<(String, String)> {
    let Some(declared) = mapping_get(entry, ENV_KEY)
        .and_then(::yaml_rust2::Yaml::as_hash)
        .and_then(|env| mapping_get(env, VARIABLES_KEY))
        .and_then(::yaml_rust2::Yaml::as_hash)
    else {
        return Vec::new();
    };
    declared
        .iter()
        .filter_map(|(name, value)| Some((scalar_string(name)?, scalar_string(value)?)))
        .filter(|(name, _)| !name.is_empty())
        .collect()
}

/// The identifier of the build group a batch build runs its SOURCE DOWNLOAD in.
///
/// Recorded behaviour of a batch build read: a batch's `buildGroups` carries one group
/// per build its batchspec declared AND, first, a group under this identifier — the build
/// CodeBuild runs for the batch itself to fetch the source its declared builds are then
/// built from. It is not declared by the batchspec, so it is the batch's own group rather
/// than one [`batch_build_declarations`] can read.
pub const SOURCE_DOWNLOAD_IDENTIFIER: &str = "DOWNLOAD_SOURCE";

/// The specification the source-download build runs: the buildspec version marker and no
/// phase at all.
///
/// That build's work is fetching the source, not building it — the project's own phases
/// run in the builds the batchspec declares — so it runs a specification that declares no
/// command.
const SOURCE_DOWNLOAD_BUILDSPEC: &str = "version: 0.2";

/// The build group a batch build runs its source download in
/// ([`SOURCE_DOWNLOAD_IDENTIFIER`]), as the same declaration a batchspec entry produces:
/// it waits for nothing (it is what everything else waits for), its failure is not
/// ignored (nothing the batch declared could be built without the source), and it runs
/// [`SOURCE_DOWNLOAD_BUILDSPEC`].
pub fn source_download_declaration() -> BatchBuildDeclaration {
    BatchBuildDeclaration {
        identifier: SOURCE_DOWNLOAD_IDENTIFIER.to_string(),
        depends_on: Vec::new(),
        ignore_failure: false,
        buildspec: Some(SOURCE_DOWNLOAD_BUILDSPEC.to_string()),
        // The batch's own group declares no environment of its own: it runs the one the
        // batch resolved.
        variables: Vec::new(),
    }
}

/// How many declared builds each of `declarations` waits behind — its LEVEL in the
/// dependency graph the batchspec's `depend-on` members describe, aligned with
/// `declarations`.
///
/// A build group "depends on" the groups it names, so a group naming none is at level 0
/// and every other group sits one level below the deepest group it waits for. That is
/// what paces an emulated batch: the groups of one level are started together, and the
/// batch itself finishes after its deepest level has.
///
/// Computed by relaxation rather than by walking the graph, so a `depend-on` that names
/// an identifier nothing declares (which constrains nothing) or forms a cycle (which no
/// real batch can run) still terminates: one pass per declaration is enough to settle
/// every level of an acyclic graph, and a cyclic one simply stops there.
pub fn declaration_levels(declarations: &[BatchBuildDeclaration]) -> Vec<usize> {
    let mut levels = vec![0usize; declarations.len()];
    for _ in 0..declarations.len() {
        let settled = levels.clone();
        for (index, declaration) in declarations.iter().enumerate() {
            let level = declaration
                .depends_on
                .iter()
                .filter_map(|parent| {
                    declarations
                        .iter()
                        .position(|declared| &declared.identifier == parent)
                        .map(|parent| settled[parent] + 1)
                })
                .max()
                .unwrap_or(0);
            levels[index] = levels[index].max(level);
        }
    }
    levels
}

/// The one document of `buildspec`, when it is YAML inside the bounds this parse is
/// given ([`within_size_bounds`], [`structure_within_bounds`]) — the single reading every
/// part of a buildspec is taken from, so the batch section and the phases come off the
/// same bounded parse. A text that is not read answers WHY, so a reading that has to
/// report the refusal can state what the parser said about it.
pub(super) fn buildspec_document(
    buildspec: &str,
) -> Result<::yaml_rust2::Yaml, UnreadableBuildspec> {
    if !within_size_bounds(buildspec) {
        return Err(UnreadableBuildspec::NotRead);
    }
    structure_within_bounds(buildspec)?;
    let mut documents = ::yaml_rust2::YamlLoader::load_from_str(buildspec)
        .map_err(|error| UnreadableBuildspec::Diagnostic(parser_diagnostic(&error)))?;
    if documents.is_empty() {
        return Err(UnreadableBuildspec::NotRead);
    }
    Ok(documents.remove(0))
}

/// A buildspec member that takes a LIST OF STRINGS, as the strings it names in declaration
/// order: the sequence it declares, or the single scalar that names a one-entry list — a
/// member written as one scalar names the same one entry the one-entry sequence does — and
/// nothing at all for a member the document does not declare.
///
/// The one reading of such a member, shared by the batchspec's `depend-on` and by the
/// buildspec's path lists ([`super::buildspec`]).
pub(super) fn declared_strings(declared: Option<&::yaml_rust2::Yaml>) -> Vec<String> {
    let Some(declared) = declared else {
        return Vec::new();
    };
    declared
        .as_vec()
        .map(|listed| listed.iter().filter_map(scalar_string).collect())
        .or_else(|| scalar_string(declared).map(|only| vec![only]))
        .unwrap_or_default()
}

/// Look `key` up in a YAML mapping.
pub(super) fn mapping_get<'doc>(
    map: &'doc ::yaml_rust2::yaml::Hash,
    key: &str,
) -> Option<&'doc ::yaml_rust2::Yaml> {
    map.iter()
        .find(|(member, _)| member.as_str() == Some(key))
        .map(|(_, value)| value)
}

/// A batchspec scalar as the string it reads as — an identifier written unquoted, as a
/// number or as a boolean is the same identifier.
pub(super) fn scalar_string(value: &::yaml_rust2::Yaml) -> Option<String> {
    match value {
        ::yaml_rust2::Yaml::String(text) | ::yaml_rust2::Yaml::Real(text) => Some(text.clone()),
        ::yaml_rust2::Yaml::Integer(number) => Some(number.to_string()),
        ::yaml_rust2::Yaml::Boolean(flag) => Some(flag.to_string()),
        _ => None,
    }
}
