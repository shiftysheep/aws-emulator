// SPDX-License-Identifier: CC0-1.0

//! The AWS AGENTS one instance's guest can hold, and the programs the documented procedure
//! that installs one invokes.
//!
//! # Why a guest needs them
//!
//! An agent is a unit of the machine rather than a server on a port: the CodeDeploy agent
//! "must be installed and running on each instance" before that instance can take a
//! deployment, and the way a client proves it is there is to ask the machine's init system —
//! `systemctl is-active codedeploy-agent` run through Systems Manager Run Command. A guest
//! whose own program installed and started that unit therefore has to report it ACTIVE, and
//! one that never installed it has to report what the init system reports for a unit it does
//! not have. Nothing else in this crate could answer that: the services a guest was already
//! modelled with are the servers that LISTEN ([`super::guest_services`]), and an agent listens
//! on nothing.
//!
//! # What is real here
//!
//! The catalog below is what this guest can hold: the AWS agents an instance installs, and
//! the packages the agents' own installation procedure names. Installing one records it on the
//! machine ([`super::guest_services::GuestRuntime::installed`]) and puts the files that package
//! ships on its storage ([`GuestAgent::shipped`]) and nothing else; the unit is
//! RUNNING only once something started it — the init system's control program, or the agent's
//! own installer. A unit this machine never installed is not active, and `systemctl` answers
//! for it the way it answers for a unit file it does not have.
//!
//! The documented procedure for the CodeDeploy agent is "download the agent's installer from
//! the Amazon S3 bucket for your Region, make it executable and run it" (the CodeDeploy user
//! guide's Amazon Linux and RHEL instructions), so this module also holds the three programs
//! that procedure invokes:
//!
//! * the DOWNLOADER ([`downloaded`]) — the agent's installer is an object of a public bucket
//!   AWS publishes it in ([`INSTALLER_BUCKET_PREFIX`]), which this emulator holds the identity
//!   of ([`AGENT_INSTALLER_FILE`]); an address of any other host is one this guest cannot
//!   reach, and the downloader reports that rather than inventing a document for it. Its
//!   command line is read by the ONE reading of this guest's two HTTP clients this workspace
//!   has ([`::service_common::instance_metadata_service::Invocation::read_for`]), so a fetch of
//!   the installer states what it saves exactly as any other fetch of the same client does.
//!   Nothing here opens a socket or resolves a name.
//! * the FILE-MODE program ([`mode_changed`]) — this machine's tree keys a file by its path
//!   and holds no mode for it ([`::service_common::posix_shell_volume`]), so changing a mode
//!   changes nothing it holds; what the command reports is still the difference between a path
//!   the machine has and one it does not.
//! * the INSTALLER itself ([`installer_outcome`]) — a command naming a path whose contents are
//!   that artifact installs the agent and starts its unit, which is what running the installer
//!   does.
//!
//! Nothing is started, installed or reported for an agent nothing installed, and nothing here
//! starts a process or reaches a host path.

use ::service_common::instance_metadata_service::{HttpClient, Invocation};
use ::service_common::posix_shell_session::{ProgramFiles, ProgramOutcome, ProgramStreams};

/// One agent a guest of this emulator can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuestAgent {
    /// The name a package manager installs it under, which is also the name of the
    /// init-system unit it ships.
    pub name: &'static str,
    /// Whether this entry is an agent with a UNIT of its own, as against a package the
    /// agents' own installation procedure names (its runtime, its downloader) which ships no
    /// unit: `systemctl` answers about the first and knows nothing of the second.
    pub unit: bool,
    /// The files installing it leaves on the machine's storage, as `(path, contents)` — the
    /// programs the package ships, which the documented procedure then invokes by path. Empty
    /// for a package whose installation this emulator records and nothing else.
    pub shipped: &'static [(&'static str, &'static str)],
    /// The DIRECTORIES installing it leaves there: the layout the package has, so a script
    /// that writes a file of that package's own under one of them writes into a directory the
    /// machine HAS.
    pub directories: &'static [&'static str],
}

/// The packages a guest of this emulator can install.
///
/// The AWS agents an instance holds as units of its own — the CodeDeploy agent, whose unit is
/// `codedeploy-agent`, the Systems Manager agent, whose unit is `amazon-ssm-agent`, and the
/// CloudWatch agent, whose unit is `amazon-cloudwatch-agent` and which ships the control
/// program that configures and starts it ([`super::guest_cloudwatch_agent`]) — and beside them
/// the packages the agents' documented installation procedure installs first: `ruby`, the
/// runtime the CodeDeploy agent is written for, and `wget`, the downloader that fetches its
/// installer ("install ruby and wget", the CodeDeploy user guide's Amazon Linux instructions).
/// Beside those, the FILE-SYSTEM utilities ([`FILE_SYSTEM_UTILITIES`]) and the NFS CLIENT
/// ([`NFS_CLIENT_PACKAGE`], under both of the names the two distribution families carry it
/// as), which the documented procedure for mounting a managed file system installs before it
/// mounts one — and the I/O BENCHMARK
/// ([`super::guest_disk_benchmark::BENCHMARK_PACKAGE`]), which the documented procedure for
/// measuring what an attached Amazon EBS volume delivers installs before it measures one. A
/// name that is not one of these is a package this guest has nothing for.
pub const GUEST_AGENT_PACKAGES: &[GuestAgent] = &[
    GuestAgent {
        name: "codedeploy-agent",
        unit: true,
        shipped: &[],
        directories: &[],
    },
    GuestAgent {
        name: "amazon-ssm-agent",
        unit: true,
        shipped: &[],
        directories: &[],
    },
    GuestAgent {
        name: super::guest_cloudwatch_agent::AGENT_PACKAGE,
        unit: true,
        shipped: super::guest_cloudwatch_agent::AGENT_SHIPPED_FILES,
        directories: super::guest_cloudwatch_agent::AGENT_DIRECTORIES,
    },
    GuestAgent {
        name: "ruby",
        unit: false,
        shipped: &[],
        directories: &[],
    },
    GuestAgent {
        name: "wget",
        unit: false,
        shipped: &[],
        directories: &[],
    },
    GuestAgent {
        name: FILE_SYSTEM_UTILITIES,
        unit: false,
        shipped: &[],
        directories: &[],
    },
    GuestAgent {
        name: NFS_CLIENT_PACKAGE,
        unit: false,
        shipped: NFS_CLIENT_SHIPPED_FILES,
        directories: &[],
    },
    GuestAgent {
        name: NFS_CLIENT_PACKAGE_DEBIAN,
        unit: false,
        shipped: NFS_CLIENT_SHIPPED_FILES,
        directories: &[],
    },
    GuestAgent {
        name: super::guest_disk_benchmark::BENCHMARK_PACKAGE,
        unit: false,
        shipped: &[],
        directories: &[],
    },
];

/// The package that ships the MOUNT HELPERS for the managed file systems of this account —
/// the `/sbin/mount.<type>` programs the kernel's `mount` calls for them — which the
/// documented procedure for mounting one installs first (`dnf install -y amazon-efs-utils`).
///
/// It ships no unit and no file this emulator holds the contents of: what a mount of such a
/// file system DOES is performed by the client programs the service that owns the file system
/// supplies to this guest, so what installing the package leaves on the machine is the record
/// that it is installed.
pub const FILE_SYSTEM_UTILITIES: &str = "amazon-efs-utils";

/// The package that ships the NFS CLIENT of the machine — the mount helpers the kernel's
/// `mount` calls for an NFS filesystem — which the documented procedure for mounting a network
/// filesystem installs before it mounts one: "sudo dnf -y install nfs-utils" (Amazon EFS User
/// Guide, "Installing the NFS client"), under the name the RPM family's distributions carry it
/// as.
pub const NFS_CLIENT_PACKAGE: &str = "nfs-utils";

/// The same package under the name the Debian family's distributions carry it as
/// (`nfs-common`), which is what that family's documented procedure installs.
pub const NFS_CLIENT_PACKAGE_DEBIAN: &str = "nfs-common";

/// The mount HELPERS that package ships on the machine's storage: `mount.nfs`, `mount.nfs4`
/// and the two unmount helpers beside them, at both of the path spellings a machine of the
/// Amazon Linux family holds them under — the distribution's `/sbin` is its `/usr/sbin`, so a
/// documented check written against either path finds the program.
///
/// Each one is the ARTIFACT's identity rather than its program text, the way every other
/// package of this guest ships its programs ([`GuestAgent::shipped`]): what a mount of a
/// network filesystem DOES is performed by the client programs the service that owns the
/// filesystem supplies to this guest, so what installing the package leaves on the machine is
/// the helper's own file — which is what the documented procedure's own `test -e
/// /sbin/mount.nfs4` asks about.
pub const NFS_CLIENT_SHIPPED_FILES: &[(&str, &str)] = &[
    ("/sbin/mount.nfs", "# mount.nfs (nfs-utils)\n"),
    ("/sbin/mount.nfs4", "# mount.nfs4 (nfs-utils)\n"),
    ("/sbin/umount.nfs", "# umount.nfs (nfs-utils)\n"),
    ("/sbin/umount.nfs4", "# umount.nfs4 (nfs-utils)\n"),
    ("/usr/sbin/mount.nfs", "# mount.nfs (nfs-utils)\n"),
    ("/usr/sbin/mount.nfs4", "# mount.nfs4 (nfs-utils)\n"),
    ("/usr/sbin/umount.nfs", "# umount.nfs (nfs-utils)\n"),
    ("/usr/sbin/umount.nfs4", "# umount.nfs4 (nfs-utils)\n"),
];

/// The agent of the CodeDeploy family, whose unit the gate in front of every EC2 deployment
/// asks about.
pub const CODEDEPLOY_AGENT: &str = "codedeploy-agent";

/// The package `name` names, where this guest has one of that name.
///
/// The name is trimmed and an init-system unit's own suffix taken off it, so `codedeploy-agent`
/// and `codedeploy-agent.service` name the same package — the same reading
/// [`::service_common::static_web_servers::package_named`] takes of a web server's name.
#[must_use]
pub fn agent_named(name: &str) -> Option<&'static GuestAgent> {
    let named = name
        .trim()
        .trim_end_matches(::service_common::static_web_servers::UNIT_SUFFIX);
    GUEST_AGENT_PACKAGES
        .iter()
        .find(|package| package.name == named)
}

/// The agent UNIT `name` names, where this guest has one: a package that ships no unit is not
/// one the init system knows about.
#[must_use]
pub fn agent_unit_named(name: &str) -> Option<&'static GuestAgent> {
    agent_named(name).filter(|package| package.unit)
}

/// The name of the bucket family AWS publishes the CodeDeploy agent's installer in:
/// "aws-codedeploy-*region-identifier*" (the CodeDeploy user guide's resource-kit bucket
/// names), reached as `s3://aws-codedeploy-<region>/latest/install` or over that bucket's
/// HTTPS address.
pub const INSTALLER_BUCKET_PREFIX: &str = "aws-codedeploy-";

/// The key that bucket publishes the current installer at: "latest/install".
pub const INSTALLER_KEY: &str = "latest/install";

/// The ARTIFACT that address serves, as this emulator holds it: the identity of the CodeDeploy
/// agent's installer, which is what a machine that downloaded it holds at the path it saved it
/// to. Running a file holding this is running the installer ([`installer_outcome`]).
///
/// It is the artifact's identity rather than its program text: this emulator performs what the
/// installer DOES ([`installer_outcome`]) instead of interpreting a copy of its source.
pub const AGENT_INSTALLER_FILE: &str =
    "#!/usr/bin/env ruby\n# AWS CodeDeploy agent installer (aws-codedeploy-<region>/latest/install)\n";

/// The directory a path a program named WITHOUT one is under: whichever directory the session
/// that ran the command is in, which the session itself resolves such a path against
/// ([`::service_common::posix_shell_session`]) — so a program that changed directory and then
/// saved a file names the same file back by the name alone.
///
/// `named` as that program wrote it, with `./name` and `name` folded into one as a program
/// means them, and `None` for a word that names no path at all.
#[must_use]
pub fn machine_path(named: &str) -> Option<String> {
    let trimmed = named.trim();
    let folded = trimmed.strip_prefix("./").unwrap_or(trimmed);
    (!folded.is_empty()).then(|| folded.to_string())
}

/// The name a downloaded object is saved under where the command named no destination: the
/// last segment of the address, which is what both downloaders write.
#[must_use]
fn saved_as(address: &str) -> Option<String> {
    let path = address.split(['?', '#']).next().unwrap_or(address);
    let name = path.trim_end_matches('/').rsplit('/').next()?;
    (!name.is_empty() && !name.contains(':')).then(|| name.to_string())
}

/// Whether `address` names the CodeDeploy agent's installer in the bucket AWS publishes it in:
/// an `s3://` address of such a bucket, or the HTTPS address of one, whose key is the
/// installer's ([`INSTALLER_KEY`]).
#[must_use]
pub fn is_agent_installer_address(address: &str) -> bool {
    let address = address.split(['?', '#']).next().unwrap_or(address);
    let (host, path) = match address.split_once("://") {
        Some((_, rest)) => match rest.split_once('/') {
            Some((host, path)) => (host, path),
            None => (rest, ""),
        },
        None => return false,
    };
    let names_bucket = host.contains(INSTALLER_BUCKET_PREFIX)
        || path
            .split('/')
            .next()
            .is_some_and(|first| first.starts_with(INSTALLER_BUCKET_PREFIX));
    names_bucket && path.trim_end_matches('/').ends_with(INSTALLER_KEY)
}

/// The status the downloader exits with when the transfer was made.
const DOWNLOAD_SUCCEEDED: i32 = 0;

/// The name of the downloader the CodeDeploy agent's documented installation procedure uses.
pub const DOWNLOAD_PROGRAM: &str = ::service_common::instance_metadata_service::DOWNLOADER_CLIENT;

/// The name of the transfer program a guest of this platform ships, which the same procedure
/// is also written with.
pub const TRANSFER_PROGRAM: &str = ::service_common::instance_metadata_service::TRANSFER_CLIENT;

/// The name of the program that changes a file's mode.
pub const MODE_PROGRAM: &str = "chmod";

/// What a downloader answers for `arguments`, or `None` for an invocation it performs nothing
/// of — which the session reports as a command it could not run.
///
/// The command line is read by the ONE reading of these two clients this workspace has
/// ([`::service_common::instance_metadata_service::Invocation::read_for`]), the same reading
/// every other request a guest makes with them is read by
/// ([`super::guest_http_client::fetched`]) — so an invocation states the same thing here as it
/// does there, however it is written: an option's value joined to it or in the word after it,
/// and the single-letter options GROUPED behind one `-` with the one that carries a value last
/// (`curl -fsSo PATH`), which is the spelling the Utility Syntax Guidelines state and both
/// clients take.
///
/// `program` is the client the command named, which decides the status an address this guest
/// cannot reach answers with and whether `-O` carries a path or asks for the address's own
/// name. A fetch of the agent's installer writes that artifact at the path the invocation saves
/// to; every other address is one nothing of this guest can reach, which is a failure of the
/// transfer rather than a document.
#[must_use]
pub fn downloaded(
    program: &str,
    arguments: &[String],
    files: &mut dyn ProgramFiles,
) -> Option<ProgramOutcome> {
    let client = HttpClient::invoked(program)?;
    // The reading above refuses an invocation naming no address at all, so every invocation
    // past it names one.
    let invocation = Invocation::read_for(client, arguments)?;
    let unreachable = || {
        Some(ProgramOutcome {
            status: client.could_not_resolve(),
            output: Vec::new(),
        })
    };
    if !is_agent_installer_address(&invocation.url) {
        return unreachable();
    }
    // Where the invocation asked for what it fetched: the path it named, the address's own last
    // segment, or — for an invocation that asked for neither, which `curl` answers on its own
    // output — nowhere, which is where the document itself is written instead.
    let named = match invocation.output.as_deref() {
        Some(super::guest_http_client::STANDARD_OUTPUT) => None,
        Some(named) => Some(named.to_string()),
        None if invocation.remote_name => Some(saved_as(&invocation.url)?),
        None => None,
    };
    let destination = match named {
        // A destination the machine's tree names no path for is a form this program performs
        // nothing of rather than a transfer it reports: the client opens that file before it
        // fetches anything, and names no document it could not open one for.
        Some(named) => Some(machine_path(&named)?),
        None => None,
    };
    let Some(destination) = destination else {
        return Some(ProgramOutcome {
            status: DOWNLOAD_SUCCEEDED,
            output: AGENT_INSTALLER_FILE
                .lines()
                .map(str::to_string)
                .collect(),
        });
    };
    if !files.write(&destination, AGENT_INSTALLER_FILE) {
        // A path the machine's tree would not take the document at is what that client reports
        // as a write of its own it could not make.
        return Some(ProgramOutcome {
            status: client.write_error(),
            output: Vec::new(),
        });
    }
    Some(ProgramOutcome {
        status: DOWNLOAD_SUCCEEDED,
        output: Vec::new(),
    })
}

/// What the file-mode program answers for `arguments`: the machine's tree holds no mode, so a
/// path it HAS is a change that leaves nothing behind, and a path it does not is the command's
/// own failure — reported in the wording that program reports one in, on standard ERROR, where
/// what a program reports it could not do goes.
///
/// `None` for an invocation naming no path at all, which is a form this program performs
/// nothing of.
#[must_use]
pub fn mode_changed(
    arguments: &[String],
    files: &mut dyn ProgramFiles,
) -> Option<ProgramStreams> {
    let mut named = arguments.iter().filter(|word| !word.starts_with('-'));
    // The first operand is the mode and the rest are the paths it applies to.
    let _mode = named.next()?;
    let paths: Vec<&String> = named.collect();
    if paths.is_empty() {
        return None;
    }
    let mut errors: Vec<String> = Vec::new();
    let mut status = 0;
    for path in paths {
        let held = machine_path(path);
        let held = held.as_deref().unwrap_or_default();
        if !files.holds(held) {
            errors.push(format!(
                "chmod: cannot access '{path}': No such file or directory"
            ));
            status = 1;
        }
    }
    Some(ProgramStreams {
        status,
        output: Vec::new(),
        errors,
    })
}

/// What running the file `path` names answers, where that file is the agent's installer and
/// `install` is what installing it does — and `None` for every other file, which is not a
/// program this guest has.
///
/// Running the installer is what INSTALLS the agent: "run the installer", after which the
/// agent's unit is on the machine and running, which is why `install` both records the package
/// and starts its unit.
#[must_use]
pub fn installer_outcome(
    path: &str,
    files: &dyn ProgramFiles,
    install: impl FnOnce(&'static GuestAgent),
) -> Option<ProgramOutcome> {
    let named = machine_path(path)?;
    if files.read(&named).as_deref() != Some(AGENT_INSTALLER_FILE) {
        return None;
    }
    install(agent_unit_named(CODEDEPLOY_AGENT)?);
    Some(ProgramOutcome {
        status: 0,
        output: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree of its own for a case, so the programs above can be asked what they write.
    #[derive(Debug, Default)]
    struct Tree(::std::collections::BTreeMap<String, String>);

    impl ProgramFiles for Tree {
        fn read(&self, path: &str) -> Option<String> {
            self.0.get(path).cloned()
        }

        fn write(&mut self, path: &str, contents: &str) -> bool {
            self.0.insert(path.to_string(), contents.to_string());
            true
        }

        fn remove(&mut self, path: &str) -> bool {
            self.0.remove(path).is_some()
        }
    }

    /// A tree that takes NO write, so the programs above can be asked what they answer for a
    /// destination the machine's storage will not hold the document at.
    #[derive(Debug, Default)]
    struct FullTree;

    impl ProgramFiles for FullTree {
        fn read(&self, _path: &str) -> Option<String> {
            None
        }

        fn write(&mut self, _path: &str, _contents: &str) -> bool {
            false
        }

        fn remove(&mut self, _path: &str) -> bool {
            false
        }
    }

    /// RULE: the agent's installer is the object its own bucket publishes, and no other
    /// address names it.
    #[test]
    fn the_installer_address_is_the_agents_own_bucket() {
        // (the address, whether it names the installer)
        let rows: &[(&str, bool)] = &[
            (
                "https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install",
                true,
            ),
            (
                "https://aws-codedeploy-eu-central-1.s3.amazonaws.com/latest/install",
                true,
            ),
            ("s3://aws-codedeploy-us-east-1/latest/install", true),
            // The same bucket, but an object that is not the installer.
            (
                "https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/releases/codedeploy-agent.noarch.rpm",
                false,
            ),
            // Another host altogether, which this guest reaches nothing at.
            ("https://example.invalid/latest/install", false),
            ("not-an-address", false),
            ("", false),
        ];
        for (address, expected) in rows {
            let named = is_agent_installer_address(address);
            assert!(
                named == *expected,
                "case {address:?}: expected {expected}, got {named}"
            );
        }
    }

    /// RULE: a downloader fetching the installer saves that artifact where the invocation
    /// saves it — whichever spelling the invocation states that in, the single-letter options
    /// grouped behind one `-` with the one carrying the destination last included — and an
    /// address this guest cannot reach writes nothing and fails.
    #[test]
    fn a_download_writes_the_artifact_it_fetched() {
        let installer = "https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install";
        /// One row: the program the case invokes, the words it invokes it with, the path the
        /// fetched artifact is written at, whether the document itself is on the program's own
        /// output, and the status the program exits with.
        struct Fetch {
            case: &'static str,
            program: &'static str,
            words: &'static [&'static str],
            written: Option<&'static str>,
            on_output: bool,
            status: i32,
        }
        let rows: &[Fetch] = &[
            Fetch {
                case: "wget naming the address alone",
                program: DOWNLOAD_PROGRAM,
                words: &["https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install"],
                written: Some("install"),
                on_output: false,
                status: 0,
            },
            Fetch {
                case: "wget saving it elsewhere",
                program: DOWNLOAD_PROGRAM,
                words: &[
                    "-O",
                    "/tmp/agent-install",
                    "https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install",
                ],
                written: Some("/tmp/agent-install"),
                on_output: false,
                status: 0,
            },
            Fetch {
                case: "wget with its destination grouped behind its quiet flag",
                program: DOWNLOAD_PROGRAM,
                words: &[
                    "-qO",
                    "/tmp/agent-install",
                    "https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install",
                ],
                written: Some("/tmp/agent-install"),
                on_output: false,
                status: 0,
            },
            Fetch {
                case: "wget asked for the document on its own output",
                program: DOWNLOAD_PROGRAM,
                words: &[
                    "-qO-",
                    "https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install",
                ],
                written: None,
                on_output: true,
                status: 0,
            },
            Fetch {
                case: "curl under the address's own name",
                program: TRANSFER_PROGRAM,
                words: &[
                    "-O",
                    "https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install",
                ],
                written: Some("install"),
                on_output: false,
                status: 0,
            },
            Fetch {
                case: "curl saving it elsewhere",
                program: TRANSFER_PROGRAM,
                words: &[
                    "-o",
                    "/tmp/install",
                    "https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install",
                ],
                written: Some("/tmp/install"),
                on_output: false,
                status: 0,
            },
            Fetch {
                case: "curl with its destination grouped behind three other flags",
                program: TRANSFER_PROGRAM,
                words: &[
                    "-fsSo",
                    "/tmp/cd-install",
                    "https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install",
                ],
                written: Some("/tmp/cd-install"),
                on_output: false,
                status: 0,
            },
            Fetch {
                case: "curl with its destination joined to the grouped option",
                program: TRANSFER_PROGRAM,
                words: &[
                    "-sLo/tmp/cd-install",
                    "https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install",
                ],
                written: Some("/tmp/cd-install"),
                on_output: false,
                status: 0,
            },
            Fetch {
                case: "curl naming its destination by the long option",
                program: TRANSFER_PROGRAM,
                words: &[
                    "--output=/tmp/cd-install",
                    "https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install",
                ],
                written: Some("/tmp/cd-install"),
                on_output: false,
                status: 0,
            },
            Fetch {
                case: "curl naming the address alone, which writes the document itself",
                program: TRANSFER_PROGRAM,
                words: &["https://aws-codedeploy-us-west-2.s3.us-west-2.amazonaws.com/latest/install"],
                written: None,
                on_output: true,
                status: 0,
            },
            Fetch {
                case: "an address this guest cannot reach",
                program: DOWNLOAD_PROGRAM,
                words: &["https://example.invalid/latest/install"],
                written: None,
                on_output: false,
                status: HttpClient::Downloader.could_not_resolve(),
            },
            Fetch {
                case: "an address this guest cannot reach, fetched with the other client",
                program: TRANSFER_PROGRAM,
                words: &["-fsSo", "/tmp/cd-install", "https://example.invalid/latest/install"],
                written: None,
                on_output: false,
                status: HttpClient::Transfer.could_not_resolve(),
            },
        ];
        for Fetch {
            case,
            program,
            words,
            written,
            on_output,
            status,
        } in rows
        {
            let mut tree = Tree::default();
            let words: Vec<String> = words.iter().map(|word| (*word).to_string()).collect();
            let answered = downloaded(program, &words, &mut tree)
                .unwrap_or_else(|| panic!("case {case:?}: the program must answer"));
            assert_eq!(
                answered.status, *status,
                "case {case:?}: expected status {status}, got {}",
                answered.status
            );
            match written {
                Some(path) => assert_eq!(
                    tree.read(path).as_deref(),
                    Some(AGENT_INSTALLER_FILE),
                    "case {case:?}: expected the artifact at {path:?}, got {:?}",
                    tree.0
                ),
                None => assert!(
                    tree.0.is_empty(),
                    "case {case:?}: expected nothing written, got {:?}",
                    tree.0
                ),
            }
            let document: Vec<String> = if *on_output {
                AGENT_INSTALLER_FILE.lines().map(str::to_string).collect()
            } else {
                Vec::new()
            };
            assert_eq!(
                answered.output, document,
                "case {case:?}: expected {document:?} on the program's own output, got {:?}",
                answered.output
            );
        }
        // A destination the machine's storage will not hold the document at is a write the
        // client reports as one of its own it could not make, for either client.
        for (option, client) in [
            ("--output", HttpClient::Transfer),
            ("--output-document", HttpClient::Downloader),
        ] {
            let case = format!("{} saving where the machine takes nothing", client.program());
            let words = vec![
                option.to_string(),
                "/tmp/cd-install".to_string(),
                installer.to_string(),
            ];
            let answered = downloaded(client.program(), &words, &mut FullTree)
                .unwrap_or_else(|| panic!("case {case:?}: the program must answer"));
            assert_eq!(
                answered.status,
                client.write_error(),
                "case {case:?}: expected the status that client reports a write it could not \
                 make with, got {}",
                answered.status
            );
            assert!(
                answered.output.is_empty(),
                "case {case:?}: expected no document where nothing was written, got {:?}",
                answered.output
            );
        }
        // A destination naming no path at all is a form the program performs nothing of.
        for (option, client) in [
            ("--output", HttpClient::Transfer),
            ("--output-document", HttpClient::Downloader),
        ] {
            let case = format!("{} saving under no name at all", client.program());
            let words = vec![option.to_string(), String::new(), installer.to_string()];
            assert!(
                downloaded(client.program(), &words, &mut Tree::default()).is_none(),
                "case {case:?}: expected an invocation naming no destination path to run nothing"
            );
        }
        // The artifact the installer address serves is the one the installer program runs.
        let mut tree = Tree::default();
        let words = vec![installer.to_string()];
        downloaded(DOWNLOAD_PROGRAM, &words, &mut tree).expect("the fetch must answer");
        let mut installed: Vec<&str> = Vec::new();
        let answered = installer_outcome("./install", &tree, |agent| installed.push(agent.name))
            .expect("running the fetched artifact must answer");
        assert_eq!(
            answered.status, 0,
            "expected the installer to succeed, got {}",
            answered.status
        );
        assert_eq!(
            installed,
            [CODEDEPLOY_AGENT],
            "expected the installer to install the agent, got {installed:?}"
        );
        assert!(
            installer_outcome("./other", &tree, |_| ()).is_none(),
            "expected a path the machine holds nothing at to be no program of this guest"
        );
    }

    /// RULE: a mode change names a path the machine has or reports the one it does not — on
    /// standard ERROR, where what a program reports it could not do goes, so a caller reading
    /// what the program wrote reads none of it.
    #[test]
    fn a_mode_change_reports_a_path_the_machine_does_not_hold() {
        let mut tree = Tree::default();
        tree.write("install", AGENT_INSTALLER_FILE);
        let words = vec!["+x".to_string(), "./install".to_string()];
        let answered = mode_changed(&words, &mut tree).expect("the program must answer");
        assert_eq!(
            answered.status, 0,
            "expected a path the machine holds to be a change it takes, got {}",
            answered.status
        );
        let words = vec!["+x".to_string(), "/tmp/absent".to_string()];
        let answered = mode_changed(&words, &mut tree).expect("the program must answer");
        assert_eq!(
            answered.status, 1,
            "expected a path the machine does not hold to fail, got {}",
            answered.status
        );
        assert_eq!(
            answered.errors,
            ["chmod: cannot access '/tmp/absent': No such file or directory"],
            "expected the program's own wording on standard error, got {:?}",
            answered.errors
        );
        assert!(
            answered.output.is_empty(),
            "expected nothing on standard output for a diagnostic, got {:?}",
            answered.output
        );
    }
}
