// SPDX-License-Identifier: CC0-1.0

//! The AWS CLI a LAYER of a function ships: the `aws s3` transfers a handler's own child
//! process asks for, really performed against this emulator's Amazon S3 as the function's
//! execution role.
//!
//! # Why an execution environment has one
//!
//! A managed runtime's own image has no AWS CLI — it is not one of the sandbox's utilities
//! ([`super::guest_child_process`]) — so a handler that needs one ships it in a LAYER, which
//! "Lambda extracts … into the `/opt` directory". That is exactly the shape of every custom
//! resource provider that publishes files into a bucket: the provider's handler runs the CLI
//! its layer carries as a child process,
//!
//! ```text
//! subprocess.check_call(["/opt/awscli/aws", "s3", "cp", "s3://assets/source.zip", archive])
//! subprocess.check_call(["/opt/awscli/aws", "s3", "sync", "--delete", contents, destination])
//! ```
//!
//! and reports what the transfer came to. An environment that performs nothing for that child
//! answers the handler a program that is not there, so the objects the caller asked for are
//! never written and the work the invocation was made for silently does not happen.
//!
//! # What is performed, and on what evidence
//!
//! The program is performed where the environment's own mounts HOLD it: the catalog answers
//! for the path a layer really carries the CLI at ([`Self::provides`]), and for no other path
//! — so an environment whose layers ship no such program still answers its handler the
//! `FileNotFoundError` a command search ending with nothing raises. The file's own BYTES are
//! the real CLI's, which no interpreter of this emulator runs; what performs the invocation is
//! this workspace's one reading of that program ([`::service_common::aws_s3_cli`] for the
//! single-file transfers and [`::service_common::aws_s3_sync_cli`] for the tree sync) — the
//! same reading every other service that runs a caller-supplied `aws` command line uses, so
//! two of them cannot carry a different file or answer a different status.
//!
//! What this module adds is the environment's own half:
//!
//! * the FILES a local path names, which are the files of the execution environment the child
//!   runs over — its ephemeral storage and its read-only mounts
//!   ([`::service_common::posix_shell_session::ProgramFiles`]) — carried as the BYTES each
//!   file holds, so an object that is no text at all is carried into `/tmp` and back exactly
//!   as it is;
//! * WHO the calls are made by: the session of the function's execution role, the same
//!   credential the handler's own SDK calls are signed with ([`super::aws_s3`]), so Amazon S3
//!   judges a transfer from this program against the policies in force on that role and the
//!   bucket's own policy exactly as it judges any other signed request. A run holding no such
//!   session makes no call and reports
//!   [`::service_common::aws_s3_cli::NO_CREDENTIAL_LOCATED`], which is what the CLI reports
//!   when it can locate no credential;
//! * WHAT the function's own NETWORK carries: a call out of the sandbox is held to the same
//!   control the handler's own SDK calls are held to
//!   ([`::service_common::vpc_endpoint_calls`]), so a call the policies of the VPC endpoints
//!   the traffic travels through do not allow is refused by the service however the role's
//!   policies read, and the CLI reports that refusal exactly as it reports one the service
//!   worded itself.
//!
//! Every call goes over the framework's in-process callback, through this workspace's one
//! construction of that client ([`::service_common::s3_client`]), so the object a command
//! wrote is the object a later `GetObject` of that bucket reads. Nothing here starts a
//! process, opens a socket or touches a host path, and the credential is held by host code: it
//! is never put in the session's variables, in its storage or in anything the child writes.

use ::std::sync::Arc;
use ::std::time::Duration;

use ::service_common::aws_s3_cli::{
    self as cli, Location, ObjectAddress, Requested, CLI_PROGRAM, NO_CREDENTIAL_LOCATED,
    TRANSFER_FAILED, TRANSFER_SUCCEEDED,
};
use ::service_common::aws_s3_sync_cli::{
    self as sync_cli, SyncEnd, SyncEntry, SyncPlan, SyncRequest,
};
use ::service_common::posix_shell_session::{
    command_base_name, EnvironmentPrograms, ProgramFiles, ProgramInvocation, ProgramOutcome,
    ProgramStreams,
};

use super::aws_api::{AwsAccess, CallerIdentity};
use super::python::{Bounds, MountedFiles};

/// How many bytes ONE transfer of this program carries.
///
/// NOT an AWS limit — a single `PutObject` carries five gibibytes — but the bytes are held in
/// this process while the transfer is performed, so it has a ceiling. The ceiling is the
/// child's own: the other end of every transfer is a file of the tree the child process runs
/// over, so what one carries is what that tree holds
/// ([`super::guest_child_process::MAX_CHILD_TREE_BYTES`]) and nothing smaller — an object the
/// environment has room for is carried whole, and one past that could not land in the
/// environment at all and is reported the way the CLI reports a transfer it could not make.
pub const MAX_TRANSFERRED_BYTES: usize = super::guest_child_process::MAX_CHILD_TREE_BYTES;

/// How many entries ONE `sync` compares on each side.
///
/// The same reasoning as [`MAX_TRANSFERRED_BYTES`]: the entries are held in this process while
/// the command is performed, and a tree the environment can hold at all is inside the child's
/// own file ceiling ([`super::guest_child_process::MAX_CHILD_FILES`]).
pub const MAX_SYNC_ENTRIES: usize = super::guest_child_process::MAX_CHILD_FILES;

/// How deep ONE `sync` descends into a local directory.
///
/// The same reasoning again: the descent happens on the thread the child process runs on, so it
/// is held where that thread's own stack is — far above the handful of levels a published tree
/// nests, and far below what the entries one command carries could cost it.
const MAX_SYNC_DEPTH: usize = 64;

/// The wall clock ONE command's calls may spend.
///
/// CHOSEN: the call is in-process, so a command whose call cannot be answered reports that
/// bound rather than being left outstanding for the rest of the invocation. The run's own
/// deadline still holds everything around it.
const CALL_BUDGET: Duration = Duration::from_secs(5);

/// The provider name the credential a call is signed with carries: it names this runtime
/// rather than any AWS credential source, and never travels on the wire. The same name the
/// handler's own Amazon S3 calls are signed under ([`super::aws_s3`]).
const GUEST_CREDENTIAL_SOURCE: &str = "aws-lambda-execution-role";

/// The service token the calls of this program address, which is the namespace a control on the
/// function's network decides them under.
const S3_SERVICE: &str = "s3";

/// The AWS CLI one execution environment's layers provide.
///
/// Built per invocation from the seam the handler's own SDK calls go through, so a transfer
/// this program makes and a call the handler makes itself reach the same service, signed as
/// the same identity and held to the same control on the function's network.
#[derive(Clone)]
pub struct SandboxAwsCli {
    /// How this environment reaches the rest of the emulator: the callback, the runtime, the
    /// Region, the credential and the control on the function's network, all of them the
    /// invocation's own.
    access: AwsAccess,
    /// The FILES of this environment's own mounts, which decide whether a layer ships this
    /// program at the path a child named at all.
    mounts: Arc<MountedFiles>,
    /// What the INVOCATION this program runs inside may spend: the latch a command that walks a
    /// whole tree reads between its entries ([`Self::still_running`]), so a run the host has
    /// already stopped carries nothing further.
    bounds: Arc<Bounds>,
}

/// Prints what this catalog is for and nothing of the credential behind it, so no part of that
/// credential can reach a log through a debug form of this type or of anything holding one.
impl ::std::fmt::Debug for SandboxAwsCli {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("SandboxAwsCli")
            .finish_non_exhaustive()
    }
}

/// The programs a function's own layers provide, or `None` for an environment whose mounts
/// ship no such program at all — which then performs nothing for a child naming one and
/// answers the command search ending with nothing.
#[must_use]
pub(super) fn sandbox_programs(
    access: &AwsAccess,
    mounts: &Arc<MountedFiles>,
    bounds: &Arc<Bounds>,
) -> Option<Box<dyn EnvironmentPrograms>> {
    if !mounts.holds_a_file_named(CLI_PROGRAM) {
        return None;
    }
    Some(Box::new(SandboxAwsCli {
        access: access.clone(),
        mounts: Arc::clone(mounts),
        bounds: Arc::clone(bounds),
    }))
}

impl EnvironmentPrograms for SandboxAwsCli {
    /// The invocation performed for a caller that asks this form: reporting what the command
    /// wrote to standard output alone.
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let invocation = ProgramInvocation {
            name,
            arguments,
            standard_input: None,
            working_directory: "",
            environment: &::std::collections::BTreeMap::new(),
            error_stream_file: None,
        };
        self.run_invocation(&invocation, files)
            .map(|streams| ProgramOutcome {
                status: streams.status,
                output: streams.output,
            })
    }

    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        // A program named by its own path is the same program, as a shell resolving a name on
        // `PATH` finds.
        if command_base_name(invocation.name) != CLI_PROGRAM {
            return None;
        }
        // The TREE this command carries, which is the one command of this group that names two
        // of them.
        if let Some(request) = sync_cli::requested_sync(invocation.arguments) {
            return Some(self.performed_sync(&request, files));
        }
        // ... and the single file every other performed command of the group carries. Every
        // other invocation of this program — another command group, another command of this
        // one, a form it does not take — is one this environment performs nothing of, which the
        // session reports as a command it could not run.
        let requested = cli::requested(invocation.arguments)?;
        let region = cli::requested_region(invocation.arguments)
            .unwrap_or_else(|| self.access.region().to_string());
        Some(self.performed_transfer(
            &requested,
            &region,
            invocation.standard_input,
            files,
        ))
    }

    /// The CLI itself, at the path a LAYER of this function really carries it at: what a caller
    /// asking whether the environment HAS the program named is answered, which is how a child
    /// process naming it is resolved before any call is made.
    ///
    /// A path those mounts hold no entry at is no program of this environment, so a handler
    /// naming one reads the command search ending with nothing rather than a transfer. WHICH
    /// invocations of the program this environment performs is still
    /// [`Self::run_invocation`]'s.
    fn provides(&self, name: &str) -> bool {
        command_base_name(name) == CLI_PROGRAM && self.mounts.holds(name)
    }
}

impl SandboxAwsCli {
    /// Perform one asked-for TRANSFER (`aws s3 cp|mv|rm …`) and answer what the CLI reports for
    /// it: the line it writes for a transfer it made, or the one it writes on standard error
    /// for one it could not make, with the status that gives the command.
    fn performed_transfer(
        &self,
        requested: &Requested,
        region: &str,
        standard_input: Option<&str>,
        files: &mut dyn ProgramFiles,
    ) -> ProgramStreams {
        let word = requested.reported_word();
        let shown = requested.shown();
        match self.transferred(requested, region, standard_input, files) {
            // A download to the command's own standard OUTPUT writes the object's bytes there
            // and nothing else: they are what the stage after it reads.
            Ok(Some(text)) => ProgramStreams {
                status: TRANSFER_SUCCEEDED,
                output: lines(&text),
                errors: Vec::new(),
            },
            Ok(None) => ProgramStreams {
                status: TRANSFER_SUCCEEDED,
                output: vec![format!("{word}: {shown}")],
                errors: Vec::new(),
            },
            Err(detail) => {
                transfer_failed(TRANSFER_FAILED, &format!("{word} failed: {shown} {detail}"))
            }
        }
    }

    /// The transfer itself; `Ok(Some(text))` is one whose destination is the command's own
    /// standard output.
    fn transferred(
        &self,
        requested: &Requested,
        region: &str,
        standard_input: Option<&str>,
        files: &mut dyn ProgramFiles,
    ) -> Result<Option<String>, String> {
        let (from, to, taking_source_away) = match requested {
            Requested::Remove { target } => {
                self.delete(target, region)?;
                return Ok(None);
            }
            Requested::Carry {
                from,
                to,
                taking_source_away,
            } => (from, to, *taking_source_away),
        };
        let streamed = self.copied(from, to, region, standard_input, files)?;
        // `mv` takes the source away once the destination holds it, so a move that could not be
        // completed leaves the file where it was.
        if taking_source_away {
            match from {
                Location::Object(object) => self.delete(object, region)?,
                Location::Local(path) => {
                    files.remove(path);
                }
                // Filtered out by the shared parse: `mv` takes no stream operand.
                Location::Stream => {}
            }
        }
        Ok(streamed)
    }

    /// Carry the file at `from` to `to`, or answer why it was not carried.
    fn copied(
        &self,
        from: &Location,
        to: &Location,
        region: &str,
        standard_input: Option<&str>,
        files: &mut dyn ProgramFiles,
    ) -> Result<Option<String>, String> {
        match (from, to) {
            (Location::Object(source), Location::Object(destination)) => {
                // A copy READS the source and WRITES the destination, so both ends are decided:
                // the read of the source first, then the write.
                self.admits("GetObject", source, region)?;
                self.admits("CopyObject", destination, region)?;
                let client = self.client(region)?;
                self.made(async move { cli::copy_object(&client, source, destination).await })?;
                Ok(None)
            }
            (Location::Local(path), Location::Object(destination)) => {
                let contents = files
                    .read_bytes(path)
                    .ok_or_else(|| format!("The user-provided path {path} does not exist."))?;
                self.put(destination, &contents, region, Some(path))?;
                Ok(None)
            }
            (Location::Object(source), Location::Local(path)) => {
                let contents = self.get(source, region)?;
                if !files.write_bytes(path, &contents) {
                    return Err(format!("The file {path} was not written."));
                }
                Ok(None)
            }
            // An upload FROM the command's own standard input carries what the stage before it
            // wrote. A command given no standard input at all carries nothing, so nothing is
            // written: an empty object would be a write the command never made.
            (Location::Stream, Location::Object(destination)) => {
                let contents = standard_input.ok_or_else(|| {
                    "The command was given no standard input to upload.".to_string()
                })?;
                self.put(destination, contents.as_bytes(), region, None)?;
                Ok(None)
            }
            // A download TO it answers the object's own text, which the caller writes onto that
            // stream — an object that is not text is no stream of a shell's, and is reported as
            // the transfer it could not make.
            (Location::Object(source), Location::Stream) => self
                .get(source, region)
                .and_then(|contents| {
                    String::from_utf8(contents)
                        .map_err(|_| "The object is not text, so nothing was written.".to_string())
                })
                .map(Some),
            // Filtered out by the shared parse: a transfer with no end in the object store is
            // not one this program performs.
            (Location::Local(_) | Location::Stream, Location::Local(_) | Location::Stream) => {
                Err("This command performs no transfer that does not reach Amazon S3.".to_string())
            }
        }
    }

    /// Perform one asked-for SYNC (`aws s3 sync …`) and answer what the CLI reports for it: one
    /// line per file it carried and per object it removed, or the sentence of the first thing
    /// that stopped it on standard error with the status a failed transfer gives the command.
    ///
    /// WHICH files are carried is the shared decision ([`SyncPlan::of`]) over the two sides this
    /// reads: the files the source holds and the objects the destination holds, each with its
    /// own size. Nothing is carried for a file the other side already holds at the same size,
    /// which is what makes a second run of the same command carry nothing.
    fn performed_sync(&self, request: &SyncRequest, files: &mut dyn ProgramFiles) -> ProgramStreams {
        let region = request
            .region
            .clone()
            .unwrap_or_else(|| self.access.region().to_string());
        match self.synchronised(request, &region, files) {
            Ok(written) => ProgramStreams {
                status: TRANSFER_SUCCEEDED,
                output: written,
                errors: Vec::new(),
            },
            Err(detail) => transfer_failed(
                TRANSFER_FAILED,
                &format!("sync failed: {} {detail}", request.shown()),
            ),
        }
    }

    /// The sync itself: the two sides read, the plan made, and each file of it carried.
    ///
    /// The run's own latch is read between the entries ([`Self::still_running`]): a plan over a
    /// whole tree is many calls, so a run the host has stopped — its deadline spent, its memory
    /// ceiling breached — carries nothing further and reports that instead.
    fn synchronised(
        &self,
        request: &SyncRequest,
        region: &str,
        files: &mut dyn ProgramFiles,
    ) -> Result<Vec<String>, String> {
        self.still_running()?;
        let source = self.entries_of(&request.from, region, files)?;
        let destination = self.entries_of(&request.to, region, files)?;
        let plan = SyncPlan::of(request, &source, &destination);
        let mut written: Vec<String> = Vec::new();
        for relative in &plan.carried {
            self.still_running()?;
            written.push(self.carried(request, relative, region, files)?);
        }
        for relative in &plan.removed {
            self.still_running()?;
            written.push(self.removed(request, relative, region, files)?);
        }
        Ok(written)
    }

    /// Whether the invocation this program runs inside is still running at all, and what the
    /// host stopped it for otherwise — the latch the run's own bounds hold, which no guest code
    /// can reach.
    ///
    /// Read between the entries of a command that carries a whole tree, so the work a single
    /// command line asks for cannot outlast the run that asked for it.
    fn still_running(&self) -> Result<(), String> {
        match self.bounds.stopped() {
            Some(stop) => Err(stop.reason().to_string()),
            None => Ok(()),
        }
    }

    /// Carry ONE file of the plan, and the line the CLI writes for it.
    fn carried(
        &self,
        request: &SyncRequest,
        relative: &str,
        region: &str,
        files: &mut dyn ProgramFiles,
    ) -> Result<String, String> {
        match (&request.from, &request.to) {
            (SyncEnd::Local(_), SyncEnd::Prefix { .. }) => {
                let path = request
                    .from
                    .path_at(relative)
                    .ok_or_else(|| unaddressed("source", relative))?;
                let target = request
                    .to
                    .object_at(relative)
                    .ok_or_else(|| unaddressed("destination", relative))?;
                let contents = files
                    .read_bytes(&path)
                    .ok_or_else(|| format!("The user-provided path {path} does not exist."))?;
                self.put(&target, &contents, region, Some(&path))?;
                Ok(format!("upload: {path} to {}", cli::object_shown(&target)))
            }
            (SyncEnd::Prefix { .. }, SyncEnd::Local(_)) => {
                let source = request
                    .from
                    .object_at(relative)
                    .ok_or_else(|| unaddressed("source", relative))?;
                let path = request
                    .to
                    .path_at(relative)
                    .ok_or_else(|| unaddressed("destination", relative))?;
                let contents = self.get(&source, region)?;
                // The directories above the file are the ones the download has to create, which
                // is what the CLI does for a key carrying separators.
                if let Some(parent) = ::service_common::posix_shell_volume::parent_path(&path) {
                    files.make_directories(&parent);
                }
                if !files.write_bytes(&path, &contents) {
                    return Err(format!("The file {path} was not written."));
                }
                Ok(format!("download: {} to {path}", cli::object_shown(&source)))
            }
            (SyncEnd::Prefix { .. }, SyncEnd::Prefix { .. }) => {
                let source = request
                    .from
                    .object_at(relative)
                    .ok_or_else(|| unaddressed("source", relative))?;
                let target = request
                    .to
                    .object_at(relative)
                    .ok_or_else(|| unaddressed("destination", relative))?;
                self.admits("GetObject", &source, region)?;
                self.admits("CopyObject", &target, region)?;
                let client = self.client(region)?;
                let copying = (source.clone(), target.clone());
                self.made(async move { cli::copy_object(&client, &copying.0, &copying.1).await })?;
                Ok(format!(
                    "copy: {} to {}",
                    cli::object_shown(&source),
                    cli::object_shown(&target)
                ))
            }
            // Filtered out by the shared parse: a sync with no end in the object store is not
            // one this program performs.
            (SyncEnd::Local(_), SyncEnd::Local(_)) => {
                Err("This command performs no sync that does not reach Amazon S3.".to_string())
            }
        }
    }

    /// Take ONE extra of the plan away, and the line the CLI writes for it.
    fn removed(
        &self,
        request: &SyncRequest,
        relative: &str,
        region: &str,
        files: &mut dyn ProgramFiles,
    ) -> Result<String, String> {
        match &request.to {
            SyncEnd::Prefix { .. } => {
                let target = request
                    .to
                    .object_at(relative)
                    .ok_or_else(|| unaddressed("destination", relative))?;
                self.delete(&target, region)?;
                Ok(format!("delete: {}", cli::object_shown(&target)))
            }
            SyncEnd::Local(_) => {
                let path = request
                    .to
                    .path_at(relative)
                    .ok_or_else(|| unaddressed("destination", relative))?;
                files.remove(&path);
                Ok(format!("delete: {path}"))
            }
        }
    }

    /// The entries ONE side of a sync holds: the objects under a prefix, read through the
    /// store's own listing, or the files under a local directory, walked over the tree the
    /// child runs on.
    fn entries_of(
        &self,
        end: &SyncEnd,
        region: &str,
        files: &dyn ProgramFiles,
    ) -> Result<Vec<SyncEntry>, String> {
        match end {
            SyncEnd::Prefix { bucket, prefix } => {
                self.admits_call(
                    "ListObjectsV2",
                    region,
                    &::serde_json::json!({ "Bucket": bucket, "Prefix": prefix }).to_string(),
                )?;
                let client = self.client(region)?;
                let (bucket, prefix) = (bucket.clone(), prefix.clone());
                self.made(async move {
                    sync_cli::listed_entries(&client, &bucket, &prefix, MAX_SYNC_ENTRIES).await
                })
            }
            SyncEnd::Local(directory) => {
                let mut held: Vec<SyncEntry> = Vec::new();
                walked(files, directory, "", &mut held, 0)?;
                held.sort_by(|left, right| left.relative.cmp(&right.relative));
                Ok(held)
            }
        }
    }

    /// The object's own bytes, bounded by [`MAX_TRANSFERRED_BYTES`].
    fn get(&self, address: &ObjectAddress, region: &str) -> Result<Vec<u8>, String> {
        self.admits("GetObject", address, region)?;
        let client = self.client(region)?;
        let address = address.clone();
        self.made(async move {
            cli::get_object_bytes(&client, &address, MAX_TRANSFERRED_BYTES).await
        })
    }

    /// Write `contents` as the object at `address`, up to the same bound.
    ///
    /// `carrying` is the name of the FILE those bytes came from, which is what the object's
    /// media type is guessed from ([`::service_common::aws_s3_cli::put_object_write`]); `None`
    /// for an upload from the command's own standard input, which names no file.
    fn put(
        &self,
        address: &ObjectAddress,
        contents: &[u8],
        region: &str,
        carrying: Option<&str>,
    ) -> Result<(), String> {
        self.admits("PutObject", address, region)?;
        let client = self.client(region)?;
        let address = address.clone();
        let contents = contents.to_vec();
        let carrying = carrying.map(str::to_string);
        self.made(async move {
            cli::put_object_write(
                &client,
                &address,
                &contents,
                MAX_TRANSFERRED_BYTES,
                carrying.as_deref(),
            )
            .await
        })
    }

    /// Delete the object at `address`.
    fn delete(&self, address: &ObjectAddress, region: &str) -> Result<(), String> {
        self.admits("DeleteObject", address, region)?;
        let client = self.client(region)?;
        let address = address.clone();
        self.made(async move { cli::delete_object(&client, &address).await })
    }

    /// DRIVE one call of this program and answer what it came to, inside [`CALL_BUDGET`].
    ///
    /// The ONE place a call of this program is driven: on the async runtime, by blocking the
    /// thread the child process runs on — which is never a worker of that runtime.
    fn made<T, F>(&self, call: F) -> Result<T, String>
    where
        F: ::std::future::Future<Output = Result<T, String>>,
    {
        self.access.runtime().block_on(async move {
            match ::tokio::time::timeout(CALL_BUDGET, call).await {
                Ok(answered) => answered,
                Err(_elapsed) => Err(format!(
                    "The command was stopped because its calls ran past the {CALL_BUDGET:?} this \
                     emulator gives them."
                )),
            }
        })
    }

    /// Whether the function's own network carries a call of `operation` on `address` at all —
    /// and the sentence the CLI reports where it does not, which is the refusal's own code and
    /// message in the words the CLI reports a service's refusal in
    /// ([`::service_common::aws_s3_cli::service_answered`]).
    fn admits(
        &self,
        operation: &str,
        address: &ObjectAddress,
        region: &str,
    ) -> Result<(), String> {
        // What the request SAYS, as the decision reads a request: the members that name the
        // resource it addresses.
        let body =
            ::serde_json::json!({ "Bucket": address.bucket, "Key": address.key }).to_string();
        self.admits_call(operation, region, &body)
    }

    /// The SAME question for a call that addresses a bucket rather than one object.
    fn admits_call(&self, operation: &str, region: &str, body: &str) -> Result<(), String> {
        let Some(egress) = self.access.egress() else {
            return Ok(());
        };
        let Some(refused) = egress.refusal(S3_SERVICE, operation, region, body) else {
            return Ok(());
        };
        Err(cli::service_answered(
            operation,
            &refused.code,
            &refused.message,
        ))
    }

    /// The Amazon S3 client this command's calls are made with, addressed to `region`: the
    /// in-process transport, signed as the session of the function's execution role.
    ///
    /// `Err` where the invocation holds no such session: the CLI makes no call it has no
    /// credential for and reports [`NO_CREDENTIAL_LOCATED`], which is the failure of the call.
    fn client(&self, region: &str) -> Result<::aws_sdk_s3::Client, String> {
        let identity: &CallerIdentity = self
            .access
            .identity()
            .ok_or_else(|| NO_CREDENTIAL_LOCATED.to_string())?;
        Ok(::service_common::s3_client::s3_client_signed_as(
            self.access.callback(),
            region,
            ::aws_sdk_s3::config::Credentials::new(
                identity.access_key_id.clone(),
                identity.secret_access_key.clone(),
                Some(identity.session_token.clone()),
                None,
                GUEST_CREDENTIAL_SOURCE,
            ),
        ))
    }
}

/// The files under `directory` of the tree the child runs over, each with the path it has under
/// `relative` and the bytes it holds — the local side of a sync, walked the way the CLI walks a
/// directory it was pointed at.
///
/// A path the tree holds no entry under contributes nothing, which is what an empty or absent
/// source directory is. The walk is bounded twice, both bounds this host's: by
/// [`MAX_SYNC_ENTRIES`], so a tree past that is reported as the command's own failure rather
/// than held in this process, and by [`MAX_SYNC_DEPTH`], so the descent cannot outrun this
/// thread's stack whatever the tree holds.
fn walked(
    files: &dyn ProgramFiles,
    directory: &str,
    relative: &str,
    held: &mut Vec<SyncEntry>,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_SYNC_DEPTH {
        return Err(format!(
            "The directory nests deeper than the {MAX_SYNC_DEPTH} levels one command walks."
        ));
    }
    for name in files.entries_in(directory) {
        let path = match directory.is_empty() {
            true => name.clone(),
            false => format!("{directory}/{name}"),
        };
        let under = match relative.is_empty() {
            true => name.clone(),
            false => format!("{relative}/{name}"),
        };
        if let Some(contents) = files.read_bytes(&path) {
            if held.len() >= MAX_SYNC_ENTRIES {
                return Err(format!(
                    "The directory holds more than the {MAX_SYNC_ENTRIES} entries one command \
                     carries."
                ));
            }
            held.push(SyncEntry {
                relative: under,
                size: contents.len(),
            });
            continue;
        }
        walked(files, &path, &under, held, depth.saturating_add(1))?;
    }
    Ok(())
}

/// What this command reports for an entry one of its two ends ADDRESSES NOTHING for: a relative
/// path that is no path under the side it came from
/// ([`::service_common::aws_s3_sync_cli::contained`]), which is what an object key carrying a
/// walking segment or a leading separator is. Nothing is carried for it.
fn unaddressed(end: &str, relative: &str) -> String {
    format!("The {end} addresses no entry under it for {relative}.")
}

/// What a TRANSFER command reports for a transfer it did not make: its own sentence as it wrote
/// it, with no diagnostic prefix of the CLI's in front of it — the high-level commands report a
/// transfer that was not made themselves
/// ([`::service_common::aws_cli_options::diagnosed`] states which diagnostics are the CLI's
/// own) — and nothing on standard output, since no output is written for work nothing
/// performed.
fn transfer_failed(status: i32, detail: &str) -> ProgramStreams {
    ProgramStreams {
        status,
        output: Vec::new(),
        errors: lines(detail),
    }
}

/// `written` as the LINES the session takes it in, with nothing reported for an empty answer.
fn lines(written: &str) -> Vec<String> {
    written
        .trim_end_matches('\n')
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}
