// SPDX-License-Identifier: CC0-1.0

//! The SESSION a container's program runs in — the shell it was invoked as, the home of the user
//! it runs as, and the files its image provides — and what the user and the read-only root do to
//! its writes, driven end to end over the wire.
//!
//! # The rules under test
//!
//! > **The session is the image's.** `ContainerDefinition$entryPoint` and
//! > `ContainerDefinition$command` are exec'd as one argument vector, so the shell a container's
//! > program runs in was invoked by the FIRST word of that vector: POSIX states that with `-c`
//! > and no operands after the program text "the value of the special parameter 0 shall be set to
//! > ... the name that the shell was invoked by", which is that word as the definition wrote it.
//! > The container runtime puts the HOME directory of the user the container runs as
//! > (`ContainerDefinition$user`, "the user to use inside the container") in its environment —
//! > `/root` for the superuser — and the program runs over the IMAGE's filesystem, so a file the
//! > image ships is a file the program reads: a base operating-system image ships the release
//! > metadata its own distribution publishes, at `/etc/os-release` and at the vendor copy
//! > `/usr/lib/os-release`, and the image's layers are read-only.
//!
//! > **Writes follow the user and the read-only root.** `ContainerDefinition$user` names the user
//! > the process acts as, so a write it has no permission for on the image's filesystem is refused
//! > the way the kernel refuses one (`EACCES`, "Permission denied"): the directories a
//! > distribution's image ships belong to root, while the temporary directories are
//! > world-writable. `ContainerDefinition$readonlyRootFilesystem` — "when this parameter is true,
//! > the container is given read-only access to its root file system ... the `--read-only` option
//! > to docker run" — refuses every write outside a mounted volume as the read-only filesystem it
//! > is (`EROFS`, "Read-only file system"), whatever user the process runs as, while a volume
//! > mounted into the container stays writable.
//!
//! # What the rows span
//!
//! For the first rule: the FORM of the vector's first word (an absolute path, another absolute
//! path, a bare name), the USER the container runs as (the superuser by default and a uid the
//! image's user database holds no entry for), WHICH distribution the image publishes, WHICH of
//! the two paths the release metadata is read at, and an image of no distribution at all, which
//! ships no such file. For the second: whether the container runs as the superuser or as another
//! user, whether its root filesystem is read-only, and whether the path written is the root
//! directory, a world-writable directory, a directory the process made under one, or a volume
//! mounted into the container.
//!
//! Nothing is read off the store: every row's output travels through the `awslogs` driver into
//! CloudWatch Logs' own store and is read back through that service's own `GetLogEvents`. Every
//! clock-owed move is POLLED for until it holds.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, emulator_with_cloudwatch_and_logs, list, logs, ok, poll_until, string,
    SIGNED_REGION,
};

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The log group every container delivers to, and the `awslogs-stream-prefix` the revisions
/// configure — the first segment of every stream name.
const LOG_GROUP: &str = "/emulator/ecs/image-session";
const STREAM_PREFIX: &str = "session";

/// The base images the rows run on, each published by its own distribution, and one that
/// publishes no release metadata at all.
const AMAZON_LINUX_IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";
const UBUNTU_IMAGE: &str = "public.ecr.aws/docker/library/ubuntu:24.04";
const BUSYBOX_IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// One row of either table: what the case is, how the container is launched, the program it runs,
/// and the lines its stream must then hold in order.
struct Row {
    case: &'static str,
    /// The image it starts from.
    image: &'static str,
    /// `ContainerDefinition$entryPoint`, empty for a definition that states none.
    entry_point: &'static [&'static str],
    /// `ContainerDefinition$command`.
    command: &'static [&'static str],
    /// `ContainerDefinition$workingDirectory`, empty for a definition that states none.
    working_directory: &'static str,
    /// `ContainerDefinition$user`, empty for a definition that narrows the process to nobody.
    user: &'static str,
    /// `ContainerDefinition$readonlyRootFilesystem`.
    read_only_root: bool,
    /// Whether the revision declares a volume mounted at [`VOLUME_PATH`].
    with_volume: bool,
    /// The lines its `awslogs` stream must hold, in order.
    delivered: &'static [&'static str],
}

/// Where a row that declares a volume mounts it, and the name of that volume.
const VOLUME_NAME: &str = "scratch";
const VOLUME_PATH: &str = "/scratch";

/// The program of the reported class: it reports the directory it starts in, changes directory
/// and reports that, then the name its shell was invoked by with the home of the user it runs as,
/// then the first line of the release metadata its image ships.
const SESSION_PROGRAM: &str =
    "pwd && cd /tmp && pwd && echo $0 $HOME && cat /etc/os-release | head -1";

const SESSION_ROWS: &[Row] = &[
    Row {
        case: "the entry point's own path is $0, with the superuser's home and the image's release",
        image: AMAZON_LINUX_IMAGE,
        entry_point: &["/bin/sh", "-c"],
        command: &[SESSION_PROGRAM],
        working_directory: "/var",
        user: "",
        read_only_root: false,
        with_volume: false,
        delivered: &["/var", "/tmp", "/bin/sh /root", "NAME=\"Amazon Linux\""],
    },
    Row {
        case: "another path the same shell is invoked by is the $0 of that invocation",
        image: AMAZON_LINUX_IMAGE,
        entry_point: &["/usr/bin/sh", "-c"],
        command: &["echo $0"],
        working_directory: "",
        user: "",
        read_only_root: false,
        with_volume: false,
        delivered: &["/usr/bin/sh"],
    },
    Row {
        case: "a vector naming the shell by a bare name is invoked by that name",
        image: AMAZON_LINUX_IMAGE,
        entry_point: &[],
        command: &["sh", "-c", "echo $0 $HOME"],
        working_directory: "",
        user: "",
        read_only_root: false,
        with_volume: false,
        delivered: &["sh /root"],
    },
    Row {
        case: "a user the image's own database holds no entry for has no home of its own",
        image: AMAZON_LINUX_IMAGE,
        entry_point: &["/bin/sh", "-c"],
        command: &["echo $HOME"],
        working_directory: "",
        user: "1000",
        read_only_root: false,
        with_volume: false,
        delivered: &["/"],
    },
    Row {
        case: "another distribution's release, read at the vendor copy of the same file",
        image: UBUNTU_IMAGE,
        entry_point: &["/bin/sh", "-c"],
        command: &["cat /usr/lib/os-release | head -1"],
        working_directory: "",
        user: "",
        read_only_root: false,
        with_volume: false,
        delivered: &["NAME=\"Ubuntu\""],
    },
    Row {
        case: "an image of no distribution ships no release metadata",
        image: BUSYBOX_IMAGE,
        entry_point: &["/bin/sh", "-c"],
        command: &["cat /etc/os-release >/dev/null 2>&1 && echo release || echo no-release"],
        working_directory: "",
        user: "",
        read_only_root: false,
        with_volume: false,
        delivered: &["no-release"],
    },
    Row {
        case: "the image's own layers are read-only, so what it ships stays what it ships",
        image: AMAZON_LINUX_IMAGE,
        entry_point: &["/bin/sh", "-c"],
        command: &[
            "touch /etc/os-release 2>/dev/null || echo read-only; cat /etc/os-release | head -1",
        ],
        working_directory: "",
        user: "",
        read_only_root: false,
        with_volume: false,
        delivered: &["read-only", "NAME=\"Amazon Linux\""],
    },
];

/// The program of the second table: it reports the user it runs as and the directory it is in,
/// then tries to write in the ROOT directory and in its own working directory, saying what each
/// write did.
const WRITE_PROGRAM: &str =
    "id -u; pwd; touch /x 2>&1 || echo ro; touch w 2>&1 && echo wrote || echo ro-w";

const WRITE_ROWS: &[Row] = &[
    Row {
        // The reported class: as a non-root user, the write into the root directory is refused
        // for want of permission and the one into the world-writable directory is performed.
        case: "a non-root user may not write in the root directory and may in a temporary one",
        image: AMAZON_LINUX_IMAGE,
        entry_point: &["/bin/sh", "-c"],
        command: &[WRITE_PROGRAM],
        working_directory: "/tmp",
        user: "1000",
        read_only_root: false,
        with_volume: false,
        delivered: &[
            "1000",
            "/tmp",
            "touch: cannot touch '/x': Permission denied",
            "ro",
            "wrote",
        ],
    },
    Row {
        // The same container with its root filesystem read-only: EVERY write outside a volume is
        // refused, including the one in the directory the writable twin wrote in.
        case: "a read-only root filesystem refuses both writes, whatever the directory admits",
        image: AMAZON_LINUX_IMAGE,
        entry_point: &["/bin/sh", "-c"],
        command: &[WRITE_PROGRAM],
        working_directory: "/tmp",
        user: "1000",
        read_only_root: true,
        with_volume: false,
        delivered: &[
            "1000",
            "/tmp",
            "touch: cannot touch '/x': Read-only file system",
            "ro",
            "touch: cannot touch 'w': Read-only file system",
            "ro-w",
        ],
    },
    Row {
        // The boundary on the user: the superuser's write into the root directory is performed.
        case: "the superuser writes in the root directory",
        image: AMAZON_LINUX_IMAGE,
        entry_point: &["/bin/sh", "-c"],
        command: &[WRITE_PROGRAM],
        working_directory: "/tmp",
        user: "",
        read_only_root: false,
        with_volume: false,
        delivered: &["0", "/tmp", "wrote"],
    },
    Row {
        // And the superuser is refused all the same when the root filesystem is read-only.
        case: "a read-only root filesystem refuses the superuser too",
        image: AMAZON_LINUX_IMAGE,
        entry_point: &["/bin/sh", "-c"],
        command: &[WRITE_PROGRAM],
        working_directory: "/tmp",
        user: "",
        read_only_root: true,
        with_volume: false,
        delivered: &[
            "0",
            "/tmp",
            "touch: cannot touch '/x': Read-only file system",
            "ro",
            "touch: cannot touch 'w': Read-only file system",
            "ro-w",
        ],
    },
    Row {
        // A directory the process itself made under a world-writable one is its own to write in.
        case: "a non-root user writes under a directory it made in a temporary one",
        image: AMAZON_LINUX_IMAGE,
        entry_point: &["/bin/sh", "-c"],
        command: &["mkdir -p /tmp/sub 2>&1 && touch /tmp/sub/f 2>&1 && echo nested || echo no"],
        working_directory: "/tmp",
        user: "1000",
        read_only_root: false,
        with_volume: false,
        delivered: &["nested"],
    },
    Row {
        // The documented boundary of the read-only root: a VOLUME mounted into the container is
        // its own filesystem and stays writable.
        case: "a volume mounted into a container with a read-only root stays writable",
        image: AMAZON_LINUX_IMAGE,
        entry_point: &["/bin/sh", "-c"],
        command: &[
            "touch /scratch/f 2>&1 && echo volume-wrote || echo volume-ro; \
             touch /y 2>&1 || echo root-ro",
        ],
        working_directory: "/tmp",
        user: "",
        read_only_root: true,
        with_volume: true,
        delivered: &[
            "volume-wrote",
            "touch: cannot touch '/y': Read-only file system",
            "root-ro",
        ],
    },
];

/// Register one row's revision and place one task of it, answering the task's ARN.
async fn place(router: &MultiServiceRouter, cluster: &str, family: &str, row: &Row) -> String {
    let case = row.case;
    let mut container = json!({
        "name": CONTAINER,
        "image": row.image,
        "essential": true,
        "memory": 128,
        "command": row.command,
        "readonlyRootFilesystem": row.read_only_root,
        "logConfiguration": {
            "logDriver": "awslogs",
            "options": {
                "awslogs-group": LOG_GROUP,
                "awslogs-region": SIGNED_REGION,
                "awslogs-stream-prefix": STREAM_PREFIX,
            },
        },
    });
    if !row.entry_point.is_empty() {
        container["entryPoint"] = json!(row.entry_point);
    }
    if !row.working_directory.is_empty() {
        container["workingDirectory"] = json!(row.working_directory);
    }
    if !row.user.is_empty() {
        container["user"] = json!(row.user);
    }
    let mut revision = json!({
        "family": family,
        "containerDefinitions": [container],
    });
    if row.with_volume {
        revision["volumes"] = json!([{ "name": VOLUME_NAME }]);
        revision["containerDefinitions"][0]["mountPoints"] = json!([{
            "sourceVolume": VOLUME_NAME,
            "containerPath": VOLUME_PATH,
        }]);
    }
    ok(router, "RegisterTaskDefinition", revision, case).await;
    let placed = ok(
        router,
        "RunTask",
        json!({ "cluster": cluster, "taskDefinition": family, "count": 1 }),
        case,
    )
    .await;
    assert!(
        list(&placed, "failures", case).is_empty(),
        "case {case:?}: expected the placement to report no failure, got {placed}"
    );
    let tasks = list(&placed, "tasks", case);
    assert_eq!(
        tasks.len(),
        1,
        "case {case:?}: expected RunTask to place one task, got {placed}"
    );
    string(&tasks[0], "taskArn", case)
}

/// The messages one stream holds, oldest first, and no lines at all for a stream nothing has been
/// delivered to yet.
async fn delivered_lines(router: &MultiServiceRouter, stream: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream,
            "startFromHead": true,
        }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The lines one row's container delivered, waited for until it has written as many as the row
/// expects — the CONDITION rather than a span.
async fn written_lines(
    router: &MultiServiceRouter,
    task_arn: &str,
    wanted: usize,
    case: &str,
) -> Vec<String> {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    let stream = format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}");
    let settled = poll_until(
        case,
        "the container's program to deliver every line it writes to its own log stream",
        || async { json!({ "lines": delivered_lines(router, &stream).await }) },
        |body| {
            body["lines"]
                .as_array()
                .is_some_and(|lines| lines.len() >= wanted)
        },
    )
    .await;
    list(&settled, "lines", case)
        .iter()
        .filter_map(|line| line.as_str().map(str::to_string))
        .collect()
}

/// Place every row of `rows` in its own revision of `prefix`, then assert each one's stream holds
/// exactly the lines that row expects, in order.
async fn assert_rows(router: &MultiServiceRouter, cluster: &str, prefix: &str, rows: &[Row]) {
    // Every row's task is placed up front, so the clock-owed start of each runs beside the others
    // rather than one row's after another's.
    let mut placed: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        placed.push(place(router, cluster, &format!("{prefix}{index}"), row).await);
    }
    for (row, task_arn) in rows.iter().zip(&placed) {
        let case = row.case;
        let lines = written_lines(router, task_arn, row.delivered.len(), case).await;
        assert_eq!(
            lines, row.delivered,
            "case {case:?}: expected the stream to hold {:?} in order, got {lines:?}",
            row.delivered
        );
    }
}

/// Create the log group every container of this suite delivers to.
async fn create_log_group(router: &MultiServiceRouter, case: &str) {
    let (status, created) = logs(
        router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {created}"
    );
}

/// RULE: a container's program runs in the session its image gives it — `$0` is the name the
/// shell was invoked by, `HOME` is the home of the user the container runs as, and the release
/// metadata the image's distribution publishes is a file the program reads.
#[tokio::test]
async fn a_containers_session_is_the_one_its_image_and_its_user_give_it() {
    let router: MultiServiceRouter = emulator_with_cloudwatch_and_logs();
    let setup = "the image-session cluster and log group";
    create_log_group(&router, setup).await;
    let cluster = "imagesession";
    cluster_with_capacity(&router, cluster, setup).await;
    assert_rows(&router, cluster, "imagesession", SESSION_ROWS).await;
}

/// RULE: a container's writes are the writes the user it runs as and its root filesystem admit —
/// `EACCES` where the user may not write, `EROFS` everywhere outside a mounted volume when
/// `readonlyRootFilesystem` is true.
#[tokio::test]
async fn a_containers_writes_follow_its_user_and_its_read_only_root() {
    let router: MultiServiceRouter = emulator_with_cloudwatch_and_logs();
    let setup = "the write-permission cluster and log group";
    create_log_group(&router, setup).await;
    let cluster = "writepermission";
    cluster_with_capacity(&router, cluster, setup).await;
    assert_rows(&router, cluster, "writepermission", WRITE_ROWS).await;
}
