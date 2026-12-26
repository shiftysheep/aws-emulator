// SPDX-License-Identifier: CC0-1.0

//! The AWS CLI's `aws s3` TRANSFERS, as a program a caller-supplied command line can ask
//! for: what one command line asks of the CLI, and the calls that carry the file it names.
//!
//! # The rule this module implements
//!
//! Several emulated services run a command line a client supplied — a container's `command`,
//! a cluster step's arguments, a build's commands — and such a line reaches Amazon S3 through
//! the AWS CLI: "`aws s3 cp` copies a local file or S3 object to another location locally or
//! in S3", `mv` "moves" one and `rm` "deletes an S3 object" (the `aws s3` command reference),
//! while the `aws s3api` group "gives access to the Amazon S3 API" one operation at a time.
//! So a command line that carries a file between the machine and a bucket has that file
//! carried, and the status the command exits with is the status of the call: "0 -- Command was
//! successful", "1 -- Limited errors … at least one or more s3 transfers failed" and "254 --
//! … the service returned an error" (AWS CLI return codes).
//!
//! That is ONE rule, so it lives here once rather than per service: two services running the
//! same command line must not carry a different file or answer a different status. What each
//! service keeps is its own — the SESSION the line runs in, the FILES a local path names, and
//! WHICH credential the calls are signed with.
//!
//! This module holds the two halves nothing about a caller makes different:
//!
//! * what one command line ASKS for ([`requested`] for the file-oriented commands,
//!   [`requested_api`] for the low-level ones) — the command group, the command, and the ends
//!   of the call, each read as the CLI reads it. Every other command group, every other
//!   command of these groups, and every FORM of these commands this program does not perform
//!   (a parameter they do not take, a prefix, the wrong number of operands) is answered
//!   `None`, which the caller's session reports as a command it could not run rather than as a
//!   call;
//! * the CALLS that carry it ([`get_object_text`], [`put_object_text`], [`copy_object`],
//!   [`delete_object`], and the low-level [`put_object_api`], [`get_object_api`],
//!   [`head_object_api`]), made with the in-process Amazon S3 client the caller hands over
//!   ([`crate::s3_client`]) — so the object a command wrote is the object a later `GetObject`
//!   of that bucket reads — and the CLI's own account of a call the store refused
//!   ([`store_answered`]).
//!
//! Nothing here opens a socket, resolves a name, starts a process or reads a file of the
//! host: the client is the caller's in-process hop and a local path is a key of the caller's
//! own tree.
//!
//! The copy that predates this module — `service-com-amazonaws-emr-elasticmapreduce`'s
//! `state::step_command_transfers`, which performs the same three commands for a cluster
//! step's command line — is to be MIGRATED onto it, in the change that owns that service.
//! Nothing new should restate either half.
//!
//! # Bounds
//!
//! How many bytes one transfer carries is the CALLER's bound, passed to each call: the bytes
//! are a client's object or a client's file, so what one transfer takes into this process is
//! bounded by the session that asked for it rather than by the object's own size. A download
//! is read RANGED, so nothing larger is ever buffered, and a transfer carries TEXT only,
//! because the trees these sessions hold hold text.

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

/// The name a command line invokes the AWS CLI by.
pub const CLI_PROGRAM: &str = "aws";

/// The CLI's command GROUP this program answers for: `aws s3`, "high-level S3 commands".
pub const S3_COMMAND_GROUP: &str = "s3";

/// The commands of that group this program performs, as the CLI spells them: `cp` ("copies a
/// local file or S3 object to another location locally or in S3"), `mv` ("moves a local file
/// or S3 object to another location locally or in S3") and `rm` ("deletes an S3 object").
/// SOURCE: the `aws s3` command reference. Every other command of the group — and every
/// other group — is one this program performs nothing of.
pub const PERFORMED_S3_COMMANDS: [&str; 3] = ["cp", "mv", "rm"];

/// How a command line addresses an object in Amazon S3: `s3://<bucket>/<key>`, the form the
/// CLI's S3 commands take.
const S3_SCHEME_PREFIX: &str = "s3://";

/// The operand the CLI's `cp` takes for the command's own standard input or standard output:
/// "Uploading a local file stream to Amazon S3 … `aws s3 cp - s3://bucket/stream.txt`" and
/// "Downloading an Amazon S3 object as a local file stream … `aws s3 cp s3://bucket/stream.txt
/// -`" (the `aws s3 cp` command reference). It is an OPERAND rather than an option, so a
/// command line carrying it is one this program performs; `mv` and `rm` take no such operand.
pub const STREAM_OPERAND: &str = "-";

/// The status a command answers when its transfer was made: "0 -- Command was successful.
/// There were no errors thrown by either the CLI or by the service the request was made to."
/// (AWS CLI return codes.)
pub const TRANSFER_SUCCEEDED: i32 = 0;

/// The status a command answers when its transfer was not made: "1 -- Limited errors … For
/// `s3` commands, this means at least one or more s3 transfers failed." (AWS CLI return
/// codes.)
pub const TRANSFER_FAILED: i32 = 1;

/// What the CLI reports for a command it has no credential to sign with: "Unable to locate
/// credentials" (AWS CLI). It is the detail of the transfer's own failure line, so a command
/// run where no credential is held exits [`TRANSFER_FAILED`] rather than making a call it has
/// none for.
pub const NO_CREDENTIAL_LOCATED: &str = "Unable to locate credentials";

/// ONE object of the store, as a command line addressed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectAddress {
    /// The bucket the address names.
    pub bucket: String,
    /// The key under it.
    pub key: String,
}

/// One end of a transfer: a path of the session's own tree, an object of the store, or the
/// command's own standard input or standard output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// A path the command line named, which is a key of the session's own tree.
    Local(String),
    /// An `s3://<bucket>/<key>` address.
    Object(ObjectAddress),
    /// The CLI's [`STREAM_OPERAND`]: what the stage before this command wrote, when it is the
    /// SOURCE, and what this command writes, when it is the destination.
    Stream,
}

impl Location {
    /// `written` as the CLI reads it: `-` is the command's own stream, an `s3://` address is
    /// an object and everything else is a local path. `None` for an `s3://` address that names
    /// no ONE object.
    #[must_use]
    pub fn of(written: &str) -> Option<Self> {
        if written == STREAM_OPERAND {
            return Some(Self::Stream);
        }
        if written.starts_with(S3_SCHEME_PREFIX) {
            return Some(Self::Object(addressed_object(written)?));
        }
        (!written.is_empty()).then(|| Self::Local(written.to_string()))
    }

    /// This end as the command line wrote it, which is how the CLI names it in its own report.
    #[must_use]
    pub fn shown(&self) -> String {
        match self {
            Self::Local(path) => path.clone(),
            Self::Object(object) => object_shown(object),
            Self::Stream => STREAM_OPERAND.to_string(),
        }
    }
}

/// The object `written` addresses, read through this workspace's ONE Amazon S3 URI parse
/// ([`crate::s3_uri::object_address`]).
///
/// `None` when `written` is not the address of one object: a path that is not an S3 address at
/// all, an address with no bucket or no key, or a key naming a PREFIX rather than an object —
/// which these commands take only with an option, and an option is a form this program
/// performs nothing of.
fn addressed_object(written: &str) -> Option<ObjectAddress> {
    if !written.starts_with(S3_SCHEME_PREFIX) {
        return None;
    }
    let (bucket, key) = crate::s3_uri::object_address(written)?;
    (!key.ends_with('/')).then_some(ObjectAddress { bucket, key })
}

/// `object` as a command line writes it.
#[must_use]
pub fn object_shown(object: &ObjectAddress) -> String {
    format!("{S3_SCHEME_PREFIX}{}/{}", object.bucket, object.key)
}

/// One NAMED parameter of a command line, as the CLI reads both forms it takes: `--name value`
/// and `--name=value` ("you can specify the parameter value with a space or an equals sign", the
/// AWS CLI's command-structure reference). `None` for a word that names no parameter at all, and
/// for a `--name` with no value after it.
///
/// It is HERE rather than per command group so one emulated CLI reads a parameter's value one
/// way whichever group the command belongs to ([`requested_api`] and
/// [`crate::aws_sns_cli::requested_publish`] both read it through this).
pub fn parameter_of<'a, I: Iterator<Item = &'a str>>(
    word: &'a str,
    rest: &mut I,
) -> Option<(&'a str, String)> {
    let parameter = word.strip_prefix("--")?;
    match parameter.split_once('=') {
        Some((parameter, value)) => Some((parameter, value.to_string())),
        // `--name value`: the value is the next word.
        None => Some((parameter, rest.next()?.to_string())),
    }
}

/// What one `aws s3` command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Requested {
    /// `cp` and `mv`: the file at one end, carried to the other — and, for `mv`, taken away
    /// from the first.
    Carry {
        /// The end the file is carried FROM.
        from: Location,
        /// The end it is carried TO.
        to: Location,
        /// Set for `mv`, which "moves" rather than copies.
        taking_source_away: bool,
    },
    /// `rm`: the object deleted.
    Remove {
        /// The object the command names.
        target: ObjectAddress,
    },
}

impl Requested {
    /// The word the CLI reports this transfer under: what it did with the file — `move` for a
    /// `mv`, and otherwise the direction the `cp` carried it in.
    #[must_use]
    pub fn reported_word(&self) -> &'static str {
        match self {
            Self::Remove { .. } => "delete",
            Self::Carry {
                taking_source_away: true,
                ..
            } => "move",
            Self::Carry { from, to, .. } => match (from, to) {
                (Location::Object(_), Location::Object(_)) => "copy",
                (Location::Object(_), _) => "download",
                _ => "upload",
            },
        }
    }

    /// The two ends as the command line wrote them, which is how the CLI names the transfer in
    /// its own report: `<from> to <to>` for a carry, and the object alone for a removal.
    #[must_use]
    pub fn shown(&self) -> String {
        match self {
            Self::Remove { target } => object_shown(target),
            Self::Carry { from, to, .. } => format!("{} to {}", from.shown(), to.shown()),
        }
    }
}

/// The option that names the Region a command's calls are addressed to: "`--region` (string)
/// The region to use. Overrides config/env settings" (the AWS CLI's own list of options every
/// command takes). It selects WHERE the call goes and nothing about the transfer itself, so a
/// transfer command carrying it is performed — against that Region — exactly as the low-level
/// group's commands are ([`ApiCall::region`]).
///
/// The CLI takes an option's value in either of two spellings — the next word, or after an `=`
/// in the option's own word — so both name the same Region here ([`parameter_of`], which reads
/// both for every option of every group).
pub const REGION_OPTION: &str = "--region";

/// What the command line `arguments` — the words AFTER the program name — asks of the CLI, or
/// `None` for every invocation this program performs nothing of.
///
/// It performs `aws s3 cp|mv|rm` over the operands those commands take and the options that
/// change nothing about the transfer — the ones EVERY command of every group takes
/// ([`crate::aws_cli_options::GLOBAL_PARAMETERS`], the Region among them, read with
/// [`requested_region`]) — and
/// nothing else: an invocation naming another command group or another command of this one,
/// carrying any OTHER option (a recursive transfer, a filter and the rest each change what the
/// command does, so a line carrying one is not this invocation), carrying the wrong number of
/// operands, naming no object at all, or asking for a transfer with no end in the object store
/// is one this program answers nothing for.
///
/// [`STREAM_OPERAND`] is an operand rather than an option, and `cp` is the one command that
/// takes it: a `mv` or an `rm` written with it is an invocation of theirs that does not exist.
#[must_use]
pub fn requested(arguments: &[String]) -> Option<Requested> {
    parsed_transfer(arguments).map(|(requested, _)| requested)
}

/// The Region the transfer command line `arguments` addresses its calls to
/// ([`REGION_OPTION`]), and `None` for a line naming none — which is addressed to the Region
/// its environment is in — and for every invocation this program performs nothing of.
#[must_use]
pub fn requested_region(arguments: &[String]) -> Option<String> {
    parsed_transfer(arguments).and_then(|(_, region)| region)
}

/// What one transfer command line asks for, and the Region it asks it in: the ONE reading of
/// such a line, which both halves above answer from.
fn parsed_transfer(arguments: &[String]) -> Option<(Requested, Option<String>)> {
    let mut words = arguments.iter().map(String::as_str);
    if words.next()? != S3_COMMAND_GROUP {
        return None;
    }
    let command = words.next()?;
    if !PERFORMED_S3_COMMANDS.contains(&command) {
        return None;
    }
    let mut operands: Vec<&str> = Vec::new();
    let mut region: Option<String> = None;
    // The options every command takes that this command line carries, each read once.
    let mut carried: Vec<&str> = Vec::new();
    while let Some(word) = words.next() {
        if word.starts_with("--") {
            // A switch of the CLI's own takes no value at all, so nothing after it is read as
            // one.
            if crate::aws_cli_options::GLOBAL_SWITCHES.contains(&word.trim_start_matches('-')) {
                continue;
            }
            // Both forms the CLI takes a parameter's value in, read the one way this workspace
            // reads them ([`parameter_of`]).
            let (parameter, value) = parameter_of(word, &mut words)?;
            // Only the options every command of every group takes: every other one changes what
            // the transfer is, and a value one of them does not take, or one of them written
            // twice, is a line the CLI refuses before it carries anything.
            if !crate::aws_cli_options::GLOBAL_PARAMETERS.contains(&parameter)
                || carried.contains(&parameter)
                || !crate::aws_cli_options::global_value_accepted(parameter, &value)
            {
                return None;
            }
            carried.push(parameter);
            if parameter == crate::aws_cli_options::REGION_PARAMETER {
                // The option with no Region in it at all is not an invocation of these commands
                // either.
                if value.is_empty() {
                    return None;
                }
                region = Some(value);
            }
            continue;
        }
        if word.starts_with('-') && word != STREAM_OPERAND {
            return None;
        }
        operands.push(word);
    }
    let requested = asked_for(command, &operands)?;
    Some((requested, region))
}

/// What the `operands` of the transfer command `command` ask for, with the options above
/// already taken off.
fn asked_for(command: &str, operands: &[&str]) -> Option<Requested> {
    if command == "rm" {
        let [target] = operands[..] else {
            return None;
        };
        return Some(Requested::Remove {
            target: addressed_object(target)?,
        });
    }
    // `cp` and `mv` take the two ends, at least one of which is in the object store: a
    // transfer between two local paths reaches no store, so it is not a transfer this program
    // performs.
    let [from, to] = operands[..] else {
        return None;
    };
    let from = Location::of(from)?;
    let to = Location::of(to)?;
    let reaches_the_store =
        matches!(from, Location::Object(_)) || matches!(to, Location::Object(_));
    if !reaches_the_store {
        return None;
    }
    let taking_source_away = command == "mv";
    if taking_source_away && (matches!(from, Location::Stream) || matches!(to, Location::Stream))
    {
        return None;
    }
    Some(Requested::Carry {
        from,
        to,
        taking_source_away,
    })
}

/// Whether the invocation `arguments` READS the command's own standard input: an upload whose
/// source is [`STREAM_OPERAND`], which is the one form of these commands that does.
///
/// A session asks this before it TAKES its standard input, so a command that does not read one
/// leaves the stream for whoever does.
#[must_use]
pub fn reads_standard_input(arguments: &[String]) -> bool {
    matches!(
        requested(arguments),
        Some(Requested::Carry {
            from: Location::Stream,
            ..
        })
    )
}

/// What a call the object store refused reports, as the CLI words a service's refusal: "An
/// error occurred (<code>) when calling the <operation> operation: <message>".
pub fn store_answered<E: ProvideErrorMetadata>(operation: &str, error: &E) -> String {
    service_answered(
        operation,
        error.code().unwrap_or("Unknown"),
        error.message().unwrap_or_default(),
    )
}

/// The SAME sentence for a refusal a caller holds as its code and its message rather than as a
/// client's error — a call a CONTROL on the caller's own network refused before it was made
/// ([`crate::vpc_endpoint_calls`]), which the CLI reports exactly as it reports one the service
/// answered: the command made a request of the service, and what it tells its caller is the code
/// and the sentence that request came back with.
pub fn service_answered(operation: &str, code: &str, message: &str) -> String {
    format!("An error occurred ({code}) when calling the {operation} operation: {message}")
}

/// The CLI's LOW-LEVEL command group for the object store: `aws s3api`, which "gives access to
/// the Amazon S3 API" one operation at a time, as against the file-oriented commands of
/// [`S3_COMMAND_GROUP`].
pub const S3API_COMMAND_GROUP: &str = "s3api";

/// The commands of that group this program performs, as the CLI spells them — the object
/// operations a command line carries out on its own: `put-object`, `get-object`, `head-object`
/// and `delete-object`. SOURCE: the `aws s3api` command reference. Every other command of the
/// group is one this program performs nothing of.
pub const PERFORMED_S3API_COMMANDS: [&str; 4] =
    ["put-object", "get-object", "head-object", "delete-object"];

/// The status an `s3api` command answers when the service refused its request: "254 -- The
/// command was successfully parsed and a request was made to the specified service but the
/// service returned an error" (AWS CLI return codes). It is the status a shell reads, so a
/// program written `if aws s3api put-object …; then … else … fi` takes its other branch.
pub const API_SERVICE_ERROR: i32 = 254;

/// The status an `s3api` command answers when the CLI itself could not carry it out — no
/// credential to sign with, a local file it was pointed at that is not there: "255 -- General
/// error" (AWS CLI return codes).
pub const API_COMMAND_ERROR: i32 = 255;

/// What ONE `aws s3api` command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiOperation {
    /// `put-object --bucket B --key K [--body FILE] [--content-type T]
    /// [--if-none-match '*'] [--if-match ETAG]`: the object written, with the local file whose
    /// bytes it carries — a `put-object` naming no body writes an empty object, which is what
    /// that invocation does — and the precondition the line made the write conditional on.
    PutObject {
        /// The object the command writes.
        target: ObjectAddress,
        /// The local path whose bytes it writes, and `None` for an invocation naming none.
        body: Option<String>,
        /// `--content-type`, the media type the object is stored under.
        content_type: Option<String>,
        /// The entity-tag precondition the line stated ([`WritePreconditions`]).
        preconditions: WritePreconditions,
    },
    /// `get-object --bucket B --key K [--part-number N] OUTFILE`: the object read, and the local
    /// path its bytes are written to — an operand of the command rather than an option.
    GetObject {
        /// The object the command reads.
        source: ObjectAddress,
        /// The local path its bytes are written to.
        outfile: String,
        /// `--part-number`, the one part of a multipart object the read is scoped to
        /// ([`PART_NUMBER_PARAMETER`]), and `None` for a read of the whole object.
        part_number: Option<i32>,
    },
    /// `head-object --bucket B --key K [--part-number N]`: the object's own metadata, with no
    /// bytes read.
    HeadObject {
        /// The object the command asks about.
        target: ObjectAddress,
        /// `--part-number`, the one part of a multipart object the question is scoped to
        /// ([`PART_NUMBER_PARAMETER`]), and `None` for a question about the whole object.
        part_number: Option<i32>,
    },
    /// `delete-object --bucket B --key K`: the object deleted.
    DeleteObject {
        /// The object the command deletes.
        target: ObjectAddress,
    },
}

impl ApiOperation {
    /// The API operation this command calls, as the CLI names it in its account of a refusal
    /// ([`store_answered`]).
    #[must_use]
    pub fn api_name(&self) -> &'static str {
        match self {
            Self::PutObject { .. } => "PutObject",
            Self::GetObject { .. } => "GetObject",
            Self::HeadObject { .. } => "HeadObject",
            Self::DeleteObject { .. } => "DeleteObject",
        }
    }
}

/// The ENTITY-TAG PRECONDITION a low-level WRITE names, which is what decides whether the
/// write happens at all.
///
/// `--if-none-match '*'` "uploads the object only if the object key name does not already exist
/// in the bucket specified" and is refused `412 Precondition Failed` otherwise
/// (`PutObjectRequest$IfNoneMatch`), which is how two writers make one key land exactly once;
/// `--if-match <etag>` writes only where the object the key holds is the one whose tag the line
/// named (`PutObjectRequest$IfMatch`), which is how a writer replaces exactly the version it
/// read. A line naming neither asks for an unconditional write, and whether a write a line DID
/// make conditional happens is the SERVICE's decision rather than this program's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WritePreconditions {
    /// `--if-match`, the tag the object the key holds must have.
    pub if_match: Option<String>,
    /// `--if-none-match`, which a write of a key that holds an object is refused for.
    pub if_none_match: Option<String>,
}

/// One `aws s3api` invocation: what it asks for, the Region it asks it in, and what the CLI
/// does with the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiCall {
    /// The operation the command line names.
    pub operation: ApiOperation,
    /// `--region`, the Region the call is addressed to — "the region to use", which overrides
    /// the one the environment holds — and `None` for a command line naming none, which is
    /// addressed to the Region its environment is in.
    pub region: Option<String>,
    /// `--output`, the format the answer is printed in.
    pub output: crate::aws_cli_options::OutputFormat,
    /// `--query`, the selection of the answer that is printed, and `None` for a line naming
    /// none — whose answer is printed whole.
    pub query: Option<crate::aws_cli_options::ResponseQuery>,
}

/// What the command line `arguments` — the words AFTER the program name — asks of the CLI's
/// low-level object commands, or `None` for every invocation this program performs nothing of.
///
/// It performs the four commands of [`PERFORMED_S3API_COMMANDS`] over the parameters those
/// commands take: `--bucket` and `--key`, which address the object, `--body` and
/// `--content-type` on a write, `--if-match` and `--if-none-match`, which make that write
/// CONDITIONAL ([`WritePreconditions`]), `--part-number`, which scopes a READ to one part of a
/// multipart object ([`PART_NUMBER_PARAMETER`]), the one OPERAND `get-object` takes (the file
/// whose bytes are written to), and the options EVERY command of the CLI takes — `--region`,
/// `--output`, `--query`, `--color` and the three switches that decide nothing about the call
/// ([`crate::aws_cli_options::GLOBAL_PARAMETERS`]) — each in both forms the CLI takes a
/// parameter's value in ([`parameter_of`]). A program that takes ONE member of an object's
/// metadata as a word of its own (`SIZE=$(aws s3api head-object … --query ContentLength --output
/// text)`) is written with those options, so a line carrying them is the invocation it writes.
/// Every other command of the group, every other parameter (each changes what the command does,
/// so a line carrying one is not this invocation), a line missing the parameters its command
/// needs, and one carrying an operand or a precondition its command does not take, is answered
/// nothing for.
#[must_use]
pub fn requested_api(arguments: &[String]) -> Option<ApiCall> {
    let mut words = arguments.iter().map(String::as_str);
    if words.next()? != S3API_COMMAND_GROUP {
        return None;
    }
    let command = words.next()?;
    if !PERFORMED_S3API_COMMANDS.contains(&command) {
        return None;
    }
    let (mut bucket, mut key, mut body, mut content_type, mut region) = (None, None, None, None, None);
    // The entity-tag precondition a WRITE may state ([`WritePreconditions`]), read in both
    // forms the CLI takes a parameter's value in like every other parameter here.
    let (mut if_match, mut if_none_match) = (None, None);
    // The one part of a multipart object a READ may be scoped to ([`PART_NUMBER_PARAMETER`]).
    let mut part_number = None;
    // The options every command takes that decide how the ANSWER is printed rather than what
    // the call is, read by the one reading of them this workspace has
    // ([`crate::aws_cli_options`]).
    let (mut output, mut query, mut color) = (None, None, None);
    // The options every command takes that this reading carries nothing of beyond their value
    // being one the option takes, each read once.
    let mut carried: Vec<&str> = Vec::new();
    let mut operands: Vec<String> = Vec::new();
    while let Some(word) = words.next() {
        if !word.starts_with("--") {
            operands.push(word.to_string());
            continue;
        }
        // A switch of the CLI's own takes no value at all, so nothing after it is read as one.
        if crate::aws_cli_options::GLOBAL_SWITCHES.contains(&word.trim_start_matches('-')) {
            continue;
        }
        // Both forms the CLI takes a parameter's value in, read the one way this workspace
        // reads them ([`parameter_of`]).
        let (parameter, value) = parameter_of(word, &mut words)?;
        let held = match parameter {
            "bucket" => &mut bucket,
            "key" => &mut key,
            "body" => &mut body,
            "content-type" => &mut content_type,
            "if-match" => &mut if_match,
            "if-none-match" => &mut if_none_match,
            PART_NUMBER_PARAMETER => &mut part_number,
            "region" => &mut region,
            "output" => &mut output,
            "query" => &mut query,
            "color" => &mut color,
            // The rest of the options EVERY command of every group takes, which decide nothing
            // about the call this command makes
            // ([`crate::aws_cli_options::GLOBAL_PARAMETERS`]): a line carrying one is still the
            // invocation it writes, so what it names is read for its value alone and nothing of
            // the call follows from it.
            _ if crate::aws_cli_options::GLOBAL_PARAMETERS.contains(&parameter) => {
                if !crate::aws_cli_options::global_value_accepted(parameter, &value)
                    || carried.contains(&parameter)
                {
                    return None;
                }
                carried.push(parameter);
                continue;
            }
            // Every other parameter changes what the command does, so a line carrying one is
            // not an invocation this program performs.
            _ => return None,
        };
        // A parameter given twice is not an invocation either.
        if held.is_some() {
            return None;
        }
        *held = Some(value);
    }
    let target = ObjectAddress {
        bucket: bucket.filter(|bucket| !bucket.is_empty())?,
        key: key.filter(|key| !key.is_empty())?,
    };
    // The part a read is scoped to is an INTEGER: "`--part-number` (integer)", so text that
    // spells no number is a line the CLI refuses before it makes any call.
    let part_number = match part_number {
        Some(written) => Some(written.trim().parse::<i32>().ok()?),
        None => None,
    };
    let operation = match command {
        "put-object" => {
            if !operands.is_empty() || part_number.is_some() {
                return None;
            }
            ApiOperation::PutObject {
                target,
                body,
                content_type,
                preconditions: WritePreconditions {
                    if_match,
                    if_none_match,
                },
            }
        }
        "get-object" => {
            if body.is_some() || content_type.is_some() || if_match.is_some()
                || if_none_match.is_some()
            {
                return None;
            }
            let [outfile] = &operands[..] else {
                return None;
            };
            ApiOperation::GetObject {
                source: target,
                outfile: outfile.clone(),
                part_number,
            }
        }
        _ => {
            if !operands.is_empty()
                || body.is_some()
                || content_type.is_some()
                || if_match.is_some()
                || if_none_match.is_some()
            {
                return None;
            }
            if command == "head-object" {
                ApiOperation::HeadObject {
                    target,
                    part_number,
                }
            } else {
                // The removal takes no part of its own: a line scoping one to a part is not an
                // invocation of this command.
                if part_number.is_some() {
                    return None;
                }
                ApiOperation::DeleteObject { target }
            }
        }
    };
    // The colouring decides nothing about the call or what is written for it, but a value the
    // option does not take is still a line the CLI refuses.
    if color.is_some_and(|written| !COLOR_VALUES.contains(&written.as_str())) {
        return None;
    }
    Some(ApiCall {
        operation,
        region,
        // The format and the selection the line asked for, read as every group reads them: a
        // format this program does not print and an expression the query language does not
        // accept are each a line the CLI refuses before it makes any call.
        output: match output {
            Some(written) => crate::aws_cli_options::OutputFormat::of(&written)?,
            None => crate::aws_cli_options::OutputFormat::default(),
        },
        query: match query {
            Some(written) => Some(crate::aws_cli_options::ResponseQuery::read(&written)?),
            None => None,
        },
    })
}

/// The values `--color` takes, which a line naming anything else is refused for — held here as
/// the one reading of that option states them ([`crate::aws_cli_options`]).
const COLOR_VALUES: [&str; 3] = ["on", "off", "auto"];

/// The parameter that scopes a READ to ONE part of a multipart object, as the CLI spells it:
/// "`--part-number` (integer) Part number of the object being read. This is a positive integer
/// between 1 and 10,000. Effectively performs a 'ranged' GET request for the part specified"
/// (`aws s3api get-object`, and the same parameter on `head-object`), which the API models as
/// `GetObjectRequest$PartNumber` and `HeadObjectRequest$PartNumber`. A line carrying it asks the
/// service about that part, so the answer carries that part's `ContentLength` beside the object's
/// `PartsCount`; the two READ commands take it and the write and the removal do not.
pub const PART_NUMBER_PARAMETER: &str = "part-number";

/// What the CLI prints for one low-level call whose answer is `document`: the document filtered
/// through the selection the line asked for and written in the format it asked for
/// ([`crate::aws_cli_options::printed_selection`]), which is how a program takes ONE member of
/// an object's metadata as a word of its own.
///
/// A call that answers no document at all prints nothing, whatever the line asked for: there is
/// no answer to select from. `Err` carries what the CLI reports about a selection it could not
/// make, which the caller reports as the command's own failure.
pub fn printed_api_answer(document: &str, call: &ApiCall) -> Result<String, String> {
    if document.trim().is_empty() {
        return Ok(String::new());
    }
    let parsed: ::serde_json::Value =
        ::serde_json::from_str(document).unwrap_or(::serde_json::Value::Null);
    crate::aws_cli_options::printed_selection(&parsed, call.output, call.query.as_ref())
}

/// Write `bytes` as the object at `address` through the low-level command, and answer what the
/// CLI prints for it: the response document, as the members the service answered.
///
/// The form every transfer of a session whose storage holds BYTES is carried in, beside
/// [`get_object_api_bytes`]; [`put_object_api`] is this one with the caller's text as those
/// bytes.
///
/// `preconditions` is what the line made the write CONDITIONAL on
/// ([`WritePreconditions`]), carried on the request so the write is the one the line asked for
/// and whether it happens is Amazon S3's own decision — a write it refuses is reported with the
/// code and the sentence the service answered, exactly as any other refusal of this program's
/// calls is ([`store_answered`]).
pub async fn put_object_api_bytes(
    client: &::aws_sdk_s3::Client,
    address: &ObjectAddress,
    bytes: &[u8],
    content_type: Option<&str>,
    max_bytes: usize,
    preconditions: &WritePreconditions,
) -> Result<String, String> {
    if bytes.len() > max_bytes {
        return Err(format!(
            "The file is past the {max_bytes} bytes one transfer carries."
        ));
    }
    let mut request = client
        .put_object()
        .bucket(&address.bucket)
        .key(&address.key)
        .set_if_match(preconditions.if_match.clone())
        .set_if_none_match(preconditions.if_none_match.clone())
        .body(::aws_sdk_s3::primitives::ByteStream::from(bytes.to_vec()));
    if let Some(content_type) = content_type {
        request = request.content_type(content_type);
    }
    let written = request
        .send()
        .await
        .map_err(|error| store_answered("PutObject", &error))?;
    Ok(printed_document(&[("ETag", written.e_tag().map(ToString::to_string))]))
}

/// [`put_object_api_bytes`] with `contents` as the bytes written, for a caller whose own storage
/// holds text.
pub async fn put_object_api(
    client: &::aws_sdk_s3::Client,
    address: &ObjectAddress,
    contents: &str,
    content_type: Option<&str>,
    max_bytes: usize,
    preconditions: &WritePreconditions,
) -> Result<String, String> {
    put_object_api_bytes(
        client,
        address,
        contents.as_bytes(),
        content_type,
        max_bytes,
        preconditions,
    )
    .await
}

/// Read the object at `address` through the low-level command: its BYTES, and what the CLI
/// prints for the call — the metadata members the service answered.
///
/// An object is BYTES, and so is the file a transfer lands in on a machine whose storage holds
/// bytes, so this is the form every transfer of such a session is carried in; a caller whose own
/// storage holds TEXT reads [`get_object_api`] instead, which is this and the reading that the
/// bytes are text.
pub async fn get_object_api_bytes(
    client: &::aws_sdk_s3::Client,
    address: &ObjectAddress,
    max_bytes: usize,
    part_number: Option<i32>,
) -> Result<(Vec<u8>, String), String> {
    let mut request = client.get_object().bucket(&address.bucket).key(&address.key);
    match part_number {
        // A part-scoped read "effectively performs a 'ranged' GET request for the part
        // specified" ([`PART_NUMBER_PARAMETER`]), and the two cannot be asked for together, so
        // the part is the window and no `Range` is stated beside it.
        Some(part_number) => request = request.part_number(part_number),
        // RANGED, so an object past the bound is never buffered whole.
        None => request = request.range(format!("bytes=0-{max_bytes}")),
    }
    let read = request
        .send()
        .await
        .map_err(|error| store_answered("GetObject", &error))?;
    let document = printed_object_metadata(
        read.content_length(),
        read.content_type(),
        read.e_tag(),
        read.parts_count(),
    );
    // A PART-scoped read states no `Range` of its own, so what holds it to the bytes this process
    // carries is the LENGTH the answer declares: a part past that bound is refused before its
    // bytes are collected at all, which is what the range does for a whole-object read.
    let declared = read.content_length().unwrap_or_default();
    if declared > i64::try_from(max_bytes).unwrap_or(i64::MAX) {
        return Err(format!(
            "The object is past the {max_bytes} bytes one transfer carries."
        ));
    }
    let bytes = read
        .body
        .collect()
        .await
        .map_err(|error| format!("The object did not arrive in full: {error}"))?
        .into_bytes();
    if bytes.len() > max_bytes {
        return Err(format!(
            "The object is past the {max_bytes} bytes one transfer carries."
        ));
    }
    Ok((bytes.to_vec(), document))
}

/// Read the object at `address` through the low-level command: its bytes, and what the CLI
/// prints for the call — the metadata members the service answered.
///
/// [`get_object_api_bytes`] for a caller whose own storage holds TEXT: an object that is not text
/// is no file of such a storage, so it is reported as a transfer that wrote none.
pub async fn get_object_api(
    client: &::aws_sdk_s3::Client,
    address: &ObjectAddress,
    max_bytes: usize,
    part_number: Option<i32>,
) -> Result<(String, String), String> {
    let (bytes, document) = get_object_api_bytes(client, address, max_bytes, part_number).await?;
    let text = String::from_utf8(bytes)
        .map_err(|_| "The object is not text, so no file was written.".to_string())?;
    Ok((text, document))
}

/// Ask about the object at `address` without reading it, and answer what the CLI prints: the
/// metadata members the service answered.
///
/// `part_number` is the one part the question is scoped to ([`PART_NUMBER_PARAMETER`]), which is
/// what makes the answer carry that part's own `ContentLength` beside the object's `PartsCount` —
/// "the count of parts this object has" (`HeadObjectOutput$PartsCount`), which the service reports
/// only for a part-scoped question about an object uploaded as a multipart upload.
pub async fn head_object_api(
    client: &::aws_sdk_s3::Client,
    address: &ObjectAddress,
    part_number: Option<i32>,
) -> Result<String, String> {
    let read = client
        .head_object()
        .bucket(&address.bucket)
        .key(&address.key)
        .set_part_number(part_number)
        .send()
        .await
        .map_err(|error| store_answered("HeadObject", &error))?;
    Ok(printed_object_metadata(
        read.content_length(),
        read.content_type(),
        read.e_tag(),
        read.parts_count(),
    ))
}

/// What the CLI prints for a call that answered an object's own METADATA, as the members such an
/// answer carries and the JSON type each of them has.
///
/// `ContentLength` is "size of the body in bytes" (`HeadObjectOutput$ContentLength`, a long) and
/// `PartsCount` "the count of parts this object has" (`HeadObjectOutput$PartsCount`, an integer),
/// so each is printed as the NUMBER it is; `ContentType` and `ETag` are strings. A program that
/// reads the answer as JSON compares those two against numbers, so an answer that printed them as
/// text would answer every such comparison wrongly.
///
/// The ONE member list of an object-metadata answer in this workspace, so a guest reading an
/// object through any of them is answered the same members under the same types.
#[must_use]
pub fn printed_object_metadata(
    content_length: Option<i64>,
    content_type: Option<&str>,
    etag: Option<&str>,
    parts_count: Option<i32>,
) -> String {
    printed_typed_document(&[
        ("ContentLength", content_length.map(::serde_json::Value::from)),
        ("ContentType", content_type.map(::serde_json::Value::from)),
        ("ETag", etag.map(::serde_json::Value::from)),
        ("PartsCount", parts_count.map(::serde_json::Value::from)),
    ])
}

/// [`printed_document`] for a member list whose values carry their own JSON TYPES rather than the
/// text of each: the one printing path, with the typing the service's own answer has.
#[must_use]
pub fn printed_typed_document(members: &[(&str, Option<::serde_json::Value>)]) -> String {
    crate::aws_cli_options::printed_answer(
        &typed_document(members),
        crate::aws_cli_options::OutputFormat::Json,
    )
}

/// What the CLI prints for one call: the response document, carrying the members the service
/// ANSWERED and no others — a member it answered nothing for is absent, never filled in — as
/// the pretty-printed JSON the CLI's default output format is.
///
/// The RENDERING is the workspace's one rendering of that format
/// ([`crate::aws_cli_options::printed_answer`]); what this spelling adds is the member LIST a
/// group whose response members are known states, which it builds the document out of. So every
/// command group prints an answer in the same format whichever spelling it uses
/// ([`crate::aws_sns_cli`]).
#[must_use]
pub fn printed_document(members: &[(&str, Option<String>)]) -> String {
    crate::aws_cli_options::printed_answer(
        &answered_document(members),
        crate::aws_cli_options::OutputFormat::Json,
    )
}

/// What the CLI prints for one call in its `text` format: the values the service ANSWERED,
/// separated by tabs — "the output is formatted as multiple lines of tab-separated string values"
/// (AWS CLI, controlling command output) — where a member it answered nothing for is absent rather
/// than filled in.
///
/// Beside [`printed_document`] for the same reason, and through the same one rendering of the
/// format.
#[must_use]
pub fn printed_values(members: &[(&str, Option<String>)]) -> String {
    crate::aws_cli_options::printed_answer(
        &answered_document(members),
        crate::aws_cli_options::OutputFormat::Text,
    )
}

/// The response document a group's member list IS: the members the service answered, each as the
/// text it answered, and no entry at all for one it answered nothing for.
pub(crate) fn answered_document(members: &[(&str, Option<String>)]) -> ::serde_json::Value {
    let typed: Vec<(&str, Option<::serde_json::Value>)> = members
        .iter()
        .map(|(name, value)| {
            (
                *name,
                value.clone().map(::serde_json::Value::String),
            )
        })
        .collect();
    typed_document(&typed)
}

/// [`answered_document`] for a member list whose values carry their own JSON types: the members
/// the service answered, each as the value it answered, and no entry for one it answered nothing
/// for.
fn typed_document(members: &[(&str, Option<::serde_json::Value>)]) -> ::serde_json::Value {
    ::serde_json::Value::Object(
        members
            .iter()
            .filter_map(|(name, value)| {
                value.clone().map(|value| ((*name).to_string(), value))
            })
            .collect(),
    )
}

/// The object at `address`, as the BYTES a transfer carries — read whole and bounded by
/// `max_bytes`, which is the caller's bound on what one transfer takes into this process.
///
/// `Err` carries what the CLI would report about the transfer: the store's own refusal, or an
/// object past that bound.
pub async fn get_object_bytes(
    client: &::aws_sdk_s3::Client,
    address: &ObjectAddress,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let read = client
        .get_object()
        .bucket(&address.bucket)
        .key(&address.key)
        // RANGED, so an object past the bound is never buffered whole: the one byte past it is
        // what shows it is.
        .range(format!("bytes=0-{max_bytes}"))
        .send()
        .await
        .map_err(|error| store_answered("GetObject", &error))?;
    let bytes = read
        .body
        .collect()
        .await
        .map_err(|error| format!("The object did not arrive in full: {error}"))?
        .into_bytes();
    if bytes.len() > max_bytes {
        return Err(format!(
            "The object is past the {max_bytes} bytes one transfer carries."
        ));
    }
    Ok(bytes.to_vec())
}

/// The object at `address`, as the text a transfer carries — [`get_object_bytes`] for a caller
/// whose own storage holds TEXT, so an object that is not text is a transfer that wrote no file.
pub async fn get_object_text(
    client: &::aws_sdk_s3::Client,
    address: &ObjectAddress,
    max_bytes: usize,
) -> Result<String, String> {
    let bytes = get_object_bytes(client, address, max_bytes).await?;
    String::from_utf8(bytes)
        .map_err(|_| "The object is not text, so no file was written.".to_string())
}

/// Write `bytes` as the object at `address`, up to the caller's `max_bytes`.
///
/// `carrying` is the NAME of the file whose bytes these are, which is what the object's media
/// type is guessed from ([`guessed_content_type`]): the CLI "attempts to guess the content type"
/// of an upload from the file's own name, so an object carried up from `index.html` is held as
/// `text/html` and a client reading it back is answered that type rather than the store's
/// fallback. `None` for a write whose bytes came from the command's own standard input, which
/// names no file at all, and for one whose file name the caller does not know — a guess has
/// nothing to read then, and the store's own default is what the object carries.
pub async fn put_object_write(
    client: &::aws_sdk_s3::Client,
    address: &ObjectAddress,
    bytes: &[u8],
    max_bytes: usize,
    carrying: Option<&str>,
) -> Result<(), String> {
    if bytes.len() > max_bytes {
        return Err(format!(
            "The file is past the {max_bytes} bytes one transfer carries."
        ));
    }
    client
        .put_object()
        .bucket(&address.bucket)
        .key(&address.key)
        .set_content_type(carrying.and_then(guessed_content_type).map(str::to_string))
        .body(::aws_sdk_s3::primitives::ByteStream::from(bytes.to_vec()))
        .send()
        .await
        .map(|_written| ())
        .map_err(|error| store_answered("PutObject", &error))
}

/// The media type the CLI gives an object it uploads, guessed from the name of the file it
/// carries — and `None` for a name whose suffix the guess knows no type for, which is an upload
/// that states no type at all and leaves the object with the store's own default.
///
/// The guess itself is the maintained media-type table (`mime_guess`), which is the same
/// suffix-to-type mapping the CLI's own guess reads, so neither this emulator nor a client has
/// a second table to keep.
#[must_use]
pub fn guessed_content_type(file_name: &str) -> Option<&'static str> {
    ::mime_guess::from_path(file_name).first_raw()
}

/// [`put_object_write`] with `contents` as the bytes written, for a caller whose own storage
/// holds text.
pub async fn put_object_text(
    client: &::aws_sdk_s3::Client,
    address: &ObjectAddress,
    contents: &str,
    max_bytes: usize,
    carrying: Option<&str>,
) -> Result<(), String> {
    put_object_write(client, address, contents.as_bytes(), max_bytes, carrying).await
}

/// Copy the object at `source` to `destination`, in the store itself — the one transfer whose
/// bytes never enter this process.
pub async fn copy_object(
    client: &::aws_sdk_s3::Client,
    source: &ObjectAddress,
    destination: &ObjectAddress,
) -> Result<(), String> {
    client
        .copy_object()
        .bucket(&destination.bucket)
        .key(&destination.key)
        .copy_source(format!("{}/{}", source.bucket, source.key))
        .send()
        .await
        .map(|_copied| ())
        .map_err(|error| store_answered("CopyObject", &error))
}

/// Delete the object at `address`.
pub async fn delete_object(
    client: &::aws_sdk_s3::Client,
    address: &ObjectAddress,
) -> Result<(), String> {
    client
        .delete_object()
        .bucket(&address.bucket)
        .key(&address.key)
        .send()
        .await
        .map(|_deleted| ())
        .map_err(|error| store_answered("DeleteObject", &error))
}

#[cfg(test)]
mod tests {
    use super::{
        guessed_content_type, object_shown, requested, requested_api, requested_region, ApiCall,
        ApiOperation, Location, ObjectAddress, Requested, WritePreconditions,
    };

    /// The words of a command line after the program name, as a session hands them to a
    /// program.
    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(ToString::to_string).collect()
    }

    /// RULE: the media type of an upload is guessed from the NAME of the file it carries, and a
    /// name whose suffix the table knows no type for is an upload that states none.
    ///
    /// The rows span what the rule generalises over: the suffixes a published tree is made of
    /// (markup, a stylesheet, a document, plain text, an archive, an image), a name carrying a
    /// path and several dots, a suffix spelled in upper case, a name with no suffix at all, and
    /// one whose suffix no table carries.
    #[test]
    fn an_uploads_media_type_is_guessed_from_its_file_name() {
        // (case, the file name, the media type the guess answers).
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("markup", "index.html", Some("text/html")),
            ("a stylesheet", "/tmp/contents/css/site.css", Some("text/css")),
            ("a document", "data/report.json", Some("application/json")),
            ("plain text", "hello.txt", Some("text/plain")),
            ("an archive", "/tmp/source.zip", Some("application/zip")),
            ("an image", "pictures/logo.png", Some("image/png")),
            ("a name carrying several dots", "site.min.css", Some("text/css")),
            ("a suffix in upper case", "README.TXT", Some("text/plain")),
            ("a name with no suffix at all", "/tmp/archive", None),
            ("a suffix no table carries", "payload.unknownsuffix", None),
        ];
        for (case, file_name, expected) in rows {
            let guessed = guessed_content_type(file_name);
            assert_eq!(
                guessed, *expected,
                "case {case:?}: expected {expected:?} for {file_name:?}, got {guessed:?}"
            );
        }
    }

    /// RULE: `aws s3 cp|mv|rm` over the operands those commands take is what this program
    /// performs, and every other invocation is one it answers nothing for — so the session
    /// reports it as a command it could not run rather than as a transfer.
    #[test]
    fn the_invocations_this_program_performs() {
        let object = |bucket: &str, key: &str| ObjectAddress {
            bucket: bucket.to_string(),
            key: key.to_string(),
        };
        // (case, the arguments after `aws`, what it asks for)
        let rows: [(&str, &str, Option<Requested>); 22] = [
            (
                "an upload",
                "s3 cp /tmp/out.txt s3://reports/output/out.txt",
                Some(Requested::Carry {
                    from: Location::Local("/tmp/out.txt".to_string()),
                    to: Location::Object(object("reports", "output/out.txt")),
                    taking_source_away: false,
                }),
            ),
            (
                "a download",
                "s3 cp s3://reports/input/in.txt /tmp/in.txt",
                Some(Requested::Carry {
                    from: Location::Object(object("reports", "input/in.txt")),
                    to: Location::Local("/tmp/in.txt".to_string()),
                    taking_source_away: false,
                }),
            ),
            (
                "a copy between two objects",
                "s3 cp s3://reports/a s3://archive/b",
                Some(Requested::Carry {
                    from: Location::Object(object("reports", "a")),
                    to: Location::Object(object("archive", "b")),
                    taking_source_away: false,
                }),
            ),
            (
                "a move",
                "s3 mv /tmp/out.txt s3://reports/out.txt",
                Some(Requested::Carry {
                    from: Location::Local("/tmp/out.txt".to_string()),
                    to: Location::Object(object("reports", "out.txt")),
                    taking_source_away: true,
                }),
            ),
            (
                "a removal",
                "s3 rm s3://reports/out.txt",
                Some(Requested::Remove {
                    target: object("reports", "out.txt"),
                }),
            ),
            ("another command of the group", "s3 sync /tmp s3://reports", None),
            ("another command group", "ec2 describe-instances", None),
            (
                "an option, which changes what the command does",
                "s3 cp --recursive /tmp s3://reports/tree",
                None,
            ),
            (
                "the Region option, which changes nothing about the transfer",
                "s3 cp /tmp/out.txt s3://reports/out.txt --region eu-west-1",
                Some(Requested::Carry {
                    from: Location::Local("/tmp/out.txt".to_string()),
                    to: Location::Object(object("reports", "out.txt")),
                    taking_source_away: false,
                }),
            ),
            (
                "the Region option before the operands, where it reads the same",
                "s3 rm --region ap-southeast-2 s3://reports/out.txt",
                Some(Requested::Remove {
                    target: object("reports", "out.txt"),
                }),
            ),
            (
                "the Region option with no Region after it",
                "s3 cp /tmp/out.txt s3://reports/out.txt --region",
                None,
            ),
            (
                "the Region option written with its value attached",
                "s3 cp /tmp/out.txt s3://reports/out.txt --region=eu-west-1",
                Some(Requested::Carry {
                    from: Location::Local("/tmp/out.txt".to_string()),
                    to: Location::Object(object("reports", "out.txt")),
                    taking_source_away: false,
                }),
            ),
            (
                "the Region option twice",
                "s3 cp /tmp/out.txt s3://reports/out.txt --region eu-west-1 --region us-east-2",
                None,
            ),
            ("a transfer between two local paths", "s3 cp /tmp/one /tmp/two", None),
            ("an address naming no object", "s3 cp /tmp/one s3://reports", None),
            ("an address naming a prefix", "s3 cp /tmp/one s3://reports/tree/", None),
            ("too few operands", "s3 cp /tmp/one", None),
            (
                "a Hadoop filesystem scheme, which these commands do not take",
                "s3 cp s3a://reports/a /tmp/one",
                None,
            ),
            (
                "an upload from the command's own standard input",
                "s3 cp - s3://reports/stream.txt",
                Some(Requested::Carry {
                    from: Location::Stream,
                    to: Location::Object(object("reports", "stream.txt")),
                    taking_source_away: false,
                }),
            ),
            (
                "a download to the command's own standard output",
                "s3 cp s3://reports/stream.txt -",
                Some(Requested::Carry {
                    from: Location::Object(object("reports", "stream.txt")),
                    to: Location::Stream,
                    taking_source_away: false,
                }),
            ),
            (
                "a transfer between the two streams, which reaches no store",
                "s3 cp - -",
                None,
            ),
            (
                "a move written with the stream operand, which `mv` does not take",
                "s3 mv - s3://reports/stream.txt",
                None,
            ),
        ];
        for (case, line, expected) in rows {
            let asked = requested(&words(line));
            assert_eq!(
                asked, expected,
                "case {case:?}: expected {expected:?}, got {asked:?}"
            );
        }
    }

    /// RULE: the Region a transfer command line names with the Region option is the Region its
    /// calls are addressed to, and a line naming none addresses the Region its environment is
    /// in — the same reading the low-level group's commands get.
    ///
    /// The rows differ along where the option stands in the line, which command carries it,
    /// and the lines that name no Region at all.
    #[test]
    fn the_region_a_transfer_addresses_its_calls_to() {
        // (case, the arguments after `aws`, the Region the calls go to)
        let rows: [(&str, &str, Option<&str>); 8] = [
            (
                "a line naming none",
                "s3 cp /tmp/out.txt s3://reports/out.txt",
                None,
            ),
            (
                "an upload naming one",
                "s3 cp /tmp/out.txt s3://reports/out.txt --region eu-west-1",
                Some("eu-west-1"),
            ),
            (
                "a copy between two objects naming one",
                "s3 cp s3://reports/a s3://reports/b --region us-east-2",
                Some("us-east-2"),
            ),
            (
                "a move naming one before its operands",
                "s3 mv --region ap-northeast-1 /tmp/out.txt s3://reports/out.txt",
                Some("ap-northeast-1"),
            ),
            (
                "a removal naming one",
                "s3 rm s3://reports/out.txt --region sa-east-1",
                Some("sa-east-1"),
            ),
            (
                "a line this program performs nothing of",
                "s3 sync /tmp s3://reports --region eu-west-1",
                None,
            ),
            (
                "the option written with its value attached",
                "s3 cp /tmp/out.txt s3://reports/out.txt --region=eu-central-1",
                Some("eu-central-1"),
            ),
            (
                "that spelling with nothing after the `=`",
                "s3 cp /tmp/out.txt s3://reports/out.txt --region=",
                None,
            ),
        ];
        for (case, line, expected) in rows {
            let addressed = requested_region(&words(line));
            assert_eq!(
                addressed.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {addressed:?}"
            );
        }
    }

    /// RULE: `aws s3api put-object|get-object|head-object|delete-object` over the parameters
    /// those commands take — the options every command of the CLI takes among them — is what
    /// this program performs of the low-level group, and every other invocation is one it
    /// answers nothing for.
    ///
    /// The rows differ along the command, which parameters the line carries (the address
    /// alone, a body, a media type, another Region, the format and the selection the answer is
    /// printed with, a switch that decides nothing), the operand `get-object` takes, and the
    /// forms that are not an invocation of these commands at all.
    #[test]
    fn the_low_level_invocations_this_program_performs() {
        let object = |bucket: &str, key: &str| ObjectAddress {
            bucket: bucket.to_string(),
            key: key.to_string(),
        };
        /// One invocation with nothing but the operation named, which is every row's base.
        fn asked_for(operation: ApiOperation) -> ApiCall {
            ApiCall {
                operation,
                region: None,
                output: crate::aws_cli_options::OutputFormat::Json,
                query: None,
            }
        }
        // (case, the arguments after `aws`, what it asks for)
        let rows: [(&str, &str, Option<ApiCall>); 24] = [
            (
                "a write of a local file",
                "s3api put-object --bucket reports --key out.txt --body /tmp/out.txt",
                Some(asked_for(ApiOperation::PutObject {
                    target: object("reports", "out.txt"),
                    body: Some("/tmp/out.txt".to_string()),
                    content_type: None,
                    preconditions: WritePreconditions::default(),
                })),
            ),
            (
                // The form a worker that must write each result EXACTLY ONCE is written in.
                "a write conditional on the key holding nothing",
                "s3api put-object --bucket reports --key out.txt --body /tmp/out.txt \
                 --if-none-match *",
                Some(asked_for(ApiOperation::PutObject {
                    target: object("reports", "out.txt"),
                    body: Some("/tmp/out.txt".to_string()),
                    content_type: None,
                    preconditions: WritePreconditions {
                        if_match: None,
                        if_none_match: Some("*".to_string()),
                    },
                })),
            ),
            (
                "a write conditional on the tag the key holds, written with equals signs",
                "s3api put-object --bucket=reports --key=out.txt --if-match=\"abc123\"",
                Some(asked_for(ApiOperation::PutObject {
                    target: object("reports", "out.txt"),
                    body: None,
                    content_type: None,
                    preconditions: WritePreconditions {
                        if_match: Some("\"abc123\"".to_string()),
                        if_none_match: None,
                    },
                })),
            ),
            (
                "a precondition on a command that takes none",
                "s3api head-object --bucket reports --key in.txt --if-none-match *",
                None,
            ),
            (
                "a write naming no body, which writes an empty object",
                "s3api put-object --bucket reports --key marker",
                Some(asked_for(ApiOperation::PutObject {
                    target: object("reports", "marker"),
                    body: None,
                    content_type: None,
                    preconditions: WritePreconditions::default(),
                })),
            ),
            (
                "a write stating the object's media type, in another Region",
                "s3api put-object --bucket reports --key out.json --body /tmp/out.json \
                 --content-type application/json --region eu-west-1",
                Some(ApiCall {
                    region: Some("eu-west-1".to_string()),
                    ..asked_for(ApiOperation::PutObject {
                        target: object("reports", "out.json"),
                        body: Some("/tmp/out.json".to_string()),
                        content_type: Some("application/json".to_string()),
                        preconditions: WritePreconditions::default(),
                    })
                }),
            ),
            (
                "a read into the file the command names",
                "s3api get-object --bucket reports --key in.txt /tmp/in.txt",
                Some(asked_for(ApiOperation::GetObject {
                    source: object("reports", "in.txt"),
                    outfile: "/tmp/in.txt".to_string(),
                    part_number: None,
                })),
            ),
            (
                "a question about the object alone",
                "s3api head-object --bucket reports --key in.txt",
                Some(asked_for(ApiOperation::HeadObject {
                    target: object("reports", "in.txt"),
                    part_number: None,
                })),
            ),
            (
                // The form a program that takes ONE member of the answer as a word of its own
                // is written in.
                "a question whose one answered member is printed as a word",
                "s3api head-object --bucket reports --key in.txt --query ContentLength \
                 --output text",
                Some(ApiCall {
                    output: crate::aws_cli_options::OutputFormat::Text,
                    query: crate::aws_cli_options::ResponseQuery::read("ContentLength"),
                    ..asked_for(ApiOperation::HeadObject {
                        target: object("reports", "in.txt"),
                        part_number: None,
                    })
                }),
            ),
            (
                "a write carrying the switches that decide nothing about the call",
                "s3api put-object --bucket reports --key marker --no-cli-pager --no-paginate",
                Some(asked_for(ApiOperation::PutObject {
                    target: object("reports", "marker"),
                    body: None,
                    content_type: None,
                    preconditions: WritePreconditions::default(),
                })),
            ),
            (
                "a removal",
                "s3api delete-object --bucket reports --key out.txt",
                Some(asked_for(ApiOperation::DeleteObject {
                    target: object("reports", "out.txt"),
                })),
            ),
            (
                "another command of the group",
                "s3api list-objects-v2 --bucket reports",
                None,
            ),
            (
                "a parameter these commands do not take",
                "s3api put-object --bucket reports --key out.txt --acl public-read",
                None,
            ),
            ("a line naming no key", "s3api put-object --bucket reports", None),
            (
                "a parameter with no value after it",
                "s3api head-object --bucket reports --key",
                None,
            ),
            (
                "the values written with equals signs, the CLI's other form",
                "s3api head-object --bucket=reports --key=in.txt",
                Some(asked_for(ApiOperation::HeadObject {
                    target: object("reports", "in.txt"),
                    part_number: None,
                })),
            ),
            (
                "a read naming no file to write",
                "s3api get-object --bucket reports --key in.txt",
                None,
            ),
            (
                "a write carrying an operand it does not take",
                "s3api put-object --bucket reports --key out.txt /tmp/out.txt",
                None,
            ),
            (
                "a format this program does not print",
                "s3api head-object --bucket reports --key in.txt --output yaml",
                None,
            ),
            (
                // The form a program that reads a multipart object's layout before reducing it
                // is written in.
                "a question scoped to one part of a multipart object",
                "s3api head-object --bucket reports --key input/payload.bin --part-number 1",
                Some(asked_for(ApiOperation::HeadObject {
                    target: object("reports", "input/payload.bin"),
                    part_number: Some(1),
                })),
            ),
            (
                "that part written with an equals sign, the CLI's other form",
                "s3api head-object --bucket=reports --key=input/payload.bin --part-number=3",
                Some(asked_for(ApiOperation::HeadObject {
                    target: object("reports", "input/payload.bin"),
                    part_number: Some(3),
                })),
            ),
            (
                "a read scoped to one part, into the file the command names",
                "s3api get-object --bucket reports --key input/payload.bin --part-number 2 \
                 /tmp/part2",
                Some(asked_for(ApiOperation::GetObject {
                    source: object("reports", "input/payload.bin"),
                    outfile: "/tmp/part2".to_string(),
                    part_number: Some(2),
                })),
            ),
            (
                "a part that spells no integer at all",
                "s3api head-object --bucket reports --key in.txt --part-number first",
                None,
            ),
            (
                "a part on a command that takes none",
                "s3api put-object --bucket reports --key out.txt --part-number 1",
                None,
            ),
        ];
        for (case, line, expected) in rows {
            let asked = requested_api(&words(line));
            assert_eq!(
                asked, expected,
                "case {case:?}: expected {expected:?}, got {asked:?}"
            );
            assert!(
                requested(&words(line)).is_none(),
                "case {case:?}: the file-oriented reading answers nothing for an s3api line"
            );
        }
        let put = requested_api(&words(
            "s3api put-object --bucket reports --key out.txt --body /tmp/out.txt",
        ))
        .expect("the line names a call");
        assert_eq!(
            put.operation.api_name(),
            "PutObject",
            "the operation a refusal is reported under is the API's own name"
        );
    }

    /// RULE: the CLI reports a transfer under what it DID with the file, naming the two ends
    /// as the command line wrote them.
    #[test]
    fn the_word_and_the_ends_a_transfer_is_reported_under() {
        // (case, the arguments after `aws`, the word, the ends)
        let rows: [(&str, &str, &str, &str); 5] = [
            (
                "an upload",
                "s3 cp /tmp/out.txt s3://reports/out.txt",
                "upload",
                "/tmp/out.txt to s3://reports/out.txt",
            ),
            (
                "a download",
                "s3 cp s3://reports/in.txt /tmp/in.txt",
                "download",
                "s3://reports/in.txt to /tmp/in.txt",
            ),
            (
                "a copy",
                "s3 cp s3://reports/a s3://archive/b",
                "copy",
                "s3://reports/a to s3://archive/b",
            ),
            (
                "a move",
                "s3 mv /tmp/out.txt s3://reports/out.txt",
                "move",
                "/tmp/out.txt to s3://reports/out.txt",
            ),
            (
                "a removal",
                "s3 rm s3://reports/out.txt",
                "delete",
                "s3://reports/out.txt",
            ),
        ];
        for (case, line, word, shown) in rows {
            let asked = requested(&words(line)).expect("the line names a transfer");
            assert_eq!(
                asked.reported_word(),
                word,
                "case {case:?}: expected the word {word:?}, got {:?}",
                asked.reported_word()
            );
            assert_eq!(
                asked.shown(),
                shown,
                "case {case:?}: expected the ends {shown:?}, got {:?}",
                asked.shown()
            );
        }
        let address = ObjectAddress {
            bucket: "reports".to_string(),
            key: "a/b.txt".to_string(),
        };
        assert_eq!(
            object_shown(&address),
            "s3://reports/a/b.txt",
            "an address is shown as the command line writes it"
        );
    }

    /// RULE: the options EVERY command of every group takes decide nothing about which call the
    /// command makes, so a line of either of this module's groups that carries one is the
    /// invocation it writes — and a value one of them does not take is still a line the CLI
    /// refuses.
    ///
    /// The rows span what the rule generalises over: the GROUP the command belongs to (the
    /// low-level object commands and the file-oriented transfers), WHICH option the line carries
    /// (the two socket timeouts of the CLI's own client, the switches, the colouring, the Region),
    /// both spellings a value is written in, and a value the option does not take.
    #[test]
    fn the_options_every_command_takes_leave_either_groups_invocation_as_written() {
        // (case, the arguments after `aws`, whether the line is the invocation it writes)
        let rows: [(&str, &str, bool); 10] = [
            (
                "a low-level write bounding how long its client waits",
                "s3api put-object --bucket reports --key out.txt --body /tmp/out.txt \
                 --cli-connect-timeout 5 --cli-read-timeout 20",
                true,
            ),
            (
                "the same with the values attached to the options",
                "s3api put-object --bucket=reports --key=out.txt --cli-read-timeout=70",
                true,
            ),
            (
                "a low-level read bounding the same waits",
                "s3api get-object --bucket reports --key in.txt --cli-read-timeout 0 /tmp/in.txt",
                true,
            ),
            (
                "a wait that spells no whole number of seconds",
                "s3api put-object --bucket reports --key out.txt --cli-read-timeout fast",
                false,
            ),
            (
                "an UPLOAD bounding how long its client waits",
                "s3 cp /tmp/out.txt s3://reports/out.txt --cli-connect-timeout 5",
                true,
            ),
            (
                "a transfer with the pager and the pagination turned off",
                "s3 cp s3://reports/in.txt /tmp/in.txt --no-cli-pager --no-paginate",
                true,
            ),
            (
                "a transfer naming the Region beside a timeout",
                "s3 rm s3://reports/out.txt --region eu-west-1 --cli-read-timeout 30",
                true,
            ),
            (
                "a transfer asking for a colouring the option does not take",
                "s3 cp /tmp/out.txt s3://reports/out.txt --color maybe",
                false,
            ),
            (
                // One of the options that DO decide something about the call.
                "a transfer addressed to another endpoint",
                "s3 cp /tmp/out.txt s3://reports/out.txt --endpoint-url https://example.invalid",
                false,
            ),
            (
                "a transfer carrying an option that changes what it carries",
                "s3 cp /tmp/out s3://reports/out --recursive",
                false,
            ),
        ];
        for (case, line, performed) in rows {
            let held = words(line);
            let asked = requested_api(&held).is_some() || requested(&held).is_some();
            assert_eq!(
                asked, performed,
                "case {case:?}: expected the line to be performed={performed}, got {asked}"
            );
        }
        // ... and the Region such a line names is still the Region its calls go to, whichever
        // group's command it is.
        let region = requested_region(&words(
            "s3 cp /tmp/out.txt s3://reports/out.txt --cli-read-timeout 30 --region=eu-west-1",
        ));
        assert_eq!(
            region.as_deref(),
            Some("eu-west-1"),
            "case \"a transfer naming the Region beside a timeout\": expected the Region the line \
             names, got {region:?}"
        );
    }
}
