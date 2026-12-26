// SPDX-License-Identifier: CC0-1.0

//! The ENVIRONMENT FILES a container takes its variables from: the Amazon S3 objects a
//! container definition's `environmentFiles` names, read before the container starts.
//!
//! # The rule this module implements
//!
//! `ContainerDefinition$environmentFiles` is "a list of files containing the environment
//! variables to pass to a container ... Environment files are objects in Amazon S3 ... Each
//! line in an environment file should contain an environment variable in `VARIABLE=VALUE`
//! format. Lines beginning with `#` are treated as comments and are ignored", with
//! `EnvironmentFile$value` "the Amazon Resource Name (ARN) of the Amazon S3 object containing
//! the environment variable file" and `EnvironmentFile$type` the file type, whose "only
//! supported value is `s3`".
//!
//! So the variables such a file states are in the environment of the container's own process,
//! and WHERE they sit is stated by the same member: "if there are environment variables
//! specified using the `environment` parameter in a container definition, they take precedence
//! over the variables contained within an environment file", and a launch's own
//! `ContainerOverride$environment` takes precedence over that in turn. A name only a file sets
//! is therefore visible to the process, and a name the definition or the launch also sets is
//! theirs. "If multiple environment files are specified that contain the same variable, they're
//! processed from the top down", so the last file naming a variable is the one that sets it.
//!
//! # Where the read happens
//!
//! Where every other value the agent fetches for a container is read: at the START of the
//! container's run, through the OWNING service's own API over the in-process callback
//! ([`super::fetched_environment`] is the same seam for a container's `secrets`), so what a
//! container is given is what a client reads back from Amazon S3 with `GetObject`. Nothing of
//! it is kept in this service's store.
//!
//! A file this emulator cannot read is traced and sets no variable of its own: its lines are
//! not known, so nothing is invented for them, and the variables the files that could be read
//! state are in place all the same.
//!
//! # Bounds
//!
//! "You can specify up to ten environment files" per container, which is the model's own
//! ceiling and the number read here ([`MAX_ENVIRONMENT_FILES_PER_CONTAINER`]); the bytes one
//! file contributes are bounded by [`MAX_ENVIRONMENT_FILE_BYTES`], which is this emulator's
//! own, so a caller's object cannot make this process hold an unbounded environment.

use std::collections::BTreeMap;

use super::*;

/// How many environment files ONE container takes: "you can specify up to ten environment
/// files" (`ContainerDefinition$environmentFiles`), so a definition past that states more files
/// than the service accepts and the files past it are not read.
pub const MAX_ENVIRONMENT_FILES_PER_CONTAINER: usize = 10;

/// How many bytes of ONE environment file are read into a container's environment. THIS NUMBER
/// IS THE EMULATOR'S, not a modelled quota: the object is a caller's and the environment it
/// fills is held in this process, so a file past this contributes the variables its first bytes
/// state and nothing after them.
pub const MAX_ENVIRONMENT_FILE_BYTES: usize = 64 * 1024;

/// The `type` of an `environmentFiles` entry this module reads: "the only supported value is
/// `s3`".
const S3_ENVIRONMENT_FILE_TYPE: &str = "s3";

/// ONE environment file a container takes, as the launch carries it to the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerEnvironmentFile {
    /// `EnvironmentFile$value`: the ARN of the Amazon S3 object the file is.
    pub value: String,
    /// The Region the read is ADDRESSED in: an Amazon S3 object's ARN carries no Region of its
    /// own, so the read is made in the Region the task runs in.
    pub region: String,
}

/// The environment files the container `container_name` of `definition` takes, in the order the
/// definition lists them — which is the order they are "processed from the top down" in.
///
/// Only the entries whose `type` is `s3` are read: that is the one supported value, and an
/// entry naming any other type names a file this module reads nothing out of.
#[must_use]
pub fn container_environment_files(
    definition: &TaskDefinitionRecord,
    container_name: &str,
) -> Vec<ContainerEnvironmentFile> {
    let region = ::service_common::arn::parse(&definition.arn)
        .map(|arn| arn.region.to_string())
        .unwrap_or_default();
    let mut collected: Vec<ContainerEnvironmentFile> = definition
        .container_definitions
        .iter()
        .filter(|container| container.name.as_deref() == Some(container_name))
        .flat_map(|container| container.environment_files.iter().flatten())
        .filter(|file| file.r#type.eq_ignore_ascii_case(S3_ENVIRONMENT_FILE_TYPE))
        .map(|file| ContainerEnvironmentFile {
            value: file.value.clone(),
            region: region.clone(),
        })
        .collect();
    collected.truncate(MAX_ENVIRONMENT_FILES_PER_CONTAINER);
    collected
}

/// The variables `files` state, with the files read in order so that the last one naming a
/// variable is the one that sets it.
///
/// Read through Amazon S3's own `GetObject` over the in-process callback, so what a container is
/// given is the object a client reads back from the service that holds it. A file whose object
/// cannot be read states nothing: it is traced and passed over (see this module's header).
pub async fn environment_file_variables(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    files: &[ContainerEnvironmentFile],
) -> BTreeMap<String, String> {
    let mut variables: BTreeMap<String, String> = BTreeMap::new();
    for file in files {
        let Some(object) = S3ObjectReference::parse(&file.value) else {
            continue;
        };
        match retrieved_object(callback, &file.region, &object).await {
            Ok(text) => variables.extend(environment_file_lines(&text)),
            Err(failure) => {
                // Visible to an operator: this is why the variables that file states are not in
                // the container's environment.
                ::tracing::warn!(
                    object = %file.value,
                    failure = %failure,
                    "an environment file a container takes could not be read, so the variables \
                     it states are not in that container's environment"
                );
            }
        }
    }
    variables
}

/// The variables ONE environment file's text states: "each line in an environment file should
/// contain an environment variable in `VARIABLE=VALUE` format. Lines beginning with `#` are
/// treated as comments and are ignored".
///
/// A line that states no `=` at all names no variable, so it sets none, and neither does an
/// empty line or one whose name is empty. The value is the rest of the line as written —
/// "there is no support for shell escape handling" — with the carriage return a file written on
/// another platform ends its lines with taken off, because that character is no part of the
/// value.
#[must_use]
pub fn environment_file_lines(text: &str) -> BTreeMap<String, String> {
    let mut clipped = MAX_ENVIRONMENT_FILE_BYTES.min(text.len());
    while clipped > 0 && !text.is_char_boundary(clipped) {
        clipped -= 1;
    }
    let read = &text[..clipped];
    read.lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
        .filter_map(|line| {
            let (name, value) = line.split_once('=')?;
            let name = name.trim();
            (!name.is_empty()).then(|| (name.to_string(), value.to_string()))
        })
        .collect()
}

/// What an `environmentFiles` entry's `value` names: the Amazon S3 object the file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3ObjectReference {
    /// The bucket holding it.
    pub bucket: String,
    /// The key it is held under.
    pub key: String,
}

impl S3ObjectReference {
    /// The object `value` names, and `None` for a value that names no Amazon S3 object at all.
    ///
    /// An object's ARN is `arn:<partition>:s3:::<bucket>/<key>` — Amazon S3 names a bucket
    /// globally, so the Region and account fields of such an ARN are empty — and the key is
    /// everything after the first `/`, since a key may itself carry any number of them.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let parsed = ::service_common::arn::parse(value.trim())?;
        if parsed.vendor != S3_ENVIRONMENT_FILE_TYPE {
            return None;
        }
        let (bucket, key) = parsed.resource.split_once('/')?;
        (!bucket.is_empty() && !key.is_empty()).then(|| Self {
            bucket: bucket.to_string(),
            key: key.to_string(),
        })
    }
}

/// The TEXT the object `object` holds, read through Amazon S3's own `GetObject`.
///
/// At most [`MAX_ENVIRONMENT_FILE_BYTES`] of it is kept: the object is a caller's, held in the
/// emulator's own object store, and the environment it fills is held in this process, so what is
/// read into that environment is bounded here as well as where its lines are read
/// ([`environment_file_lines`]).
///
/// `Err` carries what that service answered, which is what the trace of an unreadable file
/// names — the object's own ARN and the refusal, never any part of its contents.
async fn retrieved_object(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    object: &S3ObjectReference,
) -> Result<String, String> {
    let answer = ::service_common::s3_client::s3_client(callback, region)
        .get_object()
        .bucket(&object.bucket)
        .key(&object.key)
        .send()
        .await
        .map_err(|error| {
            ::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string()
        })?;
    let bytes = answer
        .body
        .collect()
        .await
        .map_err(|error| error.to_string())?
        .into_bytes();
    let read = bytes.get(..bytes.len().min(MAX_ENVIRONMENT_FILE_BYTES)).unwrap_or_default();
    Ok(String::from_utf8_lossy(read).into_owned())
}

#[cfg(test)]
mod tests {
    use super::{environment_file_lines, S3ObjectReference, MAX_ENVIRONMENT_FILE_BYTES};

    /// One row of the line table: what the case is, the file's text, and the variables it states.
    type LineRow = (&'static str, &'static str, &'static [(&'static str, &'static str)]);

    /// One row of the reference table: what the case is, the `value` it reads, and the bucket and
    /// key that value names.
    type ReferenceRow = (&'static str, &'static str, Option<(&'static str, &'static str)>);

    /// RULE: a `VARIABLE=VALUE` line of an environment file sets that variable to the rest of
    /// the line as written, a line beginning with `#` is a comment, and a line that states no
    /// variable sets none.
    ///
    /// The rows differ along what the rule generalises over: the FORM of the line (a plain
    /// pair, a value carrying its own `=`, an empty value, a value carrying spaces and quote
    /// characters, a line indented before its name), what makes a line set nothing (a comment,
    /// an indented comment, a blank line, a word with no `=`, an empty name), and the line
    /// ending a file written on another platform carries.
    #[test]
    fn each_line_of_an_environment_file_sets_the_variable_it_spells() {
        // (case, the file's text, the variables it states)
        let rows: &[LineRow] = &[
            ("a plain pair", "ALPHA=one\n", &[("ALPHA", "one")]),
            (
                "a value carrying its own equals sign",
                "QUERY=a=b\n",
                &[("QUERY", "a=b")],
            ),
            ("an empty value", "EMPTY=\n", &[("EMPTY", "")]),
            (
                "a value carrying spaces and quote characters",
                "GREETING=\"hello there\"\n",
                &[("GREETING", "\"hello there\"")],
            ),
            (
                "a name indented before it",
                "   SPACED=value\n",
                &[("SPACED", "value")],
            ),
            ("a comment", "# ALPHA=one\nBETA=two\n", &[("BETA", "two")]),
            (
                "an indented comment",
                "\t# ALPHA=one\nBETA=two\n",
                &[("BETA", "two")],
            ),
            ("a blank line", "\n\nGAMMA=three\n", &[("GAMMA", "three")]),
            ("a word with no equals sign", "ALPHA\nBETA=two\n", &[("BETA", "two")]),
            ("an empty name", "=orphan\nBETA=two\n", &[("BETA", "two")]),
            (
                "the line ending another platform writes",
                "ALPHA=one\r\nBETA=two\r\n",
                &[("ALPHA", "one"), ("BETA", "two")],
            ),
            (
                "a file with no final newline",
                "ALPHA=one\nBETA=two",
                &[("ALPHA", "one"), ("BETA", "two")],
            ),
            ("a file stating nothing at all", "", &[]),
        ];
        for (case, text, expected) in rows {
            let read = environment_file_lines(text);
            let stated: Vec<(&str, &str)> = read
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str()))
                .collect();
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected {expected:?} for {text:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a file longer than this emulator reads contributes the variables its first bytes
    /// state and nothing after them ([`MAX_ENVIRONMENT_FILE_BYTES`]).
    #[test]
    fn a_file_past_the_bound_states_the_variables_inside_it() {
        let filler = "FILLER=".to_string() + &"x".repeat(MAX_ENVIRONMENT_FILE_BYTES);
        let text = format!("INSIDE=here\n{filler}\nPAST=there\n");
        let read = environment_file_lines(&text);
        assert_eq!(
            read.get("INSIDE").map(String::as_str),
            Some("here"),
            "case \"a variable inside the bound\": got {read:?}"
        );
        assert!(
            !read.contains_key("PAST"),
            "case \"a variable past the bound\": got {read:?}"
        );
    }

    /// RULE: an `environmentFiles` entry's value names the Amazon S3 object the file is — the
    /// bucket and the whole key after it — and every other value names no object.
    #[test]
    fn a_value_parses_into_the_object_it_names() {
        // (case, the value, the bucket and key it names)
        let rows: &[ReferenceRow] = &[
            (
                "an object at the root of its bucket",
                "arn:aws:s3:::config/app.env",
                Some(("config", "app.env")),
            ),
            (
                "a key carrying its own separators",
                "arn:aws:s3:::config/envs/prod/app.env",
                Some(("config", "envs/prod/app.env")),
            ),
            (
                "another partition",
                "arn:aws-us-gov:s3:::config/app.env",
                Some(("config", "app.env")),
            ),
            ("a bucket with no key at all", "arn:aws:s3:::config", None),
            ("an empty key", "arn:aws:s3:::config/", None),
            (
                "an ARN of another service",
                "arn:aws:secretsmanager:us-west-2:000000000000:secret:app-AbCdEf",
                None,
            ),
            ("a value that is no ARN", "s3://config/app.env", None),
        ];
        for (case, value, expected) in rows {
            let read = S3ObjectReference::parse(value);
            let named = read
                .as_ref()
                .map(|object| (object.bucket.as_str(), object.key.as_str()));
            assert_eq!(
                named, *expected,
                "case {case:?}: expected {expected:?} for {value:?}, got {named:?}"
            );
        }
    }
}
