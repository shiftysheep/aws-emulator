// SPDX-License-Identifier: CC0-1.0

//! The PROGRAM an image this registry holds declares as its own — what runs in a container
//! of it whose definition names no command.
//!
//! An image declares its program in its CONFIGURATION, and the configuration is a blob of
//! the repository: the Docker image manifest V2 schema 2 and the OCI image manifest both
//! reference it with their `config` descriptor, and that document's `config` object carries
//! the image's `Entrypoint` and `Cmd` (the Docker and OCI image-configuration
//! specifications). So the registry is what can answer the question — it holds the manifest
//! the push stored and the blobs that manifest references — which is why a compute service
//! standing in for a container runtime asks it here rather than reading an image itself.
//!
//! That `config` object is OPTIONAL in both specifications, and so is each of its two
//! members: a configuration document that carries none of them states that the image declares
//! no program at all, exactly as one carrying an empty `config` object does. The document is
//! the image's own and complete account of itself, so there is nothing further to read: an
//! image whose configuration names neither an entry point nor a command carries no program of
//! its own, however the document spells that.
//!
//! Three answers are possible and the third matters as much as the other two
//! ([`ImageProgram`]): a reference this registry resolves no image for, a document that is
//! not an image manifest at all, a manifest whose configuration blob this registry does not
//! hold and bytes that do not read as a configuration DOCUMENT each state NOTHING about what
//! the image declares, so nothing is claimed for them.
//!
//! A READ throughout: deciding this changes nothing a later caller sees.

use super::*;

use super::registry_pull::{self, parse_registry_reference, RegistryReference};

/// What the image a pull reference resolves to declares as its own program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageProgram {
    /// Its configuration states an entry point, a command, or both: the argument vector a
    /// container of it is exec'd as, the entry point first and the command after it — the
    /// order a container runtime passes the two in.
    Declared(Vec<String>),
    /// Its configuration states NEITHER, so the image carries no program of its own: a
    /// container of it has nothing to run unless something else names a program for it.
    Undeclared,
    /// Nothing this registry holds states what this image declares.
    Unknown,
}

/// The member of an image configuration that declares its ENTRY POINT, spelled as the
/// image-configuration specifications spell it — the Docker image specification's
/// `config.Entrypoint`, which the OCI image configuration carries under the same name.
const ENTRY_POINT_MEMBER: &str = "Entrypoint";

/// The members of an image configuration that declare its program, in the order a container
/// runtime exec's them: the entry point, then the command passed to it as its arguments.
///
/// Spelled as the image-configuration specifications spell them — the Docker image
/// specification's `config.Entrypoint` and `config.Cmd`, which the OCI image configuration
/// carries under the same two names.
const PROGRAM_MEMBERS: [&str; 2] = [ENTRY_POINT_MEMBER, "Cmd"];

/// The program the image the reference `image` resolves to declares, for a reference into
/// THIS registry.
///
/// [`ImageProgram::Unknown`] for every reference this registry does not answer for — one
/// addressing another registry altogether, another account's, a repository this registry does
/// not hold or an identifier no image of it answers to — because nothing of this registry's
/// states anything about such an image.
///
/// Takes this service's lock itself, and nothing else: the answer is read off the stored
/// manifest and the stored blob it references.
pub fn declared_image_program<Eng: Send + Sync + 'static>(
    engine: &Eng,
    image: &str,
) -> ImageProgram {
    let Some((addressed_registry, reference)) = parse_registry_reference(image) else {
        return ImageProgram::Unknown;
    };
    // A registry belongs to ONE account and this emulator serves one account's, so a
    // reference into another's names an image nothing here holds
    // ([`registry_pull::serve_reference_pull`] refuses the pull of one for the same reason).
    if addressed_registry != registry_id() {
        return ImageProgram::Unknown;
    }
    let Some(state) = service_state(engine) else {
        return ImageProgram::Unknown;
    };
    let store = state.lock();
    resolved_image_program(&store, &reference)
}

/// The BASE image the image `image` declares it was built ON, and `None` for an image that
/// declares none and for every reference this registry does not answer for.
///
/// An image built on another is "the base image plus the changes the build made", so what the
/// base provides the derived image provides: its program, and the files it ships. The base is
/// named in the image's own configuration, under the annotation the OCI image specification
/// defines for it ([`BASE_IMAGE_ANNOTATION`], "Base Image Name") — which is what a builder
/// records when it knows the reference its `FROM` named
/// (`service_com_amazonaws_codebuild_codebuild_20161006`'s `container_image` writes it).
///
/// Takes this service's lock itself, and nothing else: the answer is read off the stored
/// manifest and the stored blob it references.
pub fn declared_base_image<Eng: Send + Sync + 'static>(engine: &Eng, image: &str) -> Option<String> {
    let (addressed_registry, reference) = parse_registry_reference(image)?;
    if addressed_registry != registry_id() {
        return None;
    }
    let state = service_state(engine)?;
    let configuration = {
        let store = state.lock();
        stored_configuration(&store, &reference)
    }?;
    configured_base_image(&configuration)
}

/// The WORKING DIRECTORY the image a pull reference resolves to declares, for a reference into
/// THIS registry — `None` for an image that declares none and for every reference this registry
/// does not answer for.
///
/// An image declares it in the same configuration object its program is in: the Docker and OCI
/// image-configuration specifications' `config.WorkingDir`, "the current working directory of
/// the entrypoint process in the container", which is what a `WORKDIR` instruction of the
/// document the image was built from sets. A container of such an image runs its program there,
/// so a program that writes or reads a RELATIVE path, and a server that serves the directory it
/// was started in, are both resolved against it — which is why the compute service standing in
/// for the container runtime asks the registry holding the image for it, exactly as it asks for
/// the program ([`declared_image_program`]).
///
/// Takes this service's lock itself, and nothing else: the answer is read off the stored
/// manifest and the stored blob it references.
pub fn declared_image_working_directory<Eng: Send + Sync + 'static>(
    engine: &Eng,
    image: &str,
) -> Option<String> {
    let (addressed_registry, reference) = parse_registry_reference(image)?;
    if addressed_registry != registry_id() {
        return None;
    }
    let state = service_state(engine)?;
    let configuration = {
        let store = state.lock();
        stored_configuration(&store, &reference)
    }?;
    configured_working_directory(&configuration)
}

/// The member of an image configuration that names the directory its program runs in, spelled
/// as both image-configuration specifications spell it.
const WORKING_DIRECTORY_MEMBER: &str = "WorkingDir";

/// The ENVIRONMENT the image a pull reference resolves to declares, for a reference into THIS
/// registry — empty for an image that declares none and for every reference this registry does
/// not answer for.
///
/// An image declares it in the same configuration object its program and its working directory
/// are in: the Docker and OCI image-configuration specifications' `config.Env`, "entries are in
/// the format of `VARIABLENAME=VARIABLEVALUE`. These values act as defaults and are merged with
/// any specified when creating a container" — which is what an `ENV` instruction of the document
/// the image was built from sets ("the environment variables set using `ENV` will persist ... in
/// the resulting image"). A container of such an image therefore starts with those variables in
/// its environment, so a program of it that reads one reads the value the image baked in — which
/// is why the compute service standing in for the container runtime asks the registry holding the
/// image for them, exactly as it asks for the program ([`declared_image_program`]) and the
/// directory ([`declared_image_working_directory`]).
///
/// The entries are answered IN ORDER and as pairs, a later entry of a name keeping the value of
/// the earlier one it replaces, so a caller merges them as the specification says without reading
/// the spelling again.
///
/// Takes this service's lock itself, and nothing else: the answer is read off the stored
/// manifest and the stored blob it references.
#[must_use]
pub fn declared_image_environment<Eng: Send + Sync + 'static>(
    engine: &Eng,
    image: &str,
) -> Vec<(String, String)> {
    let Some((addressed_registry, reference)) = parse_registry_reference(image) else {
        return Vec::new();
    };
    if addressed_registry != registry_id() {
        return Vec::new();
    }
    let Some(state) = service_state(engine) else {
        return Vec::new();
    };
    let configuration = {
        let store = state.lock();
        stored_configuration(&store, &reference)
    };
    configuration
        .as_deref()
        .map(configured_environment)
        .unwrap_or_default()
}

/// The member of an image configuration that declares its environment, spelled as both
/// image-configuration specifications spell it.
const ENVIRONMENT_MEMBER: &str = "Env";

/// The `(name, value)` pairs the bytes of an image CONFIGURATION declare under
/// [`ENVIRONMENT_MEMBER`], in the order the document carries them.
///
/// Each entry is "in the format of `VARIABLENAME=VARIABLEVALUE`", so an entry carrying no `=` at
/// all names no variable and is left out, and the value is everything after the FIRST `=` — a
/// value may carry one of its own. An entry whose name is empty names no variable either.
/// Bounded by the same ceilings the program's words are held to ([`MAX_PROGRAM_WORDS`],
/// [`MAX_PROGRAM_WORD_BYTES`]), for the same reason: the entries are a pushed document's, so a
/// list past either ceiling declares no environment this registry answers with.
fn configured_environment(configuration: &[u8]) -> Vec<(String, String)> {
    if configuration.len() > MAX_CONFIGURATION_BYTES {
        return Vec::new();
    }
    let Ok(document) = serde_json::from_slice::<serde_json::Value>(configuration) else {
        return Vec::new();
    };
    let entries: Vec<String> = document
        .get("config")
        .and_then(|configured| configured.get(ENVIRONMENT_MEMBER))
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .take(MAX_PROGRAM_WORDS.saturating_add(1))
        .map(ToString::to_string)
        .collect();
    if entries.len() > MAX_PROGRAM_WORDS
        || entries
            .iter()
            .any(|entry| entry.len() > MAX_PROGRAM_WORD_BYTES)
    {
        return Vec::new();
    }
    entries
        .into_iter()
        .filter_map(|entry| {
            let (name, value) = entry.split_once('=')?;
            (!name.is_empty()).then(|| (name.to_string(), value.to_string()))
        })
        .collect()
}

/// The working directory the bytes of an image CONFIGURATION declare, and `None` for a document
/// that declares none.
///
/// A directory is an ABSOLUTE path inside the image — "the current working directory of the
/// entrypoint process" — so a value that names no such path (the empty string an image carrying
/// no `WORKDIR` instruction is written with, a relative path, anything that is not a string)
/// declares no directory, and nothing is read into it. Bounded by the same per-word ceiling the
/// program's words are held to ([`MAX_PROGRAM_WORD_BYTES`]), for the same reason: the value is a
/// pushed document's.
fn configured_working_directory(configuration: &[u8]) -> Option<String> {
    if configuration.len() > MAX_CONFIGURATION_BYTES {
        return None;
    }
    let document: serde_json::Value = serde_json::from_slice(configuration).ok()?;
    let named = document
        .get("config")?
        .get(WORKING_DIRECTORY_MEMBER)?
        .as_str()?
        .trim();
    (named.starts_with('/') && named.len() <= MAX_PROGRAM_WORD_BYTES).then(|| named.to_string())
}

/// The annotation an image's configuration names the image it was built ON under: the OCI
/// image specification's `org.opencontainers.image.base.name` ("Base Image Name"), which is
/// where a builder records the reference the document's `FROM` named.
pub const BASE_IMAGE_ANNOTATION: &str = "org.opencontainers.image.base.name";

/// The base image the bytes of an image CONFIGURATION name: the label
/// [`BASE_IMAGE_ANNOTATION`] carries, and `None` for a document that carries none.
fn configured_base_image(configuration: &[u8]) -> Option<String> {
    if configuration.len() > MAX_CONFIGURATION_BYTES {
        return None;
    }
    let document: serde_json::Value = serde_json::from_slice(configuration).ok()?;
    let named = document
        .get("config")?
        .get("Labels")?
        .get(BASE_IMAGE_ANNOTATION)?
        .as_str()?
        .trim();
    (!named.is_empty() && named.len() <= MAX_PROGRAM_WORD_BYTES).then(|| named.to_string())
}

/// The same answer, decided from the stores a caller already holds
/// ([`registry_pull::PullPlane`]), for a compute service that resolves a pod's or a task's
/// pulls through that plane rather than through the engine.
///
/// The same reading [`declared_image_program`] makes, over the same store: a reference this
/// registry does not answer for is [`ImageProgram::Unknown`] here too.
impl registry_pull::PullPlane {
    #[must_use]
    pub fn declared_image_program(&self, image: &str) -> ImageProgram {
        self.configured(image, &PROGRAM_MEMBERS)
    }

    /// The ENTRY POINT half of that program ON ITS OWN: `config.Entrypoint`, with the
    /// image's command left out.
    ///
    /// It is what a container declaring arguments of its own and NO command of its own is
    /// exec'd as: those arguments replace the image's command — "the container image's CMD is
    /// used if this is not provided" — while what stands before them is still the image's
    /// entry point. [`ImageProgram::Undeclared`] is an image whose configuration names no
    /// entry point, which is one whose whole program is its command.
    #[must_use]
    pub fn declared_image_entry_point(&self, image: &str) -> ImageProgram {
        self.configured(image, &[ENTRY_POINT_MEMBER])
    }

    /// What the configuration of the image `image` declares under `members`, for a reference
    /// into THIS registry.
    fn configured(&self, image: &str, members: &[&str]) -> ImageProgram {
        let Some((addressed_registry, reference)) = parse_registry_reference(image) else {
            return ImageProgram::Unknown;
        };
        if addressed_registry != registry_id() {
            return ImageProgram::Unknown;
        }
        let Some(state) = self.registry_store() else {
            return ImageProgram::Unknown;
        };
        // The configuration is taken out of the store and the store is RELEASED: reading what
        // the document declares is a parse of bytes a caller pushed, and no other caller of
        // this registry waits behind it.
        let configuration = {
            let store = state.lock();
            stored_configuration(&store, &reference)
        };
        match configuration {
            Some(configuration) => configured_members(&configuration, members),
            None => ImageProgram::Unknown,
        }
    }
}

/// The same answer, read out of the store `store` for the resolved reference `reference`.
fn resolved_image_program(
    store: &ComAmazonawsEcrAmazonec2containerregistryV20150921State,
    reference: &RegistryReference,
) -> ImageProgram {
    match stored_configuration(store, reference) {
        Some(configuration) => configured_program(&configuration),
        None => ImageProgram::Unknown,
    }
}

/// The most bytes of an image CONFIGURATION this reading parses.
///
/// A BOUND ON THIS PROCESS rather than a registry limit: the blob is bytes a caller pushed
/// (a repository holds blobs far larger than any configuration document), so a reference is
/// answered as one nothing is known about rather than letting one pushed blob decide what a
/// compute service parses per container it starts. Far above the few kilobytes an image
/// configuration is.
pub const MAX_CONFIGURATION_BYTES: usize = 64 * 1024;

/// The CONFIGURATION blob the image `reference` resolves to, as its own bytes, and `None`
/// where this registry holds nothing that states one — a repository or an identifier it does
/// not answer for, a document that references no configuration, a configuration blob it does
/// not hold, and one past [`MAX_CONFIGURATION_BYTES`].
///
/// A reference resolving to a multi-platform artifact resolves to the PLATFORM IMAGE that
/// artifact lists, because an index states nothing about an image itself: it names the image
/// manifests a client selects its own platform from, and what the selected image declares is
/// that manifest's. The first child this repository holds is the one read, which is the
/// image a client that states no platform of its own is served.
fn stored_configuration(
    store: &ComAmazonawsEcrAmazonec2containerregistryV20150921State,
    reference: &RegistryReference,
) -> Option<Vec<u8>> {
    let repository = store
        .repository(&reference.region, &reference.repository_name)
        .ok()?;
    let held = repository.lookup_image(&reference.identifier()).ok()?;
    let manifest = platform_image_manifest(repository, &held.manifest);
    let digest = manifest_config_digest(&manifest)?;
    // The manifest references a configuration this repository does not hold, so what the
    // image declares is not here to read.
    let blob = repository.layer_blobs.get(&digest)?;
    (blob.content.len() <= MAX_CONFIGURATION_BYTES).then(|| blob.content.clone())
}

/// The manifest of the IMAGE `manifest` describes: `manifest` itself for an image manifest,
/// and for a manifest list or OCI index the first child image `repository` holds — the one
/// an index lists for a client to select from.
///
/// One level deep: an index of indexes states no image either, and nothing this registry
/// caches or takes is one.
fn platform_image_manifest(repository: &Repo, manifest: &str) -> String {
    let ManifestContent::List(children) = manifest_content(manifest) else {
        return manifest.to_string();
    };
    children
        .iter()
        .find_map(|child| repository.images.get(child))
        .map_or_else(|| manifest.to_string(), |image| image.manifest.clone())
}

/// The digest of the CONFIGURATION blob `manifest` references, and `None` for a document
/// that references none.
///
/// A manifest LIST references other manifests rather than a configuration of its own, and a
/// document that is not a manifest at all (an artifact this registry stores as pushed)
/// describes no image — so neither states a program, and neither is answered here.
fn manifest_config_digest(manifest: &str) -> Option<String> {
    let document: serde_json::Value = serde_json::from_str(manifest).ok()?;
    if document.get("manifests").is_some() {
        return None;
    }
    document
        .get("config")?
        .get("digest")?
        .as_str()
        .map(ToString::to_string)
}

/// How many words of a declared program this reading takes, and how long one of them may
/// be.
///
/// BOUNDS ON THIS PROCESS, for the same reason [`MAX_CONFIGURATION_BYTES`] is one: the two
/// members are a pushed document's, so a vector past either one states no program this
/// registry answers with rather than one a compute service is made to carry. Far above the
/// handful of words an image's entry point and command are.
pub const MAX_PROGRAM_WORDS: usize = 256;
/// See [`MAX_PROGRAM_WORDS`].
pub const MAX_PROGRAM_WORD_BYTES: usize = 4 * 1024;

/// What the bytes of an image CONFIGURATION declare as the image's program.
///
/// [`ImageProgram::Unknown`] for bytes that do not read as an image configuration DOCUMENT —
/// bytes that are no JSON document at all, a document that is not an object, and one past
/// [`MAX_CONFIGURATION_BYTES`] — because such a blob states nothing about a program;
/// [`ImageProgram::Undeclared`] for a configuration document that names neither member, which
/// is an image carrying no program of its own — the `config` object is optional, so a document
/// that omits it names neither just as an empty one does — and for one whose vector is past the
/// ceilings above.
fn configured_program(configuration: &[u8]) -> ImageProgram {
    configured_members(configuration, &PROGRAM_MEMBERS)
}

/// What the bytes of an image CONFIGURATION declare under `members`: [`configured_program`]
/// over the halves of a program a caller asked for — both of them, or the entry point alone
/// ([`registry_pull::PullPlane::declared_image_entry_point`]).
///
/// The ONE reading of those members, so the whole program and either half of it are read off
/// one document the same way.
fn configured_members(configuration: &[u8], members: &[&str]) -> ImageProgram {
    if configuration.len() > MAX_CONFIGURATION_BYTES {
        return ImageProgram::Unknown;
    }
    let Ok(document) = serde_json::from_slice::<serde_json::Value>(configuration) else {
        return ImageProgram::Unknown;
    };
    // An image configuration is a JSON OBJECT (the image-configuration specifications state its
    // members as a document's own fields), so bytes that read as anything else are not one and
    // state nothing about the image.
    let Some(document) = document.as_object() else {
        return ImageProgram::Unknown;
    };
    let declared: Vec<String> = document
        .get("config")
        .into_iter()
        .flat_map(|configured| {
            members
                .iter()
                .filter_map(move |member| configured.get(*member))
        })
        .filter_map(serde_json::Value::as_array)
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .take(MAX_PROGRAM_WORDS.saturating_add(1))
        .map(ToString::to_string)
        .collect();
    if declared.len() > MAX_PROGRAM_WORDS
        || declared
            .iter()
            .any(|word| word.len() > MAX_PROGRAM_WORD_BYTES)
    {
        // A vector past this reading's own ceilings names no program it answers with.
        return ImageProgram::Undeclared;
    }
    if declared.is_empty() {
        ImageProgram::Undeclared
    } else {
        ImageProgram::Declared(declared)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        configured_environment, configured_program, configured_working_directory,
        manifest_config_digest, ImageProgram,
    };

    /// RULE: the configuration of an image declares its environment under `config.Env`, one entry
    /// per variable in the form `VARIABLENAME=VARIABLEVALUE` — so an entry's value is everything
    /// after its FIRST `=`, whitespace and further `=` included, an entry naming no variable at
    /// all declares none, and a document carrying no such member declares nothing.
    ///
    /// The rows span what the rule generalises over: a plain pair, a value carrying whitespace, a
    /// value carrying an `=` of its own, an empty value, the entries' order, and every spelling
    /// that declares nothing.
    #[test]
    fn a_configuration_declares_the_environment_its_env_member_carries() {
        let pairs = |entries: &[(&str, &str)]| -> Vec<(String, String)> {
            entries
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect()
        };
        for (case, configuration, expected) in [
            (
                "one plain pair",
                r#"{"config":{"Env":["PATH=/usr/bin"]}}"#,
                pairs(&[("PATH", "/usr/bin")]),
            ),
            (
                "a value carrying whitespace, which is one value and not several",
                r#"{"config":{"Env":["SERVED_BODY=a b c"]}}"#,
                pairs(&[("SERVED_BODY", "a b c")]),
            ),
            (
                "a value carrying an = of its own",
                r#"{"config":{"Env":["OPTIONS=key=value"]}}"#,
                pairs(&[("OPTIONS", "key=value")]),
            ),
            (
                "an empty value, which is a variable that is set to nothing",
                r#"{"config":{"Env":["EMPTY="]}}"#,
                pairs(&[("EMPTY", "")]),
            ),
            (
                "several entries, in the order the document carries them",
                r#"{"config":{"Env":["ONE=1","TWO=2","THREE=3"]}}"#,
                pairs(&[("ONE", "1"), ("TWO", "2"), ("THREE", "3")]),
            ),
            (
                "an entry carrying no assignment at all, which names no variable",
                r#"{"config":{"Env":["JUSTANAME","KEPT=yes"]}}"#,
                pairs(&[("KEPT", "yes")]),
            ),
            (
                "an entry whose name is empty, which names no variable either",
                r#"{"config":{"Env":["=orphan"]}}"#,
                Vec::new(),
            ),
            (
                "an entry that is not a string",
                r#"{"config":{"Env":[{"PATH":"/usr/bin"}]}}"#,
                Vec::new(),
            ),
            (
                "a member that is not a list",
                r#"{"config":{"Env":"PATH=/usr/bin"}}"#,
                Vec::new(),
            ),
            (
                "a configuration carrying no such member",
                r#"{"config":{"Cmd":["nginx"]}}"#,
                Vec::new(),
            ),
            ("a configuration carrying no config object", "{}", Vec::new()),
            ("bytes that are not a document at all", "not json", Vec::new()),
        ] {
            assert_eq!(
                configured_environment(configuration.as_bytes()),
                expected,
                "case {case:?}: expected {expected:?} from {configuration}"
            );
        }
    }

    /// RULE: the configuration of an image declares the directory its program runs in under
    /// `config.WorkingDir`, and only an ABSOLUTE path is one — the empty value an image with no
    /// `WORKDIR` instruction carries, a relative path and a value that is not a string each
    /// declare none.
    #[test]
    fn a_configuration_declares_the_directory_its_working_dir_names() {
        for (case, configuration, expected) in [
            (
                "a configuration naming a directory",
                r#"{"config":{"WorkingDir":"/srv/app","Cmd":["python3"]}}"#,
                Some("/srv/app".to_string()),
            ),
            (
                "the root itself",
                r#"{"config":{"WorkingDir":"/"}}"#,
                Some("/".to_string()),
            ),
            (
                "the empty value an image carrying no WORKDIR is written with",
                r#"{"config":{"WorkingDir":""}}"#,
                None,
            ),
            (
                "a relative path, which names no directory of the image",
                r#"{"config":{"WorkingDir":"srv/app"}}"#,
                None,
            ),
            (
                "a value that is not a string",
                r#"{"config":{"WorkingDir":["/srv"]}}"#,
                None,
            ),
            (
                "a configuration carrying no such member",
                r#"{"config":{"Cmd":["nginx"]}}"#,
                None,
            ),
            ("a configuration carrying no config object", "{}", None),
            ("bytes that are not a document at all", "not json", None),
        ] {
            assert_eq!(
                configured_working_directory(configuration.as_bytes()),
                expected,
                "case {case:?}: expected {expected:?} from {configuration}"
            );
        }
    }

    /// RULE: the configuration of an image declares its program in `config.Entrypoint` and
    /// `config.Cmd`, entry point first — and a configuration document that names neither, the
    /// optional `config` object included, declares no program at all, while bytes that do not
    /// read as a configuration document declare nothing either way.
    #[test]
    fn a_configuration_declares_the_program_its_two_members_name() {
        for (case, configuration, expected) in [
            (
                "a configuration naming a command alone",
                r#"{"architecture":"amd64","os":"linux","config":{"Cmd":["nginx","-g","daemon off;"]}}"#,
                ImageProgram::Declared(vec![
                    "nginx".to_string(),
                    "-g".to_string(),
                    "daemon off;".to_string(),
                ]),
            ),
            (
                "a configuration naming an entry point alone",
                r#"{"config":{"Entrypoint":["/usr/bin/app"]}}"#,
                ImageProgram::Declared(vec!["/usr/bin/app".to_string()]),
            ),
            (
                "a configuration naming both, the entry point first",
                r#"{"config":{"Cmd":["--serve"],"Entrypoint":["/app"]}}"#,
                ImageProgram::Declared(vec!["/app".to_string(), "--serve".to_string()]),
            ),
            (
                "a configuration naming neither",
                r#"{"architecture":"amd64","os":"linux","config":{},"rootfs":{"type":"layers"}}"#,
                ImageProgram::Undeclared,
            ),
            (
                "a configuration whose two members are empty vectors",
                r#"{"config":{"Cmd":[],"Entrypoint":[]}}"#,
                ImageProgram::Undeclared,
            ),
            (
                "a configuration document carrying no configuration object",
                r#"{"architecture":"amd64","os":"linux","rootfs":{"type":"layers"}}"#,
                ImageProgram::Undeclared,
            ),
            (
                "a configuration document carrying nothing at all",
                "{}",
                ImageProgram::Undeclared,
            ),
            (
                "a document that is not an object",
                r#"[{"config":{"Cmd":["sh"]}}]"#,
                ImageProgram::Unknown,
            ),
            (
                "bytes that are not a document at all",
                "not json",
                ImageProgram::Unknown,
            ),
        ] {
            assert_eq!(
                configured_program(configuration.as_bytes()),
                expected,
                "case {case:?}: expected {expected:?} from {configuration}"
            );
        }
    }

    /// RULE: the ENTRY POINT half of that program is read off the same document on its own —
    /// `config.Entrypoint` with the image's command left out — which is what stands before
    /// the arguments a container declares when it declares no command of its own, and an
    /// image whose configuration names no entry point declares none.
    #[test]
    fn a_configuration_declares_the_entry_point_half_of_that_program_on_its_own() {
        for (case, configuration, expected) in [
            (
                "a configuration naming both, of which only the entry point is the half",
                r#"{"config":{"Cmd":["--serve"],"Entrypoint":["/app","--bind"]}}"#,
                ImageProgram::Declared(vec!["/app".to_string(), "--bind".to_string()]),
            ),
            (
                "a configuration naming an entry point alone",
                r#"{"config":{"Entrypoint":["/usr/bin/app"]}}"#,
                ImageProgram::Declared(vec!["/usr/bin/app".to_string()]),
            ),
            (
                "a configuration naming a command alone, which names no entry point",
                r#"{"config":{"Cmd":["nginx","-g","daemon off;"]}}"#,
                ImageProgram::Undeclared,
            ),
            (
                "a configuration whose entry point is an empty vector",
                r#"{"config":{"Cmd":["sh"],"Entrypoint":[]}}"#,
                ImageProgram::Undeclared,
            ),
            (
                "a configuration document carrying no configuration object",
                r#"{"architecture":"amd64","os":"linux","rootfs":{"type":"layers"}}"#,
                ImageProgram::Undeclared,
            ),
            (
                "bytes that are not a document at all",
                "not json",
                ImageProgram::Unknown,
            ),
        ] {
            assert_eq!(
                super::configured_members(configuration.as_bytes(), &[super::ENTRY_POINT_MEMBER]),
                expected,
                "case {case:?}: expected {expected:?} from {configuration}"
            );
        }
    }

    /// RULE: the bytes a configuration is read from and the vector its two members name are
    /// a PUSHED document's, so each is bounded here: a blob past the byte ceiling states
    /// nothing this registry answers about, and a vector past the word ceilings is no program
    /// it answers with.
    #[test]
    fn a_configuration_past_this_readings_ceilings_declares_no_program() {
        let long_word = "a".repeat(super::MAX_PROGRAM_WORD_BYTES + 1);
        let many_words: Vec<String> = (0..=super::MAX_PROGRAM_WORDS)
            .map(|index| format!("w{index}"))
            .collect();
        for (case, configuration, expected) in [
            (
                "a word past the per-word ceiling",
                format!(r#"{{"config":{{"Cmd":["{long_word}"]}}}}"#),
                ImageProgram::Undeclared,
            ),
            (
                "more words than the ceiling takes",
                format!(
                    r#"{{"config":{{"Cmd":{}}}}}"#,
                    serde_json::to_string(&many_words).expect("a JSON array")
                ),
                ImageProgram::Undeclared,
            ),
            (
                "a blob past the byte ceiling",
                format!(
                    r#"{{"note":"{}","config":{{"Cmd":["sh"]}}}}"#,
                    "p".repeat(super::MAX_CONFIGURATION_BYTES)
                ),
                ImageProgram::Unknown,
            ),
        ] {
            assert_eq!(
                configured_program(configuration.as_bytes()),
                expected,
                "case {case:?}: expected {expected:?}"
            );
        }
    }

    /// RULE: the configuration a manifest references is its `config` descriptor's digest, and
    /// a document that references none — a manifest list, a document that is not a manifest —
    /// names no configuration.
    #[test]
    fn a_manifest_names_the_configuration_its_descriptor_references() {
        for (case, manifest, expected) in [
            (
                "an image manifest",
                r#"{"schemaVersion":2,"config":{"digest":"sha256:abc"},"layers":[]}"#,
                Some("sha256:abc".to_string()),
            ),
            (
                "a manifest list",
                r#"{"schemaVersion":2,"manifests":[{"digest":"sha256:abc"}]}"#,
                None,
            ),
            (
                "a document referencing no configuration",
                r#"{"schemaVersion":2,"layers":[]}"#,
                None,
            ),
            ("a document that is not a manifest", "{}", None),
        ] {
            assert_eq!(
                manifest_config_digest(manifest),
                expected,
                "case {case:?}: expected {expected:?} from {manifest}"
            );
        }
    }
}
