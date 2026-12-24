// SPDX-License-Identifier: CC0-1.0

//! The MODULES a .zip deployment package holds, read out of the bytes the store keeps.
//!
//! A `Zip` function's code is "a .zip file archive" whose entries are the files the
//! handler's module is imported from, so running one starts by reading those entries. The
//! archive is read ENTIRELY in memory: no entry is written to a host path, and nothing
//! outside this process's memory is opened for it.
//!
//! Three bounds are applied while reading, all of them on what this process holds rather
//! than on what the archive DECLARES, because the declared sizes are the caller's:
//!
//! * [`MAX_PACKAGE_ENTRIES`] entries of an archive are EXAMINED by one read, so an archive
//!   with a very large directory cannot make a very large read, and the same figure bounds how
//!   many entries the mounts of one invocation HOLD ([`ReadBudget`]) — each entry charged to
//!   that budget ONCE, by the read that keeps it, so the several reads one mount is made of
//!   (its modules, its text data, its bytes) do not charge the same file several times and a
//!   package of many files has every file it ships held;
//! * [`MAX_UNZIPPED_BYTES`] of INFLATED bytes are read across the mounts of one invocation,
//!   counted as they are produced and capped per entry by what is left of the budget, so a
//!   small archive that inflates to a large one stops at the cap rather than filling memory.
//!   The figure is the service's OWN published ceiling on what a function's files come to
//!   unzipped, which is what the create and the update refuse a function above, so every file
//!   of a function this emulator admits is read WHOLE and none is held cut short.
//!
//! Only entries that are SOURCE the engine running the package can compile — one of its
//! suffixes ([`PYTHON_SUFFIXES`], [`JAVASCRIPT_SUFFIXES`]) and valid UTF-8 — are kept as
//! MODULES, because a source file is the only thing this emulator's in-process engines can
//! import: a compiled artefact or a native extension shipped in the package is NOT loaded
//! (nothing here loads a host library), so a handler that needs one fails to import exactly
//! as it would if the file were absent, and nothing is reported as having run.
//!
//! The other entries are the package's own DATA — the files a package ships beside its
//! modules and reads back rather than imports — and are read as that ([`data_entries`]),
//! under the same three bounds and out of what is LEFT of the budget once the modules have
//! been read, so a package's modules are never crowded out by its data.
//!
//! A data entry whose bytes are not text is a file of the package all the same — a layer's
//! archive, an image, a packed table — so it is read as the BYTES it is
//! ([`binary_entries`]), carried as their base64 because every held entry travels to a run as
//! text. Nothing decodes it lossily and nothing imports it: it is a file of the execution
//! environment's filesystem, at its own path under the mount it came from.

use ::base64::Engine as _;

/// One module of a deployment package: the archive-relative path it was stored under and
/// its source text.
#[derive(Debug, Clone)]
pub struct PackageModule {
    /// The entry's path inside the archive, with `\` normalised to `/` and any leading
    /// `./` removed, so `import` resolves the same name a real runtime would resolve.
    pub path: String,
    /// The entry's source text.
    pub source: String,
}

/// Why a deployment package yields no modules to run.
#[derive(Debug, Clone)]
pub enum PackageFault {
    /// This emulator holds no bytes for the package (an S3 object or a container image it
    /// does not resolve), so there is nothing to read.
    NotHeld,
    /// The bytes this emulator holds are not a readable .zip archive.
    Unreadable(String),
}

/// How many entries of one archive one read EXAMINES, and how many entries the mounts of one
/// invocation HOLD ([`ReadBudget`]).
///
/// The SERVICE publishes no ceiling on how many FILES a deployment package or a layer holds —
/// what it publishes is the bytes ([`MAX_UNZIPPED_BYTES`]) — and a layer that ships a dependency
/// tree, an icon set or a per-locale table is thousands of small entries, every one of which
/// "Lambda extracts … into the `/opt` directory". So this is the HOST's figure alone: the paths
/// and the held bytes of that many entries are what this process keeps per environment, far
/// above the entries a real package and its layers come to and far below what a declared
/// directory of an archive inside the published zipped limit could name.
///
/// An archive of many small files is therefore mounted rather than cut off: a layer that ships a
/// PROGRAM beside thousands of modules has that program in the execution environment, which is
/// what a handler starting it as a child process finds ([`super::guest_aws_cli`]).
pub const MAX_PACKAGE_ENTRIES: usize = 16_384;

/// How many INFLATED bytes are read across the mounts of ONE invocation.
///
/// The figure is the ceiling the SERVICE itself publishes for the files a function has: "the
/// unzipped deployment package size" quota ([`crate::state::CODE_SIZE_UNZIPPED_LIMIT`], "250
/// MB (unzipped)"), which `CreateFunction` and `UpdateFunctionConfiguration` refuse a function
/// above once its layers are counted in ([`crate::state::combined_unzipped_refusal`]) and
/// `PublishLayerVersion` refuses a layer above. So the budget is exactly what a function this
/// emulator admits can legitimately hold: every entry of its package and of its layers is read
/// whole, and a file it ships reports the size it really has rather than the size a smaller
/// private ceiling left of it.
///
/// There is no SECOND, per-entry ceiling: one entry may be the whole budget, because a
/// function whose files are one large file is as legitimate as one whose files are many.
pub const MAX_UNZIPPED_BYTES: u64 = crate::state::CODE_SIZE_UNZIPPED_LIMIT.unsigned_abs();

/// What is left of one INVOCATION's read of its mounts: the entries and the inflated bytes
/// still to be spent across the deployment package and every layer it holds.
///
/// A function's mounts are several archives, so a per-archive bound would multiply by the
/// number of layers the configuration names. This is the one budget they SHARE, carried
/// across the reads of a single invocation and spent as entries are produced, so what a run
/// holds is bounded whatever the configuration lists.
///
/// It is spent on what a read KEEPS. One mount is read in several passes — the modules an
/// engine imports, the text data a package reads back, the entries whose bytes are no text —
/// and an entry one pass keeps is an entry the others pass over, so charging the passes for
/// what they examined would charge one file of one archive several times and leave the files
/// behind it out of the mount, even for a package far inside the quota above. What bounds the
/// examining itself is the per-read figure instead ([`MAX_PACKAGE_ENTRIES`]).
///
/// What this PROCESS holds inflated is that budget once per ENVIRONMENT, because the bytes are
/// read once for the environment and held by the host for as long as it stands
/// ([`super::python::MountedFiles`]) rather than copied into the interpreter or read again for
/// the next invocation served there. So the sum is bounded by the environments that stand: the
/// ones serving a run, which is what the mount-read pool admits at one instant
/// ([`super::max_concurrent_mount_reads`]), and the ones parked idle, which the pool that keeps
/// them bounds by COUNT ([`super::warm_pool`]). The idle pool's own byte bound is a reading of
/// its environments' THREADS and does not see these host-side bytes, so the count is what
/// bounds them there.
#[derive(Debug)]
pub struct ReadBudget {
    /// How many entries are left to HOLD.
    pub entries: usize,
    /// How many inflated bytes are left to read.
    pub bytes: u64,
}

impl Default for ReadBudget {
    fn default() -> Self {
        Self {
            entries: MAX_PACKAGE_ENTRIES,
            bytes: MAX_UNZIPPED_BYTES,
        }
    }
}

/// The suffixes of an entry the Python interpreter can import.
pub const PYTHON_MODULE_SUFFIXES: &[&str] = PYTHON_SUFFIXES;

/// The suffixes of an entry the JavaScript engine can load.
pub const JAVASCRIPT_MODULE_SUFFIXES: &[&str] = JAVASCRIPT_SUFFIXES;

/// The suffixes of an entry the Python interpreter can import.
const PYTHON_SUFFIXES: &[&str] = &[".py"];

/// The suffixes of an entry the JavaScript engine can load: the two module forms Node
/// resolves (`.js`, and the explicit `.mjs`/`.cjs` of an ES and a CommonJS module) and the
/// JSON a package `require`s or imports.
const JAVASCRIPT_SUFFIXES: &[&str] = &[".js", ".mjs", ".cjs", ".json"];

/// Every Python module `zip_bytes` holds, in the archive's own order.
///
/// `Ok(vec![])` is a readable archive with no importable entry in it, which is a package
/// whose handler cannot be imported — not a failure of the read.
pub fn python_modules(zip_bytes: Option<&[u8]>) -> Result<Vec<PackageModule>, PackageFault> {
    source_modules(zip_bytes, PYTHON_SUFFIXES, &mut ReadBudget::default())
}

/// The same, spending `budget` — the read of one archive of an invocation that reads several
/// ([`ReadBudget`]), which is how a RUN reads its mounts whichever language they are in.
pub fn python_modules_within(
    zip_bytes: Option<&[u8]>,
    budget: &mut ReadBudget,
) -> Result<Vec<PackageModule>, PackageFault> {
    source_modules(zip_bytes, PYTHON_SUFFIXES, budget)
}

/// Every DATA entry of a Python deployment package: the files it ships that are not modules
/// the interpreter imports but files the package READS — the certificate bundle, the schema,
/// the table a client library looks up — which the standard library's own resource reading
/// (`importlib.resources`) answers from on a managed runtime.
///
/// Read out of what is LEFT of `budget` after the modules, so the modules of a package whose
/// data is large are read in full. An entry whose bytes are not text is left out for the
/// reason a module's are: nothing here holds the bytes of a file this emulator cannot
/// present, and a package's own file that is absent reads as absent.
pub fn python_resources_within(
    zip_bytes: Option<&[u8]>,
    budget: &mut ReadBudget,
) -> Result<Vec<PackageModule>, PackageFault> {
    data_entries(zip_bytes, PYTHON_SUFFIXES, budget)
}

/// Every entry of a Python deployment package whose bytes are NOT text: the files it ships
/// that no decoding would present as text — an archive, an image, a packed table, a compiled
/// artefact — each carried as the BASE64 of its bytes.
///
/// They are files of the execution environment's filesystem like every other entry: a mount
/// holds one at its own path, so a handler and a program it starts read it and a listing of
/// its directory names it. Nothing imports one and nothing loads one as a library. Read out of
/// what is LEFT of `budget` after the modules and the data above, for the reason those are.
pub fn python_binaries_within(
    zip_bytes: Option<&[u8]>,
    budget: &mut ReadBudget,
) -> Result<Vec<PackageModule>, PackageFault> {
    binary_entries(zip_bytes, budget)
}

/// Every entry of `zip_bytes` that is a SYMBOLIC LINK, carried as the path it points to.
///
/// A .zip archive stores a link as an entry whose stored file mode names the link TYPE and/// whose content is the target path — which is how `zip -y` and every build that preserves
/// links writes one. Such an entry is not the file it names: extracting it makes a link, so
/// reading it back reads the TARGET, a listing of its directory names it and a reading of the
/// link itself answers the path it holds.
///
/// Read out of what is LEFT of `budget` for the reason every other read of an archive is, and
/// read FIRST among the entries that are not modules, because a link is neither data nor bytes
/// of this package: the reads that keep those pass over it ([`is_symbolic_link`]).
pub fn symbolic_links_within(
    zip_bytes: Option<&[u8]>,
    budget: &mut ReadBudget,
) -> Result<Vec<PackageModule>, PackageFault> {
    entries_within(zip_bytes, &|_path| true, Form::Link, budget)
}

/// Every JavaScript (and JSON) module `zip_bytes` holds, in the archive's own order.
///
/// `Ok(vec![])` is a readable archive with no loadable module in it, which is a package
/// whose handler cannot be imported — not a failure of the read.
pub fn javascript_modules(zip_bytes: Option<&[u8]>) -> Result<Vec<PackageModule>, PackageFault> {
    source_modules(zip_bytes, JAVASCRIPT_SUFFIXES, &mut ReadBudget::default())
}

/// The same, spending `budget` — the read of one archive of an invocation that reads several
/// ([`ReadBudget`]).
pub fn javascript_modules_within(
    zip_bytes: Option<&[u8]>,
    budget: &mut ReadBudget,
) -> Result<Vec<PackageModule>, PackageFault> {
    source_modules(zip_bytes, JAVASCRIPT_SUFFIXES, budget)
}

/// Every DATA entry of a JavaScript deployment package: the files it ships that are not
/// modules the engine loads but files the package READS — the certificate bundle, the schema,
/// the template, the table a client library looks up.
///
/// The same read as a Python package's ([`python_resources_within`]) over the suffixes THIS
/// engine imports, for the same reason: "Lambda extracts the layer contents into the `/opt`
/// directory" and a deployment package is extracted into the task root, so every file either
/// archive carries is a file of the execution environment's filesystem whether or not the
/// engine can load it. Read out of what is LEFT of `budget` after the modules, so the modules
/// of a package whose data is large are read in full.
pub fn javascript_resources_within(
    zip_bytes: Option<&[u8]>,
    budget: &mut ReadBudget,
) -> Result<Vec<PackageModule>, PackageFault> {
    data_entries(zip_bytes, JAVASCRIPT_SUFFIXES, budget)
}

/// Every entry of a JavaScript deployment package whose bytes are NOT text, each carried as
/// the BASE64 of its bytes — the same read as a Python package's
/// ([`python_binaries_within`]), and a file of the environment's filesystem for the same
/// reason.
pub fn javascript_binaries_within(
    zip_bytes: Option<&[u8]>,
    budget: &mut ReadBudget,
) -> Result<Vec<PackageModule>, PackageFault> {
    binary_entries(zip_bytes, budget)
}

/// Every entry of `zip_bytes` whose path ends in one of `suffixes` and whose bytes are
/// text, read under this module's three bounds.
fn source_modules(
    zip_bytes: Option<&[u8]>,
    suffixes: &[&str],
    budget: &mut ReadBudget,
) -> Result<Vec<PackageModule>, PackageFault> {
    entries_within(zip_bytes, &|path| named_by(path, suffixes), Form::Text, budget)
}

/// Every entry of `zip_bytes` whose bytes are TEXT, whatever its path: every file of the
/// archive this emulator can present as text, keyed by its own path inside it.
///
/// It is the read of a deployment for a caller that needs the FILES of the execution
/// environment rather than the modules an engine imports — the PROGRAM a layer ships that the
/// initialization of the environment starts ([`super::exec_wrapper`]) among them — so no
/// suffix narrows it. Read out of `budget` like every other read of an invocation's mounts.
pub fn text_entries_within(
    zip_bytes: Option<&[u8]>,
    budget: &mut ReadBudget,
) -> Result<Vec<PackageModule>, PackageFault> {
    entries_within(zip_bytes, &|_path| true, Form::Text, budget)
}

/// Whether `zip_bytes` holds an ENTRY at `path`, whatever its bytes are.
///
/// Read from the archive's own directory: nothing is inflated and no entry's bytes are held, so
/// it answers only the question it is asked — whether the deployment HAS a file there. It is
/// what tells a program the environment does not hold from one it holds and this emulator
/// cannot read as text ([`super::exec_wrapper`]), which are two different answers to a caller.
pub fn holds_entry(zip_bytes: Option<&[u8]>, path: &str) -> bool {
    let Some(zip_bytes) = zip_bytes else {
        return false;
    };
    let Ok(archive) = ::zip::ZipArchive::new(::std::io::Cursor::new(zip_bytes)) else {
        return false;
    };
    let held = archive
        .file_names()
        .filter_map(|name| name.ok())
        .any(|name| normalized_path(name.as_ref()) == path);
    held
}

/// Every entry of `zip_bytes` whose path ends in NONE of `suffixes` and whose bytes are
/// text: the package's own data, read under the same bounds.
fn data_entries(
    zip_bytes: Option<&[u8]>,
    suffixes: &[&str],
    budget: &mut ReadBudget,
) -> Result<Vec<PackageModule>, PackageFault> {
    entries_within(zip_bytes, &|path| !named_by(path, suffixes), Form::Text, budget)
}

/// Every entry of `zip_bytes` whose bytes are NOT text, as the base64 of those bytes: the
/// files of the package nothing can present as text, read under the same bounds.
fn binary_entries(
    zip_bytes: Option<&[u8]>,
    budget: &mut ReadBudget,
) -> Result<Vec<PackageModule>, PackageFault> {
    entries_within(zip_bytes, &|_path| true, Form::Bytes, budget)
}

/// What ONE archive of an execution environment's mounts holds, as the four kinds of entry an
/// extraction of it makes ([`mounted_entries_within`]).
#[derive(Debug, Default)]
pub struct MountedEntries {
    /// The entries an engine can LOAD, as the source text each carries: the modules of the
    /// archive, named by the suffixes that engine imports.
    pub modules: Vec<PackageModule>,
    /// The entries whose bytes are text and that are no module of that engine: the files the
    /// package or the layer ships and READS rather than imports.
    pub resources: Vec<PackageModule>,
    /// The entries whose bytes are NO text at all, each as the base64 of those bytes.
    pub binaries: Vec<PackageModule>,
    /// The entries that are SYMBOLIC LINKS, each as the path it points to.
    pub links: Vec<PackageModule>,
}

/// Every entry of `zip_bytes` an execution environment's mount holds, read in ONE pass over the
/// archive and sorted into the four kinds an extraction of it makes.
///
/// `suffixes` are the ones the engine reading this mount can LOAD, which is what tells a module
/// of the archive from a file it only reads.
///
/// ONE pass because an entry's bytes are one thing: a read per kind would INFLATE every entry
/// once per kind — an archive is read whole by each of them, since whether an entry's bytes are
/// text is a property of those bytes and not of its name — so a mount of a few hundred megabytes
/// would be inflated several times over, and the shared byte budget ([`ReadBudget`]) would be
/// charged several times for one file. Here each entry is inflated once, charged once and kept
/// once, which is what extracting an archive does.
pub fn mounted_entries_within(
    zip_bytes: Option<&[u8]>,
    suffixes: &[&str],
    budget: &mut ReadBudget,
) -> Result<MountedEntries, PackageFault> {
    let Some(zip_bytes) = zip_bytes else {
        return Err(PackageFault::NotHeld);
    };
    let mut archive = ::zip::ZipArchive::new(::std::io::Cursor::new(zip_bytes))
        .map_err(|error| PackageFault::Unreadable(error.to_string()))?;
    let mut held = MountedEntries::default();
    let examined = archive.len().min(MAX_PACKAGE_ENTRIES);
    for index in 0..examined {
        if budget.entries == 0 || budget.bytes == 0 {
            break;
        }
        let mut entry = archive
            .by_index(index)
            .map_err(|error| PackageFault::Unreadable(error.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let Ok(name) = entry.name() else {
            continue;
        };
        let path = normalized_path(name.as_ref());
        let link = is_symbolic_link(entry.unix_mode());
        let room = budget.bytes;
        let mut bytes = Vec::new();
        ::std::io::Read::read_to_end(&mut ::std::io::Read::take(&mut entry, room), &mut bytes)
            .map_err(|error| PackageFault::Unreadable(error.to_string()))?;
        budget.bytes = budget.bytes.saturating_sub(bytes.len() as u64);
        budget.entries = budget.entries.saturating_sub(1);
        match String::from_utf8(bytes) {
            Ok(source) => {
                let entry = PackageModule { path, source };
                if link {
                    held.links.push(entry);
                } else if named_by(&entry.path, suffixes) {
                    held.modules.push(entry);
                } else {
                    held.resources.push(entry);
                }
            }
            // A LINK whose target is no text is no link this environment can resolve, and an
            // entry whose bytes are no text is the file those bytes are.
            Err(bytes) => held.binaries.push(PackageModule {
                path,
                source: ::base64::engine::general_purpose::STANDARD.encode(bytes.as_bytes()),
            }),
        }
    }
    Ok(held)
}

/// WHICH of the entries a read's predicate names it keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {    /// The ones whose bytes are text, kept as that text — a module, and a data file a program
    /// reads as text.
    Text,
    /// The ones whose bytes are NOT text, kept as the base64 of those bytes.
    Bytes,
    /// The ones that are SYMBOLIC LINKS, kept as the path each points to.
    Link,
}

/// The bits of a stored file mode that say what KIND of entry it is, and the kind a SYMBOLIC
/// LINK is — the values POSIX gives them, which is what a .zip entry's stored mode carries.
const MODE_TYPE_MASK: u32 = 0o170_000;

/// See [`MODE_TYPE_MASK`].
const SYMBOLIC_LINK_TYPE: u32 = 0o120_000;

/// Whether the mode an entry was stored with says it is a symbolic link.
///
/// An archive written without file modes at all (one from a tool that stores none) says nothing
/// about the kind of its entries, so none of them is a link.
fn is_symbolic_link(mode: Option<u32>) -> bool {
    mode.is_some_and(|mode| mode & MODE_TYPE_MASK == SYMBOLIC_LINK_TYPE)
}

/// Whether `path` ends in one of `suffixes`.
fn named_by(path: &str, suffixes: &[&str]) -> bool {
    suffixes.iter().any(|suffix| path.ends_with(suffix))
}

/// Every entry of `zip_bytes` that `kept` names and that `form` keeps, read under this
/// module's three bounds.
fn entries_within(
    zip_bytes: Option<&[u8]>,
    kept: &dyn Fn(&str) -> bool,
    form: Form,
    budget: &mut ReadBudget,
) -> Result<Vec<PackageModule>, PackageFault> {
    let Some(zip_bytes) = zip_bytes else {
        return Err(PackageFault::NotHeld);
    };
    let mut archive = ::zip::ZipArchive::new(::std::io::Cursor::new(zip_bytes))
        .map_err(|error| PackageFault::Unreadable(error.to_string()))?;
    let mut modules = Vec::new();
    // How many of the archive's entries this read EXAMINES, which is bounded per read: an
    // archive with a very large directory cannot make a very large read.
    let examined = archive.len().min(MAX_PACKAGE_ENTRIES);
    for index in 0..examined {
        // And how many entries the invocation's mounts may still HOLD, which is the budget
        // shared across them: a read with none left keeps nothing more.
        if budget.entries == 0 {
            break;
        }
        let mut entry = archive
            .by_index(index)
            .map_err(|error| PackageFault::Unreadable(error.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let Ok(name) = entry.name() else {
            continue;
        };
        let path = normalized_path(name.as_ref());
        if !kept(&path) {
            continue;
        }
        // WHAT the entry is, read off the mode it was stored with: a SYMBOLIC LINK is kept only
        // by the read that keeps links, and every other read passes over it, so one entry of an
        // archive is a link or a file and never both.
        let link = is_symbolic_link(entry.unix_mode());
        if link != (form == Form::Link) {
            continue;
        }
        // The read is capped by what is LEFT of the whole-invocation budget, never by the
        // size the archive declares for the entry.
        let room = budget.bytes;
        if room == 0 {
            break;
        }
        let mut bytes = Vec::new();
        ::std::io::Read::read_to_end(&mut ::std::io::Read::take(&mut entry, room), &mut bytes)
            .map_err(|error| PackageFault::Unreadable(error.to_string()))?;
        budget.bytes = budget.bytes.saturating_sub(bytes.len() as u64);
        // A module that is not UTF-8 is not source an engine here can compile; it is
        // left out of a TEXT read rather than lossily decoded into something the caller never
        // wrote, and read as the bytes it is by the read that keeps those ([`Form::Bytes`]).
        // An entry is charged to the shared budget by the read that KEEPS it, and by no
        // other: the reads this mount is made of pass over each other's entries.
        match (form, String::from_utf8(bytes)) {
            (Form::Text | Form::Link, Ok(source)) => {
                budget.entries = budget.entries.saturating_sub(1);
                modules.push(PackageModule { path, source });
            }
            (Form::Bytes, Err(held)) => {
                budget.entries = budget.entries.saturating_sub(1);
                modules.push(PackageModule {
                    path,
                    source: ::base64::engine::general_purpose::STANDARD.encode(held.as_bytes()),
                });
            }
            _ => continue,
        }
    }
    Ok(modules)
}

/// The archive-relative path an entry is imported under: separators as `/`, and no leading
/// `./` or `/`, so an entry stored either way names the same module.
fn normalized_path(name: &str) -> String {
    let replaced = name.replace('\\', "/");
    let trimmed = replaced.trim_start_matches("./").trim_start_matches('/');
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes of a .zip archive holding `entries`, written in memory.
    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buffer = ::std::io::Cursor::new(Vec::new());
        {
            let mut writer = ::zip::ZipWriter::new(&mut buffer);
            let options: ::zip::write::FileOptions<'_, '_, ()> =
                ::zip::write::FileOptions::default();
            for (name, bytes) in entries {
                writer.start_file(*name, options).expect("a new entry");
                ::std::io::Write::write_all(&mut writer, bytes).expect("the entry's bytes");
            }
            writer.finish().expect("a finished archive");
        }
        buffer.into_inner()
    }

    /// One row per kind of entry a package can hold: a module at the root, a module in a
    /// package directory, a path spelled with a leading `./` and with `\` separators, and
    /// the entries that are not importable source at all.
    #[test]
    fn only_the_python_sources_of_an_archive_are_read() {
        let cases: &[(&str, &[u8], Option<&str>)] = &[
            ("lambda_function.py", b"def handler(e, c):\n    return 1\n", Some("lambda_function.py")),
            ("pkg/__init__.py", b"", Some("pkg/__init__.py")),
            ("./nested/mod.py", b"x = 1\n", Some("nested/mod.py")),
            ("win\\mod.py", b"y = 2\n", Some("win/mod.py")),
            ("data.json", b"{}", None),
            ("native.so", b"\x7fELF", None),
            ("binary.py", b"\xff\xfe\x00", None),
        ];
        for (name, bytes, expected) in cases {
            let held = archive(&[(name, bytes)]);
            let modules = python_modules(Some(&held)).expect("a readable archive");
            let actual: Vec<&str> = modules.iter().map(|module| module.path.as_str()).collect();
            let wanted: Vec<&str> = expected.iter().copied().collect();
            assert_eq!(
                actual, wanted,
                "case {name:?}: expected the modules {wanted:?}, got {actual:?}"
            );
        }
    }

    /// The DATA entries of a Python package are exactly the ones that are not modules: one
    /// row per kind of file a package ships beside its modules — at a package directory's
    /// root, at the archive's root, one directory deeper, spelled with a leading `./` and
    /// with `\` separators — and one per entry that is a module or is not text at all.
    #[test]
    fn the_data_entries_of_an_archive_are_the_ones_that_are_not_modules() {
        let cases: &[(&str, &[u8], Option<&str>)] = &[
            (
                "vendored/cacert.pem",
                b"-----BEGIN CERTIFICATE-----\n",
                Some("vendored/cacert.pem"),
            ),
            ("data.json", b"{\"k\":1}", Some("data.json")),
            ("./nested/table.csv", b"id\n1\n", Some("nested/table.csv")),
            ("win\\notes.txt", b"note\n", Some("win/notes.txt")),
            ("lambda_function.py", b"x = 1\n", None),
            ("pkg/__init__.py", b"", None),
            ("blob.bin", b"\xff\xfe\x00", None),
        ];
        for (name, bytes, expected) in cases {
            let held = archive(&[(name, bytes)]);
            let entries = python_resources_within(Some(&held), &mut ReadBudget::default())
                .expect("a readable archive");
            let actual: Vec<&str> = entries.iter().map(|entry| entry.path.as_str()).collect();
            let wanted: Vec<&str> = expected.iter().copied().collect();
            assert_eq!(
                actual, wanted,
                "case {name:?}: expected the data entries {wanted:?}, got {actual:?}"
            );
        }
    }

    /// One archive holding both, read the way a run reads it: every module is read, and the
    /// text of a data entry is the text the archive stored.
    #[test]
    fn an_archives_modules_and_data_are_both_read() {
        let held = archive(&[
            ("lambda_function.py", b"def handler(e, c):\n    return 1\n"),
            ("vendored/cacert.pem", b"-----BEGIN CERTIFICATE-----\n"),
            ("vendored/__init__.py", b""),
        ]);
        let mut budget = ReadBudget::default();
        let modules = python_modules_within(Some(&held), &mut budget).expect("the modules");
        let data = python_resources_within(Some(&held), &mut budget).expect("the data");
        let module_paths: Vec<&str> = modules.iter().map(|entry| entry.path.as_str()).collect();
        assert_eq!(
            module_paths,
            vec!["lambda_function.py", "vendored/__init__.py"],
            "expected both modules to be read, got {module_paths:?}"
        );
        let read = data.first().map(|entry| entry.source.as_str());
        assert_eq!(
            read,
            Some("-----BEGIN CERTIFICATE-----\n"),
            "expected the stored text of the data entry back, got {read:?}"
        );
    }

    /// The source read back is the source stored, for an entry of each size class up to
    /// the budget one invocation's mounts are read within.
    #[test]
    fn a_modules_source_is_the_source_the_package_holds() {
        for size in [0_usize, 1, 1_024, 64 * 1024] {
            let source = "#".repeat(size);
            let held = archive(&[("m.py", source.as_bytes())]);
            let modules = python_modules(Some(&held)).expect("a readable archive");
            let actual = modules.first().map(|module| module.source.len());
            assert_eq!(
                actual,
                Some(size),
                "case {size} bytes: expected the stored source back, got {actual:?}"
            );
        }
    }

    /// A JavaScript package's entries are the ones the JavaScript engine can load — one
    /// row per suffix a Node package stores a module under, and one per entry that is not
    /// loadable source at all.
    #[test]
    fn only_the_javascript_sources_of_an_archive_are_read() {
        let cases: &[(&str, &[u8], Option<&str>)] = &[
            ("index.js", b"exports.handler = null;\n", Some("index.js")),
            ("index.mjs", b"export const handler = null;\n", Some("index.mjs")),
            ("legacy.cjs", b"module.exports = {};\n", Some("legacy.cjs")),
            ("data.json", b"{\"k\":1}", Some("data.json")),
            ("node_modules/dep/index.js", b"", Some("node_modules/dep/index.js")),
            ("./nested/mod.js", b"", Some("nested/mod.js")),
            ("lambda_function.py", b"x = 1\n", None),
            ("native.node", b"\x7fELF", None),
            ("binary.js", b"\xff\xfe\x00", None),
        ];
        for (name, bytes, expected) in cases {
            let held = archive(&[(name, bytes)]);
            let modules = javascript_modules(Some(&held)).expect("a readable archive");
            let actual: Vec<&str> = modules.iter().map(|module| module.path.as_str()).collect();
            let wanted: Vec<&str> = expected.iter().copied().collect();
            assert_eq!(
                actual, wanted,
                "case {name:?}: expected the modules {wanted:?}, got {actual:?}"
            );
        }
    }

    /// At most [`MAX_PACKAGE_ENTRIES`] entries are read, whatever the archive holds.
    #[test]
    fn no_more_than_the_entry_cap_is_read() {
        let names: Vec<String> = (0..MAX_PACKAGE_ENTRIES + 16)
            .map(|index| format!("m{index}.py"))
            .collect();
        let entries: Vec<(&str, &[u8])> = names
            .iter()
            .map(|name| (name.as_str(), b"x = 1\n" as &[u8]))
            .collect();
        let held = archive(&entries);
        let modules = python_modules(Some(&held)).expect("a readable archive");
        assert_eq!(
            modules.len(),
            MAX_PACKAGE_ENTRIES,
            "expected at most {MAX_PACKAGE_ENTRIES} entries, got {}",
            modules.len()
        );
    }

    /// Every file a package of MANY entries ships is held across the reads ONE Python mount is
    /// made of, because the budget those reads share is spent on what each of them KEEPS.
    ///
    /// The rows differ along the number of files the package holds — one well inside the cap,
    /// one whose own count is over a third of it, and one just under the cap itself — because
    /// that is what a read charged for the entries it merely passed over would starve: a
    /// package of a vendored distribution is thousands of files, and the data files behind its
    /// modules are the ones that would go missing.
    #[test]
    fn every_entry_of_a_many_entry_package_is_held() {
        for pairs in [8_usize, 900, MAX_PACKAGE_ENTRIES / 2] {
            let names: Vec<(String, String)> = (0..pairs)
                .map(|index| (format!("pkg/m{index}.py"), format!("pkg/data/t{index}.txt")))
                .collect();
            let mut entries: Vec<(&str, &[u8])> = Vec::new();
            for (module, data) in &names {
                entries.push((module.as_str(), b"x = 1\n" as &[u8]));
                entries.push((data.as_str(), b"text\n" as &[u8]));
            }
            let held = archive(&entries);
            let mut budget = ReadBudget::default();
            let modules = python_modules_within(Some(&held), &mut budget).expect("the modules");
            let data = python_resources_within(Some(&held), &mut budget).expect("the data");
            let bytes = python_binaries_within(Some(&held), &mut budget).expect("the bytes");
            assert_eq!(
                (modules.len(), data.len(), bytes.len()),
                (pairs, pairs, 0),
                "case {pairs} files of each kind: expected every module and every data file to \
                 be held, got {} modules, {} data entries and {} binary entries",
                modules.len(),
                data.len(),
                bytes.len()
            );
            assert_eq!(
                budget.entries,
                MAX_PACKAGE_ENTRIES - 2 * pairs,
                "case {pairs} files of each kind: expected each held entry to be charged once, \
                 got {} left of {MAX_PACKAGE_ENTRIES}",
                budget.entries
            );
        }
    }

    /// Bytes that are not an archive, and a package this emulator holds no bytes for, are
    /// each reported as the fault they are rather than as an empty package.
    #[test]
    fn unreadable_bytes_and_an_unheld_package_are_reported() {
        let cases: &[(&str, Option<&[u8]>, bool)] = &[
            ("no bytes held", None, false),
            ("not an archive", Some(b"not a zip at all"), true),
            ("empty bytes", Some(b""), true),
        ];
        for (case, bytes, unreadable) in cases {
            let read = python_modules(*bytes);
            let fault = match read {
                Ok(modules) => panic!("case {case:?}: expected a fault, got {} modules", modules.len()),
                Err(fault) => fault,
            };
            let is_unreadable = matches!(fault, PackageFault::Unreadable(_));
            assert_eq!(
                is_unreadable, *unreadable,
                "case {case:?}: expected unreadable {unreadable}, got {fault:?}"
            );
        }
    }

    /// The bytes of a .zip archive holding `entries`, each stored as what its row says it is: a
    /// SYMBOLIC LINK to the path its content holds, or an ordinary file under the permissions it
    /// records.
    fn archive_with_modes(entries: &[(&str, &[u8], u32)]) -> Vec<u8> {
        let mut buffer = ::std::io::Cursor::new(Vec::new());
        {
            let mut writer = ::zip::ZipWriter::new(&mut buffer);
            for (name, bytes, mode) in entries {
                let options: ::zip::write::FileOptions<'_, '_, ()> =
                    ::zip::write::FileOptions::default().unix_permissions(*mode & 0o7777);
                if mode & MODE_TYPE_MASK == SYMBOLIC_LINK_TYPE {
                    writer
                        .add_symlink(
                            (*name).to_string(),
                            String::from_utf8_lossy(bytes).to_string(),
                            options,
                        )
                        .expect("a new link");
                    continue;
                }
                writer.start_file(*name, options).expect("a new entry");
                ::std::io::Write::write_all(&mut writer, bytes).expect("the entry's bytes");
            }
            writer.finish().expect("a finished archive");
        }
        buffer.into_inner()
    }

    /// RULE: an entry whose stored mode names the symbolic-link type is read as a LINK carrying
    /// the path it points to, and every other read of the archive passes over it — so one entry
    /// is a link or a file and never both.
    ///
    /// The rows span what the rule generalises over: a link whose name is a module suffix, one
    /// whose name is not, a link into a directory below, and ordinary entries of each of those
    /// shapes — including one stored with the file type and one stored with no type bits at all.
    #[test]
    fn the_entries_that_are_symbolic_links_are_read_as_links() {
        // The type bits POSIX gives a symbolic link and an ordinary file.
        let link = 0o120_000 | 0o777;
        let file = 0o100_000 | 0o644;
        let held = archive_with_modes(&[
            ("index.py", b"def handler(event, context):\n    return 1\n", file),
            ("target.txt", b"the target", file),
            ("nested/data.txt", b"below", file),
            ("alias.txt", b"target.txt", link),
            ("module_alias.py", b"index.py", link),
            ("deep.txt", b"nested/data.txt", link),
            // An entry stored with no type bits at all says nothing about what it is, so it is
            // a file like any other.
            ("untyped.txt", b"no type bits", 0o644),
        ]);
        let mut budget = ReadBudget::default();
        let links = symbolic_links_within(Some(&held), &mut budget).expect("the links");
        let read: Vec<(&str, &str)> = links
            .iter()
            .map(|entry| (entry.path.as_str(), entry.source.as_str()))
            .collect();
        let expected = vec![
            ("alias.txt", "target.txt"),
            ("module_alias.py", "index.py"),
            ("deep.txt", "nested/data.txt"),
        ];
        assert_eq!(
            read, expected,
            "expected the links {expected:?}, got {read:?}"
        );
        // And no OTHER read of the same archive keeps one of them: a link is not a module the
        // engine imports, not a data file and not bytes of the package.
        let mut budget = ReadBudget::default();
        let modules = python_modules_within(Some(&held), &mut budget).expect("the modules");
        let data = python_resources_within(Some(&held), &mut budget).expect("the data");
        let bytes = python_binaries_within(Some(&held), &mut budget).expect("the bytes");
        let kept: Vec<&str> = modules
            .iter()
            .chain(data.iter())
            .chain(bytes.iter())
            .map(|entry| entry.path.as_str())
            .collect();
        for named in ["alias.txt", "module_alias.py", "deep.txt"] {
            assert!(
                !kept.contains(&named),
                "expected the link {named:?} to be kept by no other read, got {kept:?}"
            );
        }
        for named in ["index.py", "target.txt", "nested/data.txt", "untyped.txt"] {
            assert!(
                kept.contains(&named),
                "expected the file {named:?} to be kept by a read of its own, got {kept:?}"
            );
        }
    }
}
