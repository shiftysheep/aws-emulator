// SPDX-License-Identifier: CC0-1.0

//! The build ENVIRONMENT a phase's commands run in: the SHELL the buildspec selected and the
//! TOOLCHAIN the image carries — driven over the wire the router serves: `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! RULE: a buildspec's `env/shell` selects the shell the phase commands are run with, so a
//! build that asks for `bash` runs them under bash — where `BASH_VERSION` holds the version of
//! it the build IMAGE ships and bash-only syntax such as `[[ … ]]` is accepted — while a build
//! that selects none runs under the environment's default shell, where `BASH_VERSION` is
//! unset. And a managed build image is not a bare kernel: it carries the toolchain its
//! documentation lists, so a command of the buildspec RESOLVES those names (`command -v git`
//! answers) and `uname` writes what the image it runs on is; an image this environment knows
//! no filesystem of carries none of them.
//!
//! The rows differ along what the rule generalises over: whether a shell is selected and which
//! one, which bash construct the commands use, which managed image the build runs on, and
//! which tool of that image a command asks for.

use serde_json::{json, Value};

use super::project_build_lifecycle::{create_project, emulator, merged, phase_of, settled_build};

/// The image every row that does not name one runs on.
const STANDARD_IMAGE: &str = "aws/codebuild/standard:7.0";

/// A `CreateProject` body for a project whose source carries `buildspec` inline and whose
/// environment runs on `image`.
fn project_on(image: &str, buildspec: &str) -> Value {
    merged(
        json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec}}),
        json!({"environment": {
            "type": "LINUX_CONTAINER",
            "image": image,
            "computeType": "BUILD_GENERAL1_SMALL",
        }}),
    )
}

/// The value a settled build reports for the exported variable `name`, or an empty string
/// when it exported none of that name.
fn exported(build: &Value, name: &str) -> String {
    build["exportedEnvironmentVariables"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|variable| variable["name"] == json!(name))
        .and_then(|variable| variable["value"].as_str().map(str::to_string))
        .unwrap_or_default()
}

/// RULE: `env/shell` decides which shell the phase commands run under, which is what
/// `BASH_VERSION` and bash-only syntax report.
#[tokio::test]
async fn the_selected_shell_is_the_one_the_commands_run_under() {
    let router = emulator();

    /// One row: the case, the `env/shell` the buildspec selects, and whether the commands run
    /// under bash.
    type Row = (&'static str, Option<&'static str>, bool);

    let rows: Vec<Row> = vec![
        ("no shell selected runs under the default shell", None, false),
        ("bash selected", Some("bash"), true),
        // The value is the shell's NAME, whatever case the buildspec writes it in.
        ("bash selected in capitals", Some("BASH"), true),
        (
            "the default shell named explicitly",
            Some("/bin/sh"),
            false,
        ),
    ];

    for (index, (case, shell, under_bash)) in rows.iter().enumerate() {
        let project = format!("shell-proj-{index}");
        let selected = shell
            .map(|shell| format!("  shell: {shell}\n"))
            .unwrap_or_default();
        let buildspec = format!(
            "version: 0.2\nenv:\n{selected}  exported-variables:\n    - SHELL_SEEN\n    \
             - MATCHED\nphases:\n  build:\n    commands:\n      \
             - 'export SHELL_SEEN=v${{BASH_VERSION}}'\n      \
             - 'if [[ a == a ]]; then export MATCHED=matched; fi'\n"
        );
        create_project(&router, &project, project_on(STANDARD_IMAGE, &buildspec)).await;
        let build = settled_build(&router, &project, json!({})).await;
        let seen = exported(&build, "SHELL_SEEN");

        if *under_bash {
            assert!(
                seen.starts_with('v') && seen.len() > 1,
                "case {case:?}: expected a bash version in {seen:?}, got {build}"
            );
            assert_eq!(
                exported(&build, "MATCHED"),
                "matched",
                "case {case:?}: expected the bash test to have matched, got {build}"
            );
        } else {
            assert_eq!(
                seen, "v",
                "case {case:?}: expected no bash version under the default shell, got {build}"
            );
        }
    }
}

/// RULE: a managed build image carries the toolchain its documentation lists, so a command of
/// the buildspec resolves those names — and an image this environment knows no filesystem of
/// carries none.
///
/// Each row asks the environment for one tool with `command -v`, which is how a program asks
/// whether the environment HAS a command, and exports what it answered.
#[tokio::test]
async fn a_builds_image_carries_the_tools_it_documents() {
    let router = emulator();

    /// One row: the case, the image the build runs on, the tool it asks for, and whether that
    /// image carries it.
    type Row = (&'static str, &'static str, &'static str, bool);

    let rows: Vec<Row> = vec![
        ("the shell itself", STANDARD_IMAGE, "sh", true),
        ("the kernel utility", STANDARD_IMAGE, "uname", true),
        ("a runtime's interpreter", STANDARD_IMAGE, "python3", true),
        ("the AWS CLI", STANDARD_IMAGE, "aws", true),
        (
            "the version control client of another managed image",
            "aws/codebuild/amazonlinux-x86_64-standard:5.0",
            "git",
            true,
        ),
        (
            "a package manager of an Amazon Linux 2 image",
            "aws/codebuild/amazonlinux2-aarch64-standard:3.0",
            "npm",
            true,
        ),
        (
            "a tool no managed image carries",
            STANDARD_IMAGE,
            "terraform",
            false,
        ),
        (
            "an image this environment knows no filesystem of",
            "public.ecr.aws/docker/library/ubuntu:22.04",
            "git",
            false,
        ),
    ];

    for (index, (case, image, tool, carried)) in rows.iter().enumerate() {
        let project = format!("tools-proj-{index}");
        let buildspec = format!(
            "version: 0.2\nenv:\n  exported-variables:\n    - TOOL\nphases:\n  build:\n    \
             commands:\n      - 'if command -v {tool} > /dev/null 2>&1; then export \
             TOOL=found; else export TOOL=missing; fi'\n"
        );
        create_project(&router, &project, project_on(image, &buildspec)).await;
        let build = settled_build(&router, &project, json!({})).await;
        let expected = if *carried { "found" } else { "missing" };
        assert_eq!(
            exported(&build, "TOOL"),
            expected,
            "case {case:?}: expected {tool} to be {expected} on {image}, got {build}"
        );
    }
}

/// RULE: a build's commands run IN the primary source directory CodeBuild publishes as
/// `CODEBUILD_SRC_DIR` — an absolute directory of the build environment — so `pwd` writes it, a
/// path a command names without a directory is a path of it, and a `cd` a phase performed is
/// still in force for the phases after it.
///
/// The rows differ along what the rule generalises over: which phase reads the directory,
/// whether a `cd` has moved the build, and how the path of a file is spelled.
#[tokio::test]
async fn a_builds_commands_run_in_the_source_directory_it_publishes() {
    let router = emulator();
    let buildspec = "version: 0.2\nenv:\n  exported-variables:\n    - SRC_DIR\n    - AT_START\n    \
                     - AFTER_CD\n    - READ_BACK\nphases:\n  pre_build:\n    commands:\n      \
                     - 'export SRC_DIR=\"$CODEBUILD_SRC_DIR\"'\n      \
                     - 'export AT_START=\"$(pwd)\"'\n      \
                     - 'mkdir -p sub'\n      \
                     - 'echo kept > sub/held.txt'\n  build:\n    commands:\n      \
                     - 'cd sub'\n      - 'export AFTER_CD=\"$(pwd)\"'\n  post_build:\n    \
                     commands:\n      - 'export READ_BACK=\"$(cat held.txt)\"'\n";
    create_project(&router, "src-dir-proj", project_on(STANDARD_IMAGE, buildspec)).await;
    let build = settled_build(&router, "src-dir-proj", json!({})).await;
    assert_eq!(
        build["buildStatus"],
        json!("SUCCEEDED"),
        "the build must succeed, got {build}"
    );
    let src_dir = exported(&build, "SRC_DIR");
    assert!(
        src_dir.starts_with('/') && !src_dir.contains(char::is_whitespace) && src_dir.len() > 1,
        "case \"the published source directory\": expected an absolute path, got {src_dir:?}"
    );
    assert_eq!(
        exported(&build, "AT_START"),
        src_dir,
        "case \"the directory the commands start in\": expected the source directory, got {build}"
    );
    assert_eq!(
        exported(&build, "AFTER_CD"),
        format!("{src_dir}/sub"),
        "case \"the directory after a cd\": expected the subdirectory it moved to, got {build}"
    );
    assert_eq!(
        exported(&build, "READ_BACK"),
        "kept",
        "case \"a later phase reading from there\": expected the cd to carry into the next \
         phase, got {build}"
    );
}

/// RULE: every build ENVIRONMENT already presents the standard directory for TEMPORARY
/// FILES, whatever compute type the build runs on, so a command of it may enter that
/// directory, write under it and read back what it wrote before anything of the build lies
/// there — while a directory the environment does NOT present is still one the commands
/// cannot enter.
///
/// The rows differ along what the rule generalises over: the compute type the environment is
/// given (a general-purpose container, and the Lambda compute whose storage is read-only
/// apart from this one directory) and what the command does with the directory.
#[tokio::test]
async fn the_environment_presents_the_directory_for_temporary_files() {
    // (case, the environment type, the compute type)
    let environments: [(&str, &str, &str); 2] = [
        (
            "general-purpose container compute",
            "LINUX_CONTAINER",
            "BUILD_GENERAL1_SMALL",
        ),
        (
            "lambda compute, whose storage is read-only apart from it",
            "LINUX_LAMBDA_CONTAINER",
            "BUILD_LAMBDA_2GB",
        ),
    ];
    // The commands of ONE phase, in order: each of them is about the directory the
    // environment presents, and the last ones read what the ones before them did.
    let commands = [
        "test -d /tmp",
        "cd /tmp",
        "test \"$(pwd)\" = /tmp",
        "printf kept > /tmp/held.txt",
        "test \"$(cat /tmp/held.txt)\" = kept",
    ];

    for (index, (case, environment_type, compute_type)) in environments.iter().enumerate() {
        let router = emulator();
        let environment = json!({"environment": {
            "type": environment_type,
            "image": STANDARD_IMAGE,
            "computeType": compute_type,
        }});
        let project = format!("temporary-directory-{index}");
        let buildspec = format!(
            "version: 0.2\nphases:\n  build:\n    commands:\n{}",
            commands
                .iter()
                .map(|command| format!("      - '{command}'\n"))
                .collect::<String>()
        );
        create_project(
            &router,
            &project,
            merged(
                json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec}}),
                environment.clone(),
            ),
        )
        .await;
        let build = settled_build(&router, &project, json!({})).await;
        assert_eq!(
            (
                build["buildStatus"].clone(),
                phase_of(&build, "BUILD").unwrap_or_default()["phaseStatus"].clone(),
            ),
            (json!("SUCCEEDED"), json!("SUCCEEDED")),
            "case {case:?}: every command about the temporary directory must succeed, got \
             {build}"
        );

        // The control: a directory the environment presents none of is one the commands
        // cannot enter, so the build that tries fails on that very command.
        let absent = format!("temporary-directory-absent-{index}");
        create_project(
            &router,
            &absent,
            merged(
                json!({"source": {"type": "NO_SOURCE", "buildspec":
                    "version: 0.2\nphases:\n  build:\n    commands:\n      \
                     - 'cd /no-such-directory'\n"}}),
                environment,
            ),
        )
        .await;
        let refused = settled_build(&router, &absent, json!({})).await;
        assert_eq!(
            (
                refused["buildStatus"].clone(),
                phase_of(&refused, "BUILD").unwrap_or_default()["phaseStatus"].clone(),
            ),
            (json!("FAILED"), json!("FAILED")),
            "case {case:?}: a directory the environment does not present cannot be entered, \
             got {refused}"
        );
    }
}

/// RULE: `uname` writes what the image the build runs ON is — the kernel every managed image
/// is built on, and the machine its own repository names.
#[tokio::test]
async fn uname_writes_what_the_build_image_is() {
    let router = emulator();

    // (case, the image, the option, what uname writes)
    let rows: [(&str, &str, &str, &str); 3] = [
        ("the kernel", STANDARD_IMAGE, "", "Linux"),
        (
            "the machine of an x86-64 image",
            "aws/codebuild/amazonlinux-x86_64-standard:5.0",
            "-m",
            "x86_64",
        ),
        (
            "the machine of an aarch64 image",
            "aws/codebuild/amazonlinux-aarch64-standard:3.0",
            "-m",
            "aarch64",
        ),
    ];

    for (index, (case, image, option, written)) in rows.iter().enumerate() {
        let project = format!("uname-proj-{index}");
        let buildspec = format!(
            "version: 0.2\nenv:\n  exported-variables:\n    - SYSTEM\nphases:\n  build:\n    \
             commands:\n      - 'export SYSTEM=\"$(uname {option})\"'\n"
        );
        create_project(&router, &project, project_on(image, &buildspec)).await;
        let build = settled_build(&router, &project, json!({})).await;
        assert_eq!(
            exported(&build, "SYSTEM"),
            *written,
            "case {case:?}: expected uname {option} to write {written:?} on {image}, got {build}"
        );
    }
}
