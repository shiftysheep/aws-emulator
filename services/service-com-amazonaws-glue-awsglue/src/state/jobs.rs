// SPDX-License-Identifier: CC0-1.0

//! The stored job records, their bookmarks and the runs started of them, with the capacity,
//! glue-version and timeout defaults a create applies.

use super::*;

/// The `JobMode` stored for a create that named none: "When the JobMode field is
/// missing or null, SCRIPT is assigned as the default value" (`CreateJob$JobMode`).
pub const DEFAULT_JOB_MODE: &str = "SCRIPT";

/// The `JobCommand$PythonVersion` a stored job definition carries when the CREATE that
/// submitted the command named none and stated no `GlueVersion` of its own: "The Python
/// version being used to run a Python shell job. Allowed values are 2 or 3."
///
/// RECORDED: a write that sent a command without a Python version reads back with one INSIDE
/// the command structure it sent, and a CREATE that stated no Glue version of its own is given
/// the LOWER of the two values the member allows — the historical default — whatever Glue
/// version the stored definition ends up on ([`DEFAULT_GLUE_VERSION`]). A write that DID state
/// a Glue version is given the version that runtime has instead ([`default_python_version`]),
/// an UPDATE that states none is given the version the runtime the definition RETAINS has
/// ([`JobEntry::apply_update`]), and a command that named a version keeps the one it named.
pub const DEFAULT_PYTHON_VERSION: &str = "2";

/// The other value `JobCommand$PythonVersion` allows: the version filled into a command that
/// named none for a write that STATED a Glue version whose runtime carries no Python 2
/// ([`default_python_version`]).
pub const PYTHON_VERSION_3: &str = "3";

/// The first Glue version whose runtime carries no Python 2 — from it on, a Python job runs
/// Python 3 and nothing else — which is what makes the version filled into a command of a
/// write that STATED such a version [`PYTHON_VERSION_3`].
const GLUE_VERSION_WITHOUT_PYTHON_2: u32 = 2;

/// Whether `glue_version` names a Glue version that runs no Python 2
/// ([`GLUE_VERSION_WITHOUT_PYTHON_2`] on). A `GlueVersion` is "major.minor"
/// (`CreateJob$GlueVersion`: "for example: 1.0, 2.0, 3.0"), so it is the major number that
/// says which runtime the job gets; a value that is no such version says nothing about one.
fn runs_no_python_2(glue_version: &str) -> bool {
    glue_version
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
        .is_some_and(|major| major >= GLUE_VERSION_WITHOUT_PYTHON_2)
}

/// The `PythonVersion` the service fills into a command that named none, for a write that
/// STATED the Glue version `glue_version`.
///
/// The version follows the runtime that Glue version has ([`effective_glue_version`] reads
/// `auto` as the version the service would have filled in): one whose runtime carries no
/// Python 2 runs Python 3 ([`PYTHON_VERSION_3`]) and nothing else, so that is the version such
/// a definition reads back with, while an early version that still ran Python 2 carries the
/// historical default ([`DEFAULT_PYTHON_VERSION`]).
///
/// It is the version the WRITE stated that decides this, not the one the stored definition
/// ends up on: a write that stated none is given [`DEFAULT_PYTHON_VERSION`]
/// ([`stored_command`]) even though the definition is stored on the service's own current
/// Glue version.
pub fn default_python_version(glue_version: &str) -> &'static str {
    if runs_no_python_2(effective_glue_version(glue_version)) {
        PYTHON_VERSION_3
    } else {
        DEFAULT_PYTHON_VERSION
    }
}

/// The Glue version a job stored under `glue_version` RUNS ON.
///
/// `auto` names no runtime of its own: the service runs such a job on the version it would
/// have filled in ([`DEFAULT_GLUE_VERSION`]), so that is the version every question about the
/// runtime of such a job is answered from. Any other value is the version it named.
///
/// The ONE reading of that mapping, so no two questions about a run's runtime can disagree
/// about which version a job is on — which AWS SDK it supplies ([`super::bundled_sdk_of`]),
/// for one.
pub fn effective_glue_version(glue_version: &str) -> &str {
    match glue_version.trim() {
        AUTO_GLUE_VERSION => DEFAULT_GLUE_VERSION,
        named => named,
    }
}

/// The `JobCommand$Name` of a Ray job, the one command whose Python version is not this
/// member's to state: "In Ray jobs, `Runtime` is used to specify the versions of Ray, Python
/// and additional libraries available in your environment" (`JobCommand$Runtime`), so such a
/// command is stored with the runtime it named and no Python version filled in.
pub const RAY_COMMAND: &str = "glueray";

/// The `GlueVersion` stored for a create that named none, which is the version the service
/// runs such a job on and reports from every read of it.
///
/// `CreateJob$GlueVersion` states the rule — a job created without a Glue version is given
/// one — and names the version that was current when the model was published ("Jobs that are
/// created without specifying a Glue version default to Glue 5.1"). The version filled in is
/// whatever the service's current default is, and that is what it answers with; a create
/// that names a version keeps the one it named, whichever it is.
pub const DEFAULT_GLUE_VERSION: &str = "6.0";

/// The `JobRunQueuingEnabled` a definition — or a run — that named none carries: "A value
/// of true means job run queuing is enabled for the job runs. If false or not populated, the
/// job runs will not be considered for queueing" (`Job$JobRunQueuingEnabled`). "Not
/// populated" and `false` are the same behaviour, so the flag the service applies is always
/// known and every read reports it rather than leaving a client to guess.
pub const DEFAULT_JOB_RUN_QUEUING_ENABLED: bool = false;

/// The log group a run of a Python shell job writes into, and the one every other job's run
/// writes into: `JobRun$LogGroupName` is "the name of the log group for secure logging …
/// This name can be `/aws-glue/jobs/`", which is the group Spark job runs log under, while a
/// Python shell job (`JobCommand$Name` [`PYTHON_SHELL_COMMAND`]) logs under its own group.
///
/// Those two are the groups the member's own documentation and the recorded reads of a run
/// state; no recorded read and no documented sentence names a separate group for a Ray job's
/// runs, so a run of one reports the group the member documents rather than a third name this
/// emulator would have to invent.
pub const SPARK_JOB_LOG_GROUP: &str = "/aws-glue/jobs";
/// See [`SPARK_JOB_LOG_GROUP`].
pub const PYTHON_SHELL_JOB_LOG_GROUP: &str = "/aws-glue/python-jobs";

/// The log group a run of this job writes into: the group its COMMAND logs under
/// ([`SPARK_JOB_LOG_GROUP`], [`PYTHON_SHELL_JOB_LOG_GROUP`]), and — for a run that carries a
/// security configuration — that group with the role and configuration names appended, which
/// is the form the member documents for an encrypted group: "If you add a role name and
/// `SecurityConfiguration` name (in other words,
/// `/aws-glue/jobs-yourRoleName-yourSecurityConfigurationName/`), then that security
/// configuration is used to encrypt the log group."
///
/// `role` is the job's `Role`, read through this crate's ONE reading of that member
/// ([`glue_role_reference`]), so the name appended is the one IAM holds the role under
/// whichever form the request named it in.
pub fn job_run_log_group(
    command: &JobCommand,
    role: &str,
    security_configuration: Option<&str>,
) -> String {
    let base = match command.name.as_deref() {
        Some(PYTHON_SHELL_COMMAND) => PYTHON_SHELL_JOB_LOG_GROUP,
        _ => SPARK_JOB_LOG_GROUP,
    };
    match security_configuration {
        Some(configuration) => format!(
            "{base}-{}-{configuration}",
            glue_role_reference(role).name
        ),
        None => base.to_string(),
    }
}

/// `ExecutionProperty$MaxConcurrentRuns` for a job whose create named no execution
/// property: "The maximum number of concurrent runs allowed for the job. The default
/// is 1." The model's `@default` of 0 is what an ABSENT integer deserializes to, not a
/// concurrency a job can run at.
pub const DEFAULT_MAX_CONCURRENT_RUNS: i32 = 1;

/// `Job$Timeout` when the create left it blank, for Glue 4.0 and earlier: "When the
/// value is left blank, the timeout is defaulted to 2,880 minutes for Glue version 4.0
/// and earlier, or 480 minutes for Glue version 5.0 and later."
pub const DEFAULT_TIMEOUT_MINUTES_THROUGH_GLUE_4: i32 = 2_880;

/// `Job$Timeout` when the create left it blank, for Glue 5.0 and later — the second
/// half of the sentence quoted on [`DEFAULT_TIMEOUT_MINUTES_THROUGH_GLUE_4`].
pub const DEFAULT_TIMEOUT_MINUTES_FROM_GLUE_5: i32 = 480;

/// The largest `Timeout` a job may carry: "Jobs must have timeout values less than 7
/// days or 10080 minutes. Otherwise, the jobs will throw an exception." (`Job$Timeout`)
pub const MAX_TIMEOUT_MINUTES: i32 = 10_080;

/// The `JobCommand$Name` of an Apache Spark ETL job, which is the only command
/// `ExecutionClass=FLEX` may be set on, and the `ExecutionClass` that restriction is
/// about: "Only jobs with Glue version 3.0 and above and command type `glueetl` will be
/// allowed to set `ExecutionClass` to `FLEX`." (`CreateJob$ExecutionClass`.)
pub const SPARK_ETL_COMMAND: &str = "glueetl";
/// See [`SPARK_ETL_COMMAND`].
pub const EXECUTION_CLASS_FLEX: &str = "FLEX";
/// The lowest `GlueVersion` that sentence admits `FLEX` on.
pub const MIN_FLEX_GLUE_VERSION: f64 = 3.0;

/// Whether a job's command and Glue version are the pair `ExecutionClass=FLEX` is allowed
/// on, by the sentence quoted on [`SPARK_ETL_COMMAND`].
///
/// A `GlueVersion` this cannot read as a number (the model's pattern `^(\w+\.)+\w+$` is
/// wider than a decimal) admits nothing: the restriction is stated over a version
/// comparison, so a version that cannot be compared does not satisfy it.
pub fn admits_flex_execution_class(command: &JobCommand, glue_version: &str) -> bool {
    let spark_etl = command.name.as_deref() == Some(SPARK_ETL_COMMAND);
    let version_admits = glue_version
        .parse::<f64>()
        .is_ok_and(|version| version >= MIN_FLEX_GLUE_VERSION);
    spark_etl && version_admits
}

/// The first Glue major version that takes [`DEFAULT_TIMEOUT_MINUTES_FROM_GLUE_5`].
pub(super) const FIRST_GLUE_MAJOR_VERSION_WITH_SHORT_DEFAULT_TIMEOUT: u32 = 5;

/// The one `GlueVersion` that is not a version at all: the literal the member's `@pattern`
/// admits beside a dotted version (`GlueVersionString`, `^((\w+\.)+\w+|auto)$`), with which
/// a definition leaves the version the job runs on to the service.
pub const AUTO_GLUE_VERSION: &str = "auto";

/// The Glue versions a job definition may name — the versions of the Glue engine this
/// service runs a job on, which is a published, DISCRETE set and not every string the
/// member's `@pattern` happens to admit ("for more information about the available Glue
/// versions and corresponding Spark and Python versions, see Glue version in the developer
/// guide", `CreateJob$GlueVersion`).
///
/// Each of the earlier entries is a version the MODEL's own documentation names: 0.9
/// ([`super::DEFAULT_ML_TRANSFORM_GLUE_VERSION`]), 1.0 and 2.0 ("for Glue version 1.0 or
/// earlier jobs, using the standard worker type …", "for Glue version 2.0+ jobs, you cannot
/// specify a Maximum capacity", `CreateJob$MaxCapacity`), 3.0 ("only jobs with Glue version
/// 3.0 and above … may set ExecutionClass to FLEX", `CreateJob$ExecutionClass`), 4.0 ("Ray
/// jobs should set GlueVersion to 4.0 or greater", `CreateJob$GlueVersion`), 5.0 ("480
/// minutes for Glue version 5.0 and later", `Job$Timeout`) and 5.1 ("jobs that are created
/// without specifying a Glue version default to Glue 5.1", `CreateJob$GlueVersion`).
///
/// The LAST entry is the version the service itself fills a definition in with
/// ([`DEFAULT_GLUE_VERSION`]) — which is RECORDED rather than documented: the reads of a job
/// created without a version, and of a run of it, report that version, so it is a version
/// the service runs and a definition that names it explicitly asks for the engine the
/// service would have given it anyway. A definition read back and resubmitted unchanged
/// therefore stays admissible, which is why the constant is read here rather than restated.
pub const SUPPORTED_GLUE_VERSIONS: [&str; 8] = [
    "0.9",
    "1.0",
    "2.0",
    "3.0",
    "4.0",
    "5.0",
    "5.1",
    DEFAULT_GLUE_VERSION,
];

/// Whether `glue_version` is one a job definition may name: a version the service runs
/// ([`SUPPORTED_GLUE_VERSIONS`]), or the literal that leaves the choice to the service
/// ([`AUTO_GLUE_VERSION`]).
///
/// The member's `@pattern` admits any dotted word (`4.9.9`, `9.9`), so the FORM being right
/// does not make the version one the service has: a value outside this set names an engine
/// nothing runs, which the write refuses
/// ([`messages::glue_version_invalid`]).
pub fn is_supported_glue_version(glue_version: &str) -> bool {
    glue_version == AUTO_GLUE_VERSION || SUPPORTED_GLUE_VERSIONS.contains(&glue_version)
}

/// Why the service refuses the `JobCommand` of a submitted job DEFINITION, as the `Message`
/// of the refusal, or `None` when the command names something to run.
///
/// A command NAMES the command the job runs and the script that command runs: "Specifies the
/// Amazon Simple Storage Service (Amazon S3) path to a script that runs a job"
/// (`JobCommand$ScriptLocation`). So a definition that names the command and carries no
/// script location for it — absent, or a string with nothing in it — names nothing for that
/// command to run, and is refused with the sentence the service states that requirement in,
/// naming the command the definition asked for
/// ([`messages::script_location_null_or_empty`]).
///
/// The requirement follows the NAME rather than a closed set of names: the member's documented
/// names ("for an Apache Spark ETL job, this must be `glueetl` …") pick the defaults the
/// service fills in and do not close the set a write admits, and whatever a definition names
/// still has to be given a script to run. A command that names nothing at all is left to the
/// members a definition is judged on ([`messages::job_definition_member_null`]): there is no
/// command to state the requirement of.
pub fn script_location_defect(command: &JobCommand) -> Option<String> {
    let name = command.name.as_deref()?.trim();
    if name.is_empty() {
        return None;
    }
    let script = command.script_location.as_deref().unwrap_or_default();
    if !script.trim().is_empty() {
        return None;
    }
    Some(messages::script_location_null_or_empty(name))
}

/// The `JobCommand` a job definition a write submits is STORED with: the one submitted, with
/// the members the SERVICE fills in present on it.
///
/// A nested structure is no exception to the defaults a write applies: the Python version a
/// job runs under is the service's to decide when the command named none — so it is written
/// INSIDE the structure the caller supplied rather than left for a client to guess, and a
/// command that named one keeps it, whichever of the allowed values it is. The exception is a
/// Ray job, whose versions its `Runtime` states (see [`RAY_COMMAND`]).
///
/// WHICH version is filled in follows `glue_version`, the Glue version the write leaves the
/// definition ON: a write that states one is given the version that runtime has
/// ([`default_python_version`]), and a CREATE that states none is given the historical default
/// ([`DEFAULT_PYTHON_VERSION`]) rather than the version the Glue version the service fills in
/// for it would call for — which is what `None` here means.
///
/// `CreateJob` and `UpdateJob` submit the same structure under the same documentation, so
/// both store it through here: the create passes the `GlueVersion` its own request stated, and
/// the update the version the definition it writes is left on — the one it states, else the
/// one the definition retains ([`JobEntry::apply_update`]).
pub(super) fn stored_command(
    command: &JobCommand,
    glue_version: Option<&str>,
) -> JobCommand {
    let mut stored = command.clone();
    if stored.python_version.is_none() && command.name.as_deref() != Some(RAY_COMMAND) {
        let filled = match glue_version {
            Some(version) => default_python_version(version),
            None => DEFAULT_PYTHON_VERSION,
        };
        stored.python_version = Some(filled.to_string());
    }
    // A PYTHON SHELL job runs under ONE concrete interpreter release, so its command is stored
    // naming that release ([`PYTHON_SHELL_PYTHON_RELEASE`]) wherever the version resolves to
    // the generic Python 3 major version — whether the write named it or the service filled it
    // in. A client reconciling its template against a read then sees which interpreter the job
    // has, and the definition a read reports is one a write can submit again unchanged.
    if command.name.as_deref() == Some(PYTHON_SHELL_COMMAND)
        && stored.python_version.as_deref().map(str::trim) == Some(PYTHON_VERSION_3)
    {
        stored.python_version = Some(PYTHON_SHELL_PYTHON_RELEASE.to_string());
    }
    stored
}

/// The Python RELEASE a Python shell job that named the generic major version
/// ([`PYTHON_VERSION_3`]) runs under, and so reads back naming.
///
/// `JobCommand$PythonVersion` admits the major version and this release side by side
/// (`^([2-3]|3[.]9)$`), and a Python shell job runs under ONE interpreter — so the service
/// resolves the major version the write named to the release it runs such a job on, which is
/// what every later read of the definition reports and what tells a client which interpreter
/// its job has. A command that named the release keeps it, and one that named nothing is given
/// the version the write's own Glue version calls for ([`default_python_version`]).
pub const PYTHON_SHELL_PYTHON_RELEASE: &str = "3.9";

/// The capacity, in DPUs, a Spark job whose definition names none runs with: "When you
/// specify an Apache Spark ETL job (`JobCommand.Name`="glueetl") or Apache Spark
/// streaming ETL job (`JobCommand.Name`="gluestreaming"), you can allocate from 2 to 100
/// DPUs. The default is 10 DPUs." (`CreateJob$MaxCapacity`.)
pub const DEFAULT_SPARK_DPUS: f64 = 10.0;

/// The capacity, in DPUs, a Python shell job whose definition names none runs with:
/// "When you specify a Python shell job (`JobCommand.Name`="pythonshell"), you can
/// allocate either 0.0625 or 1 DPU. The default is 0.0625 DPU." (`CreateJob$MaxCapacity`.)
pub const DEFAULT_PYTHON_SHELL_DPUS: f64 = 0.0625;

/// The `WorkerType` a Spark job whose definition names no worker configuration runs
/// with, and the number of such workers.
///
/// From Glue 2.0 on, a Spark job's capacity is expressed as a worker type and a worker
/// count rather than as a DPU figure — "For Glue version 2.0 or later jobs, you cannot
/// specify a `Maximum capacity`. Instead, you should specify a `Worker type` and the
/// `Number of workers`" (`CreateJob$MaxCapacity`) — so the documented default of
/// [`DEFAULT_SPARK_DPUS`] is carried as that many `G.1X` workers, each of which "maps to
/// 1 DPU" (`CreateJob$WorkerType`).
pub const DEFAULT_SPARK_WORKER_TYPE: &str = "G.1X";
/// See [`DEFAULT_SPARK_WORKER_TYPE`]: ten one-DPU workers are the ten DPUs
/// `CreateJob$MaxCapacity` documents as a Spark job's default.
pub const DEFAULT_SPARK_WORKERS: i32 = 10;

/// The job argument that turns AUTO SCALING on for a run: "`--enable-auto-scaling` … setting
/// your value to true enables auto scaling" (AWS Glue's special job parameters), whose value
/// is read as a boolean the way every such flag's is.
pub const ENABLE_AUTO_SCALING_ARGUMENT: &str = "--enable-auto-scaling";

/// The arguments ONE run of `job` is given: the job's `DefaultArguments` with the start's own
/// `Arguments` applied over them ("for this job run, they replace the default arguments set in
/// the job definition itself", `StartJobRun$Arguments`), then the job's
/// `NonOverridableArguments` — the "arguments for this job that are not overridden when
/// providing job arguments in a job run" (`CreateJob$NonOverridableArguments`).
///
/// ONE resolution, so the arguments a start is JUDGED against and the ones the run's script is
/// then given cannot disagree: the start reads them to decide what the run would ask for
/// ([`auto_scaling_defect`]) and the recorded run carries them
/// ([`JobRunEntry::effective_arguments`]).
#[must_use]
pub fn effective_job_run_arguments(
    job: &JobEntry,
    requested: Option<&HashMap<String, String>>,
) -> HashMap<String, String> {
    let mut effective = job.default_arguments.clone().unwrap_or_default();
    if let Some(requested) = requested {
        effective.extend(
            requested
                .iter()
                .map(|(name, value)| (name.clone(), value.clone())),
        );
    }
    if let Some(locked) = job.non_overridable_arguments.as_ref() {
        effective.extend(
            locked
                .iter()
                .map(|(name, value)| (name.clone(), value.clone())),
        );
    }
    effective
}

/// The worker type AUTO SCALING is not available on: the pre-worker capacity model, whose
/// capacity is a DPU figure a run is given once ("for Glue version 1.0 or earlier jobs, using
/// the standard worker type, the number of Glue data processing units (DPUs) that can be
/// allocated when this job runs", `StartJobRun$MaxCapacity`) rather than a set of executors a
/// scaler sizes while the run goes.
pub const STANDARD_WORKER_TYPE: &str = "Standard";

/// Whether `arguments` turn auto scaling on, read off [`ENABLE_AUTO_SCALING_ARGUMENT`].
///
/// A job argument is named by the `--name` a script resolves it under, and the arguments a run
/// is given carry that marker or not depending on how they were written, so both forms are
/// read. The VALUE is a boolean the caller wrote as text, so it is read case-insensitively and
/// anything other than `true` leaves the scaling off — which is also what a run that names the
/// argument at all without a value has asked for.
#[must_use]
pub fn auto_scaling_is_enabled<'a, I>(arguments: I) -> bool
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    let flag = ENABLE_AUTO_SCALING_ARGUMENT.trim_start_matches('-');
    arguments.into_iter().any(|(name, value)| {
        name.trim().trim_start_matches('-') == flag && value.trim().eq_ignore_ascii_case("true")
    })
}

/// Why the service refuses a run asking for AUTO SCALING on `worker_type`, or `None` when the
/// pair is one a run can have.
///
/// Auto scaling sizes a run's EXECUTORS while the run goes, which the worker types sized in
/// workers have and [`STANDARD_WORKER_TYPE`] — whose capacity is the DPU figure a run is given
/// once — does not. So the two together ask for a configuration no run has, and the start is
/// refused rather than admitted in a shape the run cannot take
/// ([`messages::auto_scaling_unsupported_for_worker_type`]).
///
/// `worker_type` is the one the RUN would use: the one the start named, else the one its job
/// definition carries, since a run uses its job's where it names none.
#[must_use]
pub fn auto_scaling_defect<'a, I>(worker_type: Option<&str>, arguments: I) -> Option<String>
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    if worker_type.map(str::trim) != Some(STANDARD_WORKER_TYPE) {
        return None;
    }
    auto_scaling_is_enabled(arguments).then(|| {
        messages::auto_scaling_unsupported_for_worker_type(STANDARD_WORKER_TYPE)
    })
}

/// The fewest workers of ANY worker type a job definition may allocate: the floor the
/// service's published figures put under a worker configuration, which is two, because a
/// job's documented capacity range starts there ("you can allocate from 2 to 100 DPUs",
/// `CreateJob$MaxCapacity`) and two workers is the smallest configuration inside it.
const SMALLEST_WORKER_CONFIGURATION: i32 = 2;

/// The fewest workers of `worker_type` a job definition may allocate.
///
/// The service publishes the floor PER WORKER TYPE — its refusal names the type beside the
/// number ([`messages::worker_count_below_minimum`]) — so it is asked for here by type rather
/// than read off one constant. Every type publishes the same floor,
/// [`SMALLEST_WORKER_CONFIGURATION`]: that is the one the recorded refusal states (for `G.1X`)
/// and the one the documented capacity range puts under every worker type, and a type the
/// service publishes another figure for is a row for this function rather than a second
/// constant elsewhere.
#[must_use]
pub fn min_workers_for_worker_type(worker_type: &str) -> i32 {
    let _ = worker_type;
    SMALLEST_WORKER_CONFIGURATION
}

/// The lowest `GlueVersion` whose jobs express capacity as a worker configuration, by the
/// sentence quoted on [`DEFAULT_SPARK_WORKER_TYPE`].
pub const MIN_WORKER_TYPE_GLUE_VERSION: f64 = 2.0;

/// The `JobCommand$Name` of an Apache Spark STREAMING ETL job, the second of the two
/// commands [`DEFAULT_SPARK_DPUS`] is documented for.
pub const SPARK_STREAMING_COMMAND: &str = "gluestreaming";

/// The `JobCommand$Name` of a Python shell job, the command [`DEFAULT_PYTHON_SHELL_DPUS`]
/// is documented for.
pub const PYTHON_SHELL_COMMAND: &str = "pythonshell";

/// Whether a job of this command may be sized by a WORKER CONFIGURATION at all.
///
/// A Python shell job's capacity is a DPU FIGURE and not a number of workers: "When you
/// specify a Python shell job (`JobCommand.Name`="pythonshell"), you can allocate either
/// 0.0625 or 1 DPU" (`CreateJob$MaxCapacity`), and the worker types the model documents are
/// documented for Spark and Ray jobs ("Accepts a value of G.1X, G.2X, G.4X, G.8X or G.025X
/// for Spark jobs. Accepts the value Z.2X for Ray jobs", `CreateJob$WorkerType`). So a
/// definition that gives a Python shell job a worker type asks for a capacity that job cannot
/// have, which the write refuses ([`messages::worker_type_unsupported_for_command`]).
///
/// Every OTHER command may carry one, the names the model documents and the names it does
/// not alike: `JobCommand$Name` does not close the set a write admits, and a definition's
/// worker configuration is what sizes the job whatever it named.
pub fn command_takes_a_worker_configuration(command_name: &str) -> bool {
    command_name != PYTHON_SHELL_COMMAND
}

/// The capacity a job definition runs with when it named none of `MaxCapacity`,
/// `WorkerType` and `NumberOfWorkers`, as `(worker_type, number_of_workers,
/// max_capacity)`.
///
/// The service fills a concrete capacity in rather than leaving a job no runner could
/// size: the figure is the one `CreateJob$MaxCapacity` documents for the job's COMMAND
/// ([`DEFAULT_SPARK_DPUS`] for a Spark batch or streaming job,
/// [`DEFAULT_PYTHON_SHELL_DPUS`] for a Python shell job), and from
/// [`MIN_WORKER_TYPE_GLUE_VERSION`] on a Spark job's figure is expressed as the worker
/// configuration that version takes ([`DEFAULT_SPARK_WORKER_TYPE`]).
///
/// A command this service documents no default capacity for — a Ray job, whose published
/// worker configuration this emulator would have to invent — is left with none, so
/// nothing is reported that the service does not state.
pub fn default_capacity(
    command: &JobCommand,
    glue_version: &str,
) -> (Option<String>, Option<i32>, Option<f64>) {
    if expresses_capacity_as_workers(command, glue_version) {
        return (
            Some(DEFAULT_SPARK_WORKER_TYPE.to_string()),
            Some(DEFAULT_SPARK_WORKERS),
            dpu_per_worker(DEFAULT_SPARK_WORKER_TYPE)
                .map(|per_worker| per_worker * f64::from(DEFAULT_SPARK_WORKERS)),
        );
    }
    match command.name.as_deref() {
        Some(SPARK_ETL_COMMAND) | Some(SPARK_STREAMING_COMMAND) => {
            (None, None, Some(DEFAULT_SPARK_DPUS))
        }
        Some(PYTHON_SHELL_COMMAND) => (None, None, Some(DEFAULT_PYTHON_SHELL_DPUS)),
        _ => (None, None, None),
    }
}

/// Whether the capacity of a job of this command and Glue version IS a worker
/// configuration rather than a DPU figure: a Spark batch or streaming job from
/// [`MIN_WORKER_TYPE_GLUE_VERSION`] on, by the sentence quoted on
/// [`DEFAULT_SPARK_WORKER_TYPE`] ("For Glue version 2.0 or later jobs, you cannot specify a
/// `Maximum capacity`. Instead, you should specify a `Worker type` and the `Number of
/// workers`").
fn expresses_capacity_as_workers(command: &JobCommand, glue_version: &str) -> bool {
    let spark = matches!(
        command.name.as_deref(),
        Some(SPARK_ETL_COMMAND) | Some(SPARK_STREAMING_COMMAND)
    );
    spark
        && glue_version
            .parse::<f64>()
            .is_ok_and(|version| version >= MIN_WORKER_TYPE_GLUE_VERSION)
}

/// The worker configuration `dpus` amounts to on a job whose capacity is expressed as
/// workers: that many [`DEFAULT_SPARK_WORKER_TYPE`] workers, since one of them "maps to 1
/// DPU" (`CreateJob$WorkerType`) — the same reading [`default_capacity`] gives the
/// documented default of [`DEFAULT_SPARK_DPUS`] DPUs.
///
/// `None` when the capacity of such a job is a DPU figure rather than a worker
/// configuration ([`expresses_capacity_as_workers`]), and when the figure is not a whole
/// number of those workers — a Python shell job's 0.0625 DPU is no worker count.
fn workers_for_dpus(
    command: &JobCommand,
    glue_version: &str,
    dpus: f64,
) -> Option<(&'static str, i32)> {
    if !expresses_capacity_as_workers(command, glue_version) {
        return None;
    }
    let workers = dpus / dpu_per_worker(DEFAULT_SPARK_WORKER_TYPE)?;
    if workers.fract() != 0.0 || !(1.0..=f64::from(i32::MAX)).contains(&workers) {
        return None;
    }
    Some((DEFAULT_SPARK_WORKER_TYPE, workers as i32))
}

/// The DPUs one worker of `worker_type` maps to, as `CreateJob$WorkerType` documents
/// each predefined worker ("For the `G.1X` worker type, each worker maps to 1 DPU", "…
/// `G.2X` … 2 DPU", "… `G.4X` … 4 DPU", "… `G.8X` … 8 DPU", "… `G.025X` … 0.25 DPU",
/// "… `Z.2X` … 2 M-DPU").
///
/// `None` for anything the model gives no per-worker DPU figure for — the `Standard`
/// worker type among them — so no capacity is derived where the service documents none.
pub fn dpu_per_worker(worker_type: &str) -> Option<f64> {
    match worker_type {
        "G.025X" => Some(0.25),
        "G.1X" => Some(1.0),
        "G.2X" | "Z.2X" => Some(2.0),
        "G.4X" => Some(4.0),
        "G.8X" => Some(8.0),
        _ => None,
    }
}

/// The `Timeout` a job created without one carries, which depends on its Glue version
/// (see [`DEFAULT_TIMEOUT_MINUTES_THROUGH_GLUE_4`]). The major version is the leading
/// integer of the `GlueVersion` string (`^((\w+\.)+\w+|auto)$`); a version whose major
/// part is not a number — the literal `auto` among them — is treated as the current
/// default, which is what an absent `GlueVersion` resolves to.
pub fn default_timeout_minutes(glue_version: &str) -> i32 {
    let major = glue_version
        .split('.')
        .next()
        .and_then(|major| major.parse::<u32>().ok())
        .unwrap_or(FIRST_GLUE_MAJOR_VERSION_WITH_SHORT_DEFAULT_TIMEOUT);
    if major >= FIRST_GLUE_MAJOR_VERSION_WITH_SHORT_DEFAULT_TIMEOUT {
        DEFAULT_TIMEOUT_MINUTES_FROM_GLUE_5
    } else {
        DEFAULT_TIMEOUT_MINUTES_THROUGH_GLUE_4
    }
}

/// A stored `Timeout` in MINUTES as a duration, held inside the range the member it was
/// stored from allows: at least one minute (a Glue `Timeout` member's `@range(min: 1)`) and
/// at most `ceiling_minutes`, so a stored value outside that range bounds nothing.
///
/// ONE conversion, shared by every budget this service holds in minutes (a job run's script
/// budget, [`job_script_budget`], and a machine learning task run's resource budget,
/// [`ml_task_run_budget`]), so two callers cannot disagree about what a minute is or about
/// what a value outside the range means. A member the model publishes no maximum for passes
/// `i32::MAX` as the ceiling.
#[must_use]
pub fn timeout_minutes_as_duration(timeout_minutes: i32, ceiling_minutes: i32) -> Duration {
    let minutes = timeout_minutes.clamp(1, ceiling_minutes.max(1));
    Duration::from_secs(u64::from(minutes.unsigned_abs()) * 60)
}

/// A stored job definition, plus the runs `StartJobRun` has started of it.
///
/// Every member of the modelled `Job` shape a create can fill is held here, so a later
/// `GetJob` reports what the create stored and nothing else — the members only a RUN
/// produces live on [`JobRunEntry`], in [`JobEntry::runs`], and `ProfileName` is not a
/// `CreateJob` member, so a created job carries none.
#[derive(Debug, Clone)]
pub struct JobEntry {
    /// The job's name, which is also its key in [`ComAmazonawsGlueAwsglueState::jobs`].
    pub name: String,
    /// One of the modelled `JobMode` values; [`DEFAULT_JOB_MODE`] when the create
    /// named none.
    pub job_mode: String,
    /// Whether this job's runs are considered for queueing;
    /// [`DEFAULT_JOB_RUN_QUEUING_ENABLED`] when the definition named nothing.
    pub job_run_queuing_enabled: bool,
    pub description: Option<String>,
    pub log_uri: Option<String>,
    pub role: String,
    /// Always stored, because the service documents a default concurrency
    /// ([`DEFAULT_MAX_CONCURRENT_RUNS`]) rather than "no execution property".
    pub execution_property: ExecutionProperty,
    pub command: JobCommand,
    pub default_arguments: Option<HashMap<String, String>>,
    pub non_overridable_arguments: Option<HashMap<String, String>>,
    pub connections: Option<ConnectionsList>,
    pub max_retries: i32,
    /// The job's capacity in DPUs: what the create named, else what its worker
    /// configuration maps to, else the documented default for its command and Glue
    /// version (see [`capacity_members`]). `None` only for a command this service
    /// publishes no default capacity for.
    pub max_capacity: Option<f64>,
    /// The job timeout in minutes: what the create named, else the documented default
    /// for its Glue version.
    pub timeout: i32,
    pub worker_type: Option<String>,
    pub number_of_workers: Option<i32>,
    pub security_configuration: Option<String>,
    pub notification_property: Option<NotificationProperty>,
    /// [`DEFAULT_GLUE_VERSION`] when the create named none.
    pub glue_version: String,
    pub code_gen_configuration_nodes: Option<HashMap<String, CodeGenConfigurationNode>>,
    pub execution_class: Option<String>,
    pub source_control_details: Option<SourceControlDetails>,
    pub maintenance_window: Option<String>,
    /// Server-set, written once at create so every later read reports the same instant.
    pub created_on: SystemTime,
    /// Server-set; moves with every write to this job.
    pub last_modified_on: SystemTime,
    /// The request's `Tags`, which are not part of the `Job` shape — they are read back
    /// through the tagging operations.
    pub tags: HashMap<String, String>,
    /// The runs of this job definition, oldest first, as `StartJobRun` appended them.
    ///
    /// They live on the job rather than in a store-wide map because every operation that
    /// addresses a run names its job as well (`GetJobRun`/`GetJobRuns`/`BatchStopJobRun`
    /// all take `JobName`), so a run is reclaimed with the definition it belongs to.
    pub runs: Vec<JobRunEntry>,
    /// This job's BOOKMARK — "a point that a job can resume processing"
    /// (`JobBookmarkEntry`) — or `None` while the job has none.
    ///
    /// A bookmark is state a RUN leaves behind, so a job definition nothing has run yet
    /// has none and every operation that addresses one (`GetJobBookmark`,
    /// `ResetJobBookmark`) answers that job with a miss. It lives on the job rather than
    /// beside it because both operations address it by `JobName` alone, so the bookmark is
    /// reclaimed with the definition it belongs to.
    pub bookmark: Option<JobBookmarkState>,
    /// The auto-upgrade ASSESSMENTS of this definition, oldest first: the one that is
    /// OBSERVING the job while it sits on the automatic release channel, and the ones earlier
    /// writes ended ([`super::job_upgrade_analysis`]).
    ///
    /// They live on the job because every operation that addresses one names the job as well
    /// (`GetJobUpgradeAnalysis`/`StopJobUpgradeAnalysis` both take `JobName`), so an analysis
    /// is reclaimed with the definition it observes.
    pub upgrade_analyses: Vec<JobUpgradeAnalysis>,
    /// The release this definition was on when the write that put it on the channel was made,
    /// which the assessment that write began reports as the version it came from
    /// (`AutoUpgradeMetadata$SourceVersion`) and which such a definition keeps RUNNING on until
    /// an upgrade has been carried out ([`JobEntry::current_glue_version`]); `None` for a
    /// definition created on the channel.
    pub upgrade_analysis_source_version: Option<String>,
}

/// The bookmark of one job: the point a further run of it would resume processing from.
///
/// The members are `JobBookmarkEntry`'s own, minus the job name, which is the key this is
/// stored under ([`JobEntry::bookmark`]).
#[derive(Debug, Clone, Default)]
pub struct JobBookmarkState {
    /// "The version of the job" the bookmark is of: advanced by every write of this bookmark —
    /// each run of the job that the bookmark tracks, and each reset — so the version a read
    /// reports is the number of points this job's bookmark has been through.
    pub version: i32,
    /// "The run ID number": how many runs of the job have written into this bookmark.
    pub run: i32,
    /// "The attempt ID number" of the run that last wrote the bookmark.
    pub attempt: i32,
    /// "The unique run identifier associated with the previous job run".
    pub previous_run_id: Option<String>,
    /// "The run ID number" of the run that last wrote the bookmark, as that run's `Id`.
    pub run_id: Option<String>,
    /// "The bookmark itself" — the position a resumed run reads from — and `None` for a
    /// bookmark no run has written a position into, which is the state a reset leaves.
    ///
    /// A position is written by the COMMIT of a run whose script ran with the bookmark
    /// enabled ([`Self::record_commit`]), so a job whose runs never committed one has none.
    pub job_bookmark: Option<String>,
}

impl JobBookmarkState {
    /// The bookmark version a job's first run writes. Every further write of the bookmark
    /// advances it, so a read reports as many versions as the bookmark has been written.
    pub const FIRST_VERSION: i32 = 1;

    /// Record that `run_id` ran: the bookmark advances to that run, keeping the run it
    /// followed as its `PreviousRunId`.
    ///
    /// Called by the only thing that writes a bookmark, the START of a run — whether a
    /// caller started it or the job's retry policy owed it — so a bookmark never moves
    /// because something was read, only because a further run of the job began.
    ///
    /// RECORDED: the two counters move TOGETHER. A run of the job advances the run number and
    /// the version alike, so a job whose second tracked run has begun reads back under the
    /// second version at the second run — the version is the point the bookmark has reached
    /// rather than a generation only a reset begins.
    pub fn record_run(&mut self, run_id: &str, attempt: i32) {
        self.previous_run_id = self.run_id.take();
        self.run_id = Some(run_id.to_string());
        self.attempt = attempt;
        self.run = self.run.saturating_add(1);
        self.version = self
            .version
            .saturating_add(1)
            .max(Self::FIRST_VERSION);
    }

    /// Record the position a run's own COMMIT left: "The bookmark itself" — the point a
    /// further run of the job resumes processing from.
    ///
    /// "Glue tracks data that has already been processed during a previous run of an ETL job
    /// by persisting state information from the job run", and `job.commit()` is what writes
    /// it — so this is called for a run whose script committed, with the position that run's
    /// own reads reached ([`super::job_script`]). A run that committed nothing leaves the
    /// position where it is, and a reset is what drops it ([`Self::reset`]).
    ///
    /// RECORDED: a commit is a WRITE of the bookmark, so it advances the two counters the way
    /// every other write does — the start of a tracked run records the run, and the commit that
    /// run's script leaves records the point it reached, so a job whose one tracked run has
    /// committed reads back at the second run under the second version. The run the bookmark
    /// names does not change: the same run wrote both.
    pub fn record_commit(&mut self, position: String) {
        self.job_bookmark = Some(position);
        self.run = self.run.saturating_add(1);
        self.version = self
            .version
            .saturating_add(1)
            .max(Self::FIRST_VERSION);
    }

    /// Reset this bookmark: "Resets a bookmark entry" (`ResetJobBookmark`), so the
    /// position a further run would resume from is dropped and the next version of the
    /// bookmark begins.
    ///
    /// The entry a reset leaves reports an EMPTY position rather than none: the reset wrote
    /// the position, and what it wrote holds nothing, so a further run resumes from nothing
    /// and reads its whole source again. A bookmark no run has written a position into at all
    /// still reports none ([`Self::record_commit`] is the only thing that writes one).
    ///
    /// RECORDED: the run counter is MONOTONIC across a reset rather than rewound — the reset
    /// advances it, so the entry it answers reports a run number past the last run's and no
    /// two writes of a job's bookmark are reported under the same count.
    pub fn reset(&mut self) {
        self.version = self.version.saturating_add(1);
        self.run = self.run.saturating_add(1);
        self.attempt = 0;
        self.previous_run_id = None;
        self.run_id = None;
        self.job_bookmark = Some(String::new());
    }

    /// This bookmark in the `JobBookmarkEntry` shape every operation that answers one
    /// reports it in, attributed to the job it belongs to.
    pub fn to_job_bookmark_entry(&self, job_name: &str) -> JobBookmarkEntry {
        JobBookmarkEntry {
            job_name: Some(job_name.to_string()),
            version: self.version,
            run: self.run,
            attempt: self.attempt,
            previous_run_id: self.previous_run_id.clone(),
            run_id: self.run_id.clone(),
            job_bookmark: self.job_bookmark.clone(),
        }
    }
}

/// One source control configuration laid OVER another: each coordinate `named` carries,
/// falling back to the one `stored` carries for every coordinate it does not.
///
/// This is how a synchronizing call's repository information meets the configuration the job
/// already holds ([`JobEntry::synchronize_source_control`]): the call's own coordinates say
/// where the synchronization ran, and the rest of the configuration survives it.
pub fn source_control_details_over(
    stored: Option<&SourceControlDetails>,
    named: &SourceControlDetails,
) -> SourceControlDetails {
    let stored = stored.cloned().unwrap_or_default();
    SourceControlDetails {
        provider: named.provider.clone().or(stored.provider),
        repository: named.repository.clone().or(stored.repository),
        owner: named.owner.clone().or(stored.owner),
        branch: named.branch.clone().or(stored.branch),
        folder: named.folder.clone().or(stored.folder),
        last_commit_id: named.last_commit_id.clone().or(stored.last_commit_id),
        auth_strategy: named.auth_strategy.clone().or(stored.auth_strategy),
        auth_token: named.auth_token.clone().or(stored.auth_token),
        // The instant of the last SYNCHRONIZATION, which a call's own coordinates never carry:
        // the synchronization that is running stamps it afterwards
        // ([`JobEntry::synchronize_source_control`]), so the one the job already carries
        // survives a call that laid other coordinates over it.
        last_sync_timestamp: named
            .last_sync_timestamp
            .clone()
            .or(stored.last_sync_timestamp),
    }
}

impl JobEntry {
    /// Build a stored job from a `CreateJob` request plus the members the SERVICE
    /// fills: the documented defaults for an absent `JobMode`, `GlueVersion`,
    /// `ExecutionProperty`, `Timeout` and worker/capacity configuration
    /// ([`capacity_members`]), and the create instant.
    pub fn from_create_input(input: &CreateJobInput, now: SystemTime) -> Self {
        let glue_version = input
            .glue_version
            .clone()
            .unwrap_or_else(|| DEFAULT_GLUE_VERSION.to_string());
        let max_concurrent_runs = max_concurrent_runs_of(input.execution_property.as_ref());
        // The `Command` is stored with the members the service fills in added inside the
        // structure the caller supplied ([`stored_command`]), under the Glue version THIS
        // REQUEST stated — and under none where it stated none, which is what makes such a
        // definition carry the historical Python version.
        let command = stored_command(&input.command, input.glue_version.as_deref());
        let (worker_type, number_of_workers, max_capacity) = capacity_members(
            input.max_capacity,
            input.allocated_capacity,
            input.worker_type.as_deref(),
            input.number_of_workers,
            &command,
            &glue_version,
        );
        let mut entry = Self {
            name: input.name.clone(),
            job_mode: input
                .job_mode
                .clone()
                .unwrap_or_else(|| DEFAULT_JOB_MODE.to_string()),
            job_run_queuing_enabled: input
                .job_run_queuing_enabled
                .unwrap_or(DEFAULT_JOB_RUN_QUEUING_ENABLED),
            description: input.description.clone(),
            log_uri: input.log_uri.clone(),
            role: input.role.clone(),
            execution_property: ExecutionProperty {
                max_concurrent_runs,
            },
            command,
            default_arguments: input.default_arguments.clone(),
            non_overridable_arguments: input.non_overridable_arguments.clone(),
            connections: input.connections.clone(),
            max_retries: input.max_retries,
            max_capacity,
            timeout: input
                .timeout
                .unwrap_or_else(|| default_timeout_minutes(&glue_version)),
            worker_type,
            number_of_workers,
            security_configuration: input.security_configuration.clone(),
            notification_property: input.notification_property.clone(),
            glue_version,
            code_gen_configuration_nodes: input.code_gen_configuration_nodes.clone(),
            execution_class: input.execution_class.clone(),
            source_control_details: input.source_control_details.clone(),
            maintenance_window: input.maintenance_window.clone(),
            created_on: now,
            last_modified_on: now,
            tags: input.tags.clone().unwrap_or_default(),
            // A job definition has no runs until `StartJobRun` starts one.
            runs: Vec::new(),
            // And no bookmark until one of those runs writes it.
            bookmark: None,
            // A create found the definition on no release at all, so it owes no auto-upgrade
            // assessment: there is no upgrade for one to be of
            // ([`JobEntry::reconcile_upgrade_analysis`]).
            upgrade_analyses: Vec::new(),
            upgrade_analysis_source_version: None,
        };
        // The relation between a definition and its assessment is reconciled in ONE place, so a
        // create leaves the same relation an update does: this create found the definition on no
        // pinned release, so nothing assesses it, whichever release it was created on.
        entry.reconcile_upgrade_analysis(None, now);
        entry
    }

    /// Overwrite this job definition with the one an `UpdateJob` request submits.
    ///
    /// "The previous job definition is completely overwritten by this information"
    /// (`UpdateJob`), and "unspecified configuration is removed or reset to default
    /// values" (`UpdateJobRequest$JobUpdate`) — so every member of the stored definition
    /// the submitted `JobUpdate` can carry is taken from it, absent or not, and the
    /// members the SERVICE fills are re-derived from the submitted definition exactly as
    /// [`JobEntry::from_create_input`] derives them for a create. The exceptions are the
    /// four fields `JobUpdate` has no member for — the job's name, its create instant,
    /// its tags (read back through the tagging operations) and the runs `StartJobRun`
    /// already started of it — and `GlueVersion`, which "retains the value from the
    /// existing job definition" when the update names none (`JobUpdate$GlueVersion`).
    ///
    /// A submitted definition naming no `Role` or no `Command` is refused by the
    /// operation before it reaches here, since `JobUpdate` documents both as required.
    pub fn apply_update(&mut self, update: &JobUpdate, now: SystemTime) {
        let glue_version = update
            .glue_version
            .clone()
            .unwrap_or_else(|| self.glue_version.clone());
        let max_concurrent_runs = max_concurrent_runs_of(update.execution_property.as_ref());
        // The command the update submitted, stored with the members the service fills in
        // ([`stored_command`]) under the Glue version THE UPDATED DEFINITION IS LEFT ON —
        // the one this request states, and the one the definition retains where it states
        // none ("retains the value from the existing job definition",
        // `JobUpdate$GlueVersion`), since that is the runtime the job it writes will run on.
        let command = stored_command(
            &update.command.clone().unwrap_or_default(),
            Some(glue_version.as_str()),
        );
        let (worker_type, number_of_workers, max_capacity) = capacity_members(
            update.max_capacity,
            update.allocated_capacity,
            update.worker_type.as_deref(),
            update.number_of_workers,
            &command,
            &glue_version,
        );
        // Carried over rather than overwritten; moved out so the whole record below is
        // rebuilt, which is what makes "completely overwritten" exhaustive.
        let name = std::mem::take(&mut self.name);
        let created_on = self.created_on;
        let tags = std::mem::take(&mut self.tags);
        let runs = std::mem::take(&mut self.runs);
        // Carried over for the same reason as the runs: `JobUpdate` has no member for the
        // bookmark, and an update of the definition does not undo the runs that wrote it.
        let bookmark = self.bookmark.take();
        // And carried over for the same reason: `JobUpdate` has no member for the auto-upgrade
        // assessments either. Which of them is still OBSERVING follows the release this update
        // leaves the definition on, which is reconciled once the record is written below.
        let upgrade_analyses = ::std::mem::take(&mut self.upgrade_analyses);
        let upgrade_analysis_source_version = self.upgrade_analysis_source_version.take();
        let was_on = ::std::mem::take(&mut self.glue_version);
        *self = Self {
            name,
            job_mode: update
                .job_mode
                .clone()
                .unwrap_or_else(|| DEFAULT_JOB_MODE.to_string()),
            job_run_queuing_enabled: update
                .job_run_queuing_enabled
                .unwrap_or(DEFAULT_JOB_RUN_QUEUING_ENABLED),
            description: update.description.clone(),
            log_uri: update.log_uri.clone(),
            role: update.role.clone().unwrap_or_default(),
            execution_property: ExecutionProperty {
                max_concurrent_runs,
            },
            command,
            default_arguments: update.default_arguments.clone(),
            non_overridable_arguments: update.non_overridable_arguments.clone(),
            connections: update.connections.clone(),
            max_retries: update.max_retries,
            max_capacity,
            timeout: update
                .timeout
                .unwrap_or_else(|| default_timeout_minutes(&glue_version)),
            worker_type,
            number_of_workers,
            security_configuration: update.security_configuration.clone(),
            notification_property: update.notification_property.clone(),
            glue_version,
            code_gen_configuration_nodes: update.code_gen_configuration_nodes.clone(),
            execution_class: update.execution_class.clone(),
            source_control_details: update.source_control_details.clone(),
            maintenance_window: update.maintenance_window.clone(),
            created_on,
            last_modified_on: now,
            tags,
            runs,
            bookmark,
            upgrade_analyses,
            upgrade_analysis_source_version,
        };
        // "Set `GlueVersion` to `auto` to turn on automatic version upgrades for the job": an
        // update that pins a concrete release ENDS the assessment that was observing this job,
        // one that leaves it on the channel keeps the assessment it has, and one that puts it
        // back on the channel begins another — naming the release the definition was on before
        // this write as the version it came from.
        self.reconcile_upgrade_analysis(Some(&was_on), now);
    }

    /// The source control configuration this job is left carrying after a synchronization
    /// between it and a remote repository, and the instant that synchronization wrote the
    /// definition.
    ///
    /// A synchronizing call "supports optional parameters which take in the repository
    /// information" (`UpdateJobFromSourceControl`), so each coordinate the call named states
    /// the repository the synchronization ran against and every coordinate it left out keeps
    /// what this job's own `SourceControlDetails` already named — a job configured with a
    /// repository once is synchronized again by naming nothing but the job.
    ///
    /// The call also leaves WHEN it ran on the configuration (`LastSyncTimestamp`): a
    /// synchronization is the moment the job and its repository were brought into agreement, so
    /// the instant is the service's own record of this call and every later read of the job
    /// reports it, until a further synchronization replaces it. Both directions record it here,
    /// so a push and a pull cannot disagree about what the member means. The member is one the
    /// published wire model does not declare, and the service reports it as a STRING of whole
    /// milliseconds since the epoch ([`to_instant_string`]) rather than as the epoch-seconds
    /// number a modelled `Timestamp` serialises to, so a client that reads it with the type the
    /// service answers parses what it is handed.
    pub fn synchronize_source_control(&mut self, named: &SourceControlDetails, now: SystemTime) {
        let mut synchronized =
            source_control_details_over(self.source_control_details.as_ref(), named);
        synchronized.last_sync_timestamp = Some(to_instant_string(now));
        self.source_control_details = Some(synchronized);
        self.last_modified_on = now;
    }

    /// The maximum number of this job's runs that may be in flight at once:
    /// `ExecutionProperty$MaxConcurrentRuns`, held at the documented minimum of one
    /// ([`DEFAULT_MAX_CONCURRENT_RUNS`]) so a stored zero cannot make the job unrunnable.
    pub fn max_concurrent_runs(&self) -> i32 {
        self.execution_property
            .max_concurrent_runs
            .max(DEFAULT_MAX_CONCURRENT_RUNS)
    }

    /// Give every run of this job the state the CLOCK already owed it at `now`.
    ///
    /// This is the one write a reporting operation performs: a run's next state was due
    /// at [`JobRunEntry::settles_at`] whether or not anybody called, so materialising it
    /// on read reports the state the clock had already reached. It never moves a run
    /// because something was read.
    pub fn settle_due_runs(&mut self, now: SystemTime) {
        for run in &mut self.runs {
            run.settle_if_due(now);
        }
        self.begin_queued_runs(now);
    }

    /// Begin as many of this job's QUEUED runs as its concurrency now admits.
    ///
    /// "A value of true means job run queuing is enabled for the job run"
    /// (`StartJobRun$JobRunQueuingEnabled`): a start of such a run that would exceed
    /// `ExecutionProperty$MaxConcurrentRuns` is recorded WAITING rather than refused, and the
    /// run begins when a slot frees. The slot freed the instant the run occupying it came to
    /// rest, whether or not anybody called, so this materialises a transition the CLOCK had
    /// already made due — it is called from [`JobEntry::settle_due_runs`], right after the
    /// states that freed the slot, and never because something was read.
    ///
    /// Oldest first, because a queue is served in the order it was joined, and bounded by the
    /// runs one job holds ([`MAX_RUNS_PER_JOB`]). Each run begins at the instant the slot it
    /// waited for FREED — the instant the run occupying it finished, read off that run — rather
    /// than at the instant somebody called, so a queued run's own span does not depend on when
    /// it was polled; `now` bounds that instant, because nothing begins in the future.
    pub fn begin_queued_runs(&mut self, now: SystemTime) {
        let allowed = usize::try_from(self.max_concurrent_runs()).unwrap_or(usize::MAX);
        // When the slot last freed: the latest instant one of this job's runs finished at, and
        // `now` for a job none of whose runs has.
        let freed = self
            .runs
            .iter()
            .filter_map(|run| run.completed_on)
            .max()
            .unwrap_or(now)
            .min(now);
        while self.runs_in_flight() < allowed {
            let Some(queued) = self
                .runs
                .iter_mut()
                .find(|run| run.state == JOB_RUN_STATE_WAITING)
            else {
                return;
            };
            queued.begin_queued_run(freed);
        }
    }

    /// CLAIM the one script execution a run of this job is still owed, and answer which run
    /// it was — oldest first, or `None` when every run of this job has been performed.
    ///
    /// A run begins owing one execution of its job's script
    /// ([`JobRunEntry::awaiting_script`]), so this is what the execution path asks for to
    /// find the work the service already owes ([`super::perform_owed_job_runs`]). The claim
    /// is taken HERE, under the store's guard, and the script then runs without it — so two
    /// calls that find the same run owed its script cannot both run it, and the run's effects
    /// happen once. A claim whose execution never happened is given back
    /// ([`JobEntry::release_script_claim`]), so nothing is left owed by nobody. The walk is
    /// bounded by the runs one job holds ([`MAX_RUNS_PER_JOB`]).
    pub fn claim_run_awaiting_script(&mut self) -> Option<String> {
        let run = self
            .runs
            .iter_mut()
            // A run that is QUEUED has not begun: its script is owed from the instant it
            // begins, not from the instant it joined the queue.
            .find(|run| run.awaiting_script && run.state != JOB_RUN_STATE_WAITING)?;
        run.awaiting_script = false;
        Some(run.id.clone())
    }

    /// Give back the claim on the run `run_id`'s script execution, for a claim nothing ran.
    ///
    /// The run owes its script an execution again, so a later call performs it rather than
    /// this emulator reporting an outcome no execution produced. A run that has come to rest
    /// in the meantime owes nothing.
    pub fn release_script_claim(&mut self, run_id: &str) {
        if let Some(run) = self.run_mut(run_id) {
            if !run.is_terminal() && run.settles_to != JOB_RUN_STATE_STOPPED {
                run.awaiting_script = true;
            }
        }
    }

    /// Record the next ATTEMPT every run of this job that FAILED leaves owed.
    ///
    /// "The maximum number of times to retry this job after a JobRun fails"
    /// (`Job$MaxRetries`) is a policy of the JOB, so the SERVICE — not the caller — runs the
    /// next attempt of a run that ended in the failure state while the job still has retry
    /// budget: a further run of the same job under the same configuration, carrying the next
    /// `Attempt` and naming the attempt it retries in its `PreviousRunId`
    /// ([`JobRunEntry::retry`]). Like any other run that attempt owes its job's script ONE
    /// execution, which the execution path performs for it
    /// ([`super::perform_owed_job_runs`]) — so what an attempt comes to rest in is what its
    /// OWN execution came to and not what the attempt it retries came to.
    ///
    /// A retry is owed only by a run that has COME TO REST in the failure state, so the
    /// chain advances one attempt per span the clock owes: a caller polling it observes each
    /// attempt in flight before the next one exists, and a run a submitted stop brought to
    /// rest — which failed at nothing — buys no attempt at all. A run another attempt
    /// already retries is retried by nothing further, so a chain never forks and the chain
    /// one start begins is one original attempt plus at most `MaxRetries` further runs.
    pub fn record_owed_attempts(&mut self) {
        if self.max_retries <= 0 {
            return;
        }
        let retried: BTreeSet<&str> = self
            .runs
            .iter()
            .filter_map(|run| run.previous_run_id.as_deref())
            .collect();
        let recorded: Vec<JobRunEntry> = self
            .runs
            .iter()
            .filter(|run| {
                run.state == JOB_RUN_STATE_FAILED
                    && run.attempt < self.max_retries
                    && !retried.contains(run.id.as_str())
            })
            .map(|failed| failed.retry(new_job_run_id()))
            .collect();
        for attempt in recorded {
            self.record_run(attempt);
        }
    }

    /// The stored run with this `Id`, or `None` when this job has no such run.
    pub fn run(&self, run_id: &str) -> Option<&JobRunEntry> {
        self.runs.iter().find(|run| run.id == run_id)
    }

    /// The same run, to write to: what an operation that moves one run of this job
    /// (`BatchStopJobRun`) addresses it through.
    pub fn run_mut(&mut self, run_id: &str) -> Option<&mut JobRunEntry> {
        self.runs.iter_mut().find(|run| run.id == run_id)
    }

    /// How many of this job's runs have not finished.
    ///
    /// Call [`JobEntry::settle_due_runs`] first, or a run the clock has already finished
    /// still counts as in flight.
    ///
    /// A run this job has QUEUED is NOT in flight: it occupies no slot of the job's
    /// concurrency — that is what being queued means — so it neither counts against the
    /// ceiling nor keeps itself from beginning.
    pub fn runs_in_flight(&self) -> usize {
        self.runs.iter().filter(|run| run.is_in_flight()).count()
    }

    /// Append a run, keeping at most [`MAX_RUNS_PER_JOB`] of them.
    ///
    /// This is also where the job's BOOKMARK is written: a bookmark is the point a job
    /// resumes processing at, which a run is what establishes — so the first run of a job
    /// gives it one ([`JobBookmarkState::record_run`]) and every later run advances it,
    /// including an attempt the job's retry policy owed ([`JobEntry::record_owed_attempts`]),
    /// which is a further run of the job and not a re-read of an earlier one. Nothing else
    /// writes it except a reset, so a bookmark never moves because something was read.
    pub fn record_run(&mut self, run: JobRunEntry) {
        self.bookmark
            .get_or_insert_with(JobBookmarkState::default)
            .record_run(&run.id, run.attempt);
        self.runs.push(run);
        if self.runs.len() > MAX_RUNS_PER_JOB {
            let overflow = self.runs.len() - MAX_RUNS_PER_JOB;
            self.runs.drain(..overflow);
        }
    }

    /// Whether this stored job definition is the one `input` asks to create.
    ///
    /// "It must be unique in your account" (`CreateJobRequest$Name`), so the name is what
    /// a create reuses when it submits a definition under one already taken: such a create
    /// is a RETRY of the create that stored this record — which the create answers with
    /// the stored name, writing nothing — only when it asks for the very same job, and
    /// otherwise it has associated one identifier with two different
    /// records — which is what the operation's `IdempotentParameterMismatchException`
    /// ("the same unique identifier was associated with two different records") states.
    ///
    /// The comparison is over the job DEFINITION, which is the modelled `Job` shape a read
    /// of this record reports. `Tags` are no part of that shape: they are a separately
    /// addressed surface (`TagResource`/`UntagResource`/`GetTags`) that `CreateJob` merely
    /// accepts alongside the definition, so a retry sending other tags — or, as a
    /// retrying client's narrower request does, none at all — still asks for the same job.
    ///
    /// The definition is compared as the JSON this service's own codec renders for it
    /// rather than member by member: the definition carries the `CodeGenConfigurationNodes`
    /// ETL graph, whose modelled
    /// shapes derive no equality and hold `HashMap` members whose iteration order comes
    /// from a per-process hash seed, so neither `Debug` nor the rendered bytes of two equal
    /// graphs match while `serde_json::Value`'s own equality compares objects member by
    /// member whichever map backs them. The two SERVER-set instants are not part of the
    /// submitted definition, so the candidate is built carrying this record's own.
    ///
    /// A definition the codec cannot render is not shown to be this one, so such a create
    /// is answered as the mismatch it cannot be told apart from rather than as a retry
    /// that would drop what it sent behind a refusal.
    pub fn matches_create_input(&self, input: &CreateJobInput) -> bool {
        let mut candidate = Self::from_create_input(input, self.created_on);
        candidate.last_modified_on = self.last_modified_on;
        // The auto-upgrade assessment is no part of the submitted definition: it is the
        // SERVICE's own record of a job on the automatic release channel, carrying a
        // server-minted `AnalysisId`, so a retry that submits the very same definition is
        // compared against the assessment this record already carries rather than against the
        // fresh one building the candidate began.
        candidate.upgrade_analyses = self.upgrade_analyses.clone();
        candidate
            .upgrade_analysis_source_version
            .clone_from(&self.upgrade_analysis_source_version);
        match (
            rendered_shape(&Job::SCHEMA, &self.to_job()),
            rendered_shape(&Job::SCHEMA, &candidate.to_job()),
        ) {
            (Some(stored), Some(requested)) => stored == requested,
            _ => false,
        }
    }

    /// Rebuild the modelled `Job` output shape from what is stored.
    pub fn to_job(&self) -> Job {
        Job {
            name: Some(self.name.clone()),
            job_mode: Some(self.job_mode.clone()),
            job_run_queuing_enabled: Some(self.job_run_queuing_enabled),
            description: self.description.clone(),
            log_uri: self.log_uri.clone(),
            role: Some(self.role.clone()),
            created_on: Some(to_date_time(self.created_on)),
            last_modified_on: Some(to_date_time(self.last_modified_on)),
            execution_property: Some(self.execution_property.clone()),
            command: Some(self.command.clone()),
            default_arguments: self.default_arguments.clone(),
            non_overridable_arguments: self.non_overridable_arguments.clone(),
            connections: self.connections.clone(),
            max_retries: self.max_retries,
            // `AllocatedCapacity` is the same quantity as `MaxCapacity` — "This field
            // is deprecated. Use MaxCapacity instead" — so it reports the same number
            // of whole DPUs rather than a second, disagreeing figure. A job with no
            // capacity figure reports the model's own default of 0.
            allocated_capacity: self.max_capacity.map_or(0, |capacity| capacity as i32),
            timeout: Some(self.timeout),
            max_capacity: self.max_capacity,
            worker_type: self.worker_type.clone(),
            number_of_workers: self.number_of_workers,
            security_configuration: self.security_configuration.clone(),
            notification_property: self.notification_property.clone(),
            glue_version: Some(self.glue_version.clone()),
            code_gen_configuration_nodes: self.code_gen_configuration_nodes.clone(),
            execution_class: self.execution_class.clone(),
            source_control_details: self.source_control_details.clone(),
            maintenance_window: self.maintenance_window.clone(),
            // `ProfileName` names a usage profile, which `CreateJob` cannot set.
            profile_name: None,
            // "The auto-upgrade assessment information for a job configured with
            // glueVersion=auto. This field is null when the job is not configured to auto":
            // the assessment a job ON that channel reports is the latest one of it, in
            // whatever status it has reached — `AutoUpgradeStatus` names the statuses an ended
            // assessment is in (`STOPPED`, `UPGRADE_SUCCEEDED`, `UPGRADE_FAILED`), which a job
            // could never report if the record went away with the assessment's own end — and
            // nothing at all once the definition is off the channel
            // ([`JobEntry::reported_upgrade_analysis`]).
            auto_upgrade_metadata: self
                .reported_upgrade_analysis()
                .map(JobUpgradeAnalysis::to_auto_upgrade_metadata),
            // The release this definition RUNS ON, which a definition on the automatic release
            // channel names no runtime of its own for: `auto` is the channel, and the version
            // the job is actually running is the one the assessment of its upgrade has reached
            // ([`JobEntry::current_glue_version`]). A definition pinned to a release reports
            // that release under `GlueVersion` and nothing beside it, exactly as it reports no
            // assessment.
            current_glue_version: self
                .is_on_auto_glue_version()
                .then(|| self.current_glue_version().to_string()),
        }
    }
}

/// One modelled shape as the JSON value this service's own codec renders for it.
///
/// Rendering through the codec is what makes two shapes COMPARABLE at all: the modelled
/// structures derive no equality, and several of them hold `std::collections::HashMap`
/// members (a job's `DefaultArguments`, its `CodeGenConfigurationNodes` and the options
/// inside them) whose iteration order comes from a per-process hash seed, so neither
/// `Debug` nor the rendered bytes of two equal values match. `serde_json::Value` then
/// supplies the equality: its objects compare by member, not by order, whichever map
/// backs them, and its lists keep their order, which is right for the modelled sequences.
///
/// A value the codec cannot render answers `None`, so the comparison is impossible rather
/// than false and the caller decides what to do with that.
pub(super) fn rendered_shape(
    schema: &::aws_smithy_schema::Schema,
    value: &dyn ::aws_smithy_schema::serde::SerializableStruct,
) -> Option<::serde_json::Value> {
    use ::aws_smithy_schema::serde::ShapeSerializer;

    let mut serializer = ::aws_smithy_schema_server::json::JsonShapeSerializer::new();
    if let Err(error) = serializer.write_struct(schema, value) {
        ::tracing::warn!(
            %error,
            "the JSON codec could not render a stored shape, so two definitions cannot be compared"
        );
        return None;
    }
    match ::serde_json::from_str::<::serde_json::Value>(&serializer.into_string()) {
        Ok(parsed) => Some(parsed),
        Err(error) => {
            ::tracing::warn!(
                %error,
                "the JSON this service renders for a stored shape did not parse back"
            );
            None
        }
    }
}

/// `ExecutionProperty$MaxConcurrentRuns` a submitted job definition asks for: what it
/// names, else the documented default ([`DEFAULT_MAX_CONCURRENT_RUNS`]) — which is also
/// what a property naming zero concurrent runs resolves to, since that would otherwise
/// store a job no run of which could ever start.
///
/// `CreateJob` and `UpdateJob` carry the same member with the same documentation, so
/// both resolve it here.
pub(super) fn max_concurrent_runs_of(property: Option<&ExecutionProperty>) -> i32 {
    property
        .map(|property| property.max_concurrent_runs)
        .filter(|runs| *runs > 0)
        .unwrap_or(DEFAULT_MAX_CONCURRENT_RUNS)
}

/// The capacity members a submitted job definition is STORED with, as
/// `(worker_type, number_of_workers, max_capacity)`.
///
/// What the definition named, read by [`capacity_from`] — else, when it named no capacity
/// at all, the documented default for its command and Glue version
/// ([`default_capacity`]), because the service fills those in rather than storing a job
/// with no capacity for a runner to size. A definition that named only a DPU figure, on a
/// job whose capacity IS a worker configuration, is stored with the configuration that
/// figure amounts to ([`workers_for_dpus`]), so the three members always describe ONE
/// capacity. `CreateJob` and `UpdateJob` submit the same four capacity members with the
/// same documentation, so both resolve them here.
pub(super) fn capacity_members(
    max_capacity: Option<f64>,
    allocated_capacity: i32,
    worker_type: Option<&str>,
    number_of_workers: Option<i32>,
    command: &JobCommand,
    glue_version: &str,
) -> (Option<String>, Option<i32>, Option<f64>) {
    let named = capacity_from(
        max_capacity,
        allocated_capacity,
        worker_type,
        number_of_workers,
    );
    if worker_type.is_none() && number_of_workers.is_none() {
        // Nothing named a capacity at all: the service fills in the documented default.
        let Some(dpus) = named else {
            return default_capacity(command, glue_version);
        };
        // A definition that expressed its capacity as a DPU figure, on a command and Glue
        // version whose capacity IS a worker configuration, is stored with the
        // configuration that figure amounts to, so a read reports the capacity the job
        // holds in the form that job's capacity takes.
        if let Some((derived_worker_type, workers)) = workers_for_dpus(command, glue_version, dpus)
        {
            return (
                Some(derived_worker_type.to_string()),
                Some(workers),
                Some(dpus),
            );
        }
    }
    (
        worker_type.map(str::to_string),
        number_of_workers,
        named,
    )
}

/// The capacity, in DPUs, a request asks for: `MaxCapacity` when it names one, else the
/// deprecated `AllocatedCapacity` ("This parameter is deprecated. Use MaxCapacity
/// instead", so the two are one quantity), else what the worker configuration maps to —
/// `NumberOfWorkers` workers of `WorkerType`, at the DPUs per worker [`dpu_per_worker`]
/// quotes from the model. `None` when nothing names a capacity and no worker
/// configuration the model gives a DPU figure for is named.
///
/// `CreateJob`, `UpdateJob` and `StartJobRun` carry the same four members and the same
/// documentation for each, and a session create carries three of them under that same
/// documentation, so all of them resolve capacity here.
pub(super) fn capacity_from(
    max_capacity: Option<f64>,
    allocated_capacity: i32,
    worker_type: Option<&str>,
    number_of_workers: Option<i32>,
) -> Option<f64> {
    if let Some(max_capacity) = max_capacity {
        return Some(max_capacity);
    }
    if allocated_capacity > 0 {
        return Some(f64::from(allocated_capacity));
    }
    let workers = number_of_workers.filter(|count| *count > 0)?;
    let per_worker = dpu_per_worker(worker_type?)?;
    Some(per_worker * f64::from(workers))
}

/// The `JobRunState` a run is in the instant `StartJobRun` returns, and the one the
/// clock then owes it. Both are values of the modelled `JobRunState` enum (`STARTING`,
/// `RUNNING`, `STOPPING`, `STOPPED`, `SUCCEEDED`, `FAILED`, `TIMEOUT`, `ERROR`,
/// `WAITING`, `EXPIRED`).
pub const JOB_RUN_STATE_STARTING: &str = "STARTING";
/// See [`JOB_RUN_STATE_STARTING`].
pub const JOB_RUN_STATE_FAILED: &str = "FAILED";
/// The `JobRunState` a run is in once a stop has been submitted for it, before it comes
/// to rest in [`JOB_RUN_STATE_STOPPED`]. See [`JOB_RUN_STATE_STARTING`].
pub const JOB_RUN_STATE_STOPPING: &str = "STOPPING";
/// The `JobRunState` a submitted stop brings a run to rest in. See
/// [`JOB_RUN_STATE_STARTING`].
pub const JOB_RUN_STATE_STOPPED: &str = "STOPPED";
/// The `JobRunState` of a run whose script finished without failing. See
/// [`JOB_RUN_STATE_STARTING`].
pub const JOB_RUN_STATE_SUCCEEDED: &str = "SUCCEEDED";
/// The `JobRunState` of a run that "is terminated and enters `TIMEOUT` status"
/// (`JobRun$Timeout`). See [`JOB_RUN_STATE_STARTING`].
pub const JOB_RUN_STATE_TIMEOUT: &str = "TIMEOUT";
/// The `JobRunState` of a run that ended on a service error rather than on its script.
/// See [`JOB_RUN_STATE_STARTING`].
pub const JOB_RUN_STATE_ERROR: &str = "ERROR";
/// The `JobRunState` of a run held back by job-run queuing: "when a job run is in a
/// WAITING state as a result of job run queuing" (`JobRun$StateDetail`). See
/// [`JOB_RUN_STATE_STARTING`].
pub const JOB_RUN_STATE_WAITING: &str = "WAITING";
/// The `JobRunState` of a queued run that waited past its queuing window. See
/// [`JOB_RUN_STATE_STARTING`].
pub const JOB_RUN_STATE_EXPIRED: &str = "EXPIRED";

/// `JobRun$StateDetail` of a run job-run queuing is holding back: "when a job run is in a
/// `WAITING` state as a result of job run queuing, the field has the reason why".
///
/// Whole fixed text, and the reason itself: the run is waiting because its job is already
/// running as many runs at once as `ExecutionProperty$MaxConcurrentRuns` admits. It names no
/// job, run or figure of its own — those are the members of the run the detail sits on.
pub const JOB_RUN_QUEUED_STATE_DETAIL: &str =
    "Job run is queued because the job is at its maximum number of concurrent runs.";

/// `JobRun$ErrorMessage` of a run its own `Timeout` terminated: "the maximum time that a job
/// run can consume resources before it is terminated and enters `TIMEOUT` status"
/// (`JobRun$Timeout`).
///
/// NOT recorded: the corpus pins the STATE a run past its timeout comes to rest in and not the
/// sentence it carries, so this wording is the emulator's own. The only variable part is the
/// run's OWN timeout in minutes, read off the run, so the sentence states the bound that was
/// reached rather than a value from any one recording.
#[must_use]
pub fn job_run_timed_out(timeout_minutes: i32) -> String {
    format!(
        "Job run exceeded its timeout of {timeout_minutes} minutes and was terminated."
    )
}

/// The `JobRunState` values a run never moves out of again: of the modelled enum quoted
/// on [`JOB_RUN_STATE_STARTING`], the ones that name a finished run. The other four
/// (`STARTING`, `RUNNING`, `STOPPING`, `WAITING`) each still owe a further state.
pub const TERMINAL_JOB_RUN_STATES: [&str; 6] = [
    JOB_RUN_STATE_STOPPED,
    JOB_RUN_STATE_SUCCEEDED,
    JOB_RUN_STATE_FAILED,
    JOB_RUN_STATE_TIMEOUT,
    JOB_RUN_STATE_ERROR,
    JOB_RUN_STATE_EXPIRED,
];

/// How long a run stays in each state a call or an execution put it in before the clock
/// owes it the next one: [`JOB_RUN_STATE_STARTING`] before [`JOB_RUN_STATE_RUNNING`],
/// `RUNNING` before the state the run's own execution came to, and
/// [`JOB_RUN_STATE_STOPPING`] before [`JOB_RUN_STATE_STOPPED`].
///
/// CHOSEN, not documented: Glue publishes no duration for starting, running or stopping a
/// job run, so this is the emulator's own span. It is deliberately neither zero nor
/// sub-second: a client observes a job run by POLLING it, so each state the run passes
/// through has to stand for long enough that a poll lands inside it — which is what lets a
/// caller see the run start, then run, then come to rest, and see the concurrency limit and
/// the state errors that go with each of those. The due instant is stored on the run and
/// materialised by whichever later call reads it, or by this service's own clock pump;
/// nothing sleeps for it.
pub const JOB_RUN_SETTLES_AFTER: Duration = Duration::from_secs(3);

/// The `JobRunState` a run is in while its script is being executed, before the state that
/// execution comes to. See [`JOB_RUN_STATE_STARTING`].
///
/// A run OCCUPIES this state: it is owed it one span after its start, and the state its own
/// execution came to is owed one further span after that execution answered
/// ([`JobRunEntry::record_execution`]) — so a run passes through `RUNNING` on its way to
/// rest, for at least one span and for as long as its script takes, and a client polling it
/// for progress observes it there.
pub const JOB_RUN_STATE_RUNNING: &str = "RUNNING";

/// `JobRun$Attempt` of a run that is not a retry of an earlier one: "The number of the
/// attempt to run this job", which for a first attempt is the model's own default of 0.
pub const FIRST_JOB_RUN_ATTEMPT: i32 = 0;

/// The prefix a Glue job run id carries, which is what makes an `IdString` recognisable
/// as a job run id rather than any other id the service mints.
pub const JOB_RUN_ID_PREFIX: &str = "jr_";

/// How many runs one job definition keeps.
///
/// CHOSEN: Glue publishes no retention for job-run records, so this is the emulator's own
/// window. It bounds [`JobEntry::runs`], and with it every per-job walk, so a job that
/// has been started many times still costs a bounded amount of work and memory. The
/// OLDEST record is dropped first, so the runs a caller is most likely to read are kept.
pub const MAX_RUNS_PER_JOB: usize = 100;

/// How many DELETED job definitions' run histories one store keeps
/// ([`super::ComAmazonawsGlueAwsglueState::deleted_job_runs`]).
///
/// CHOSEN: the store is resident memory and a delete is reachable by any caller, so the
/// histories one process holds are bounded the way the live records are
/// ([`super::MAX_JOBS`]). The history whose delete is OLDEST is dropped first, so the runs
/// a caller is most likely to still be reading are the ones kept.
pub const MAX_DELETED_JOB_RUN_HISTORIES: usize = 100;

/// The runs a deleted job definition leaves behind.
///
/// `DeleteJob` "deletes a specified job definition", and a run `StartJobRun` already
/// started of that definition is a record of its own: the reads that address a run by its
/// job name and run id keep reporting it once the definition is gone. What is kept is the
/// removed job's own record, because every member a run read reports is projected off it
/// ([`JobRunEntry::to_job_run`], [`JobEntry::settle_due_runs`]) and because a run still
/// owed its script's one execution is performed from it — and it is reached ONLY through
/// the run paths ([`super::ComAmazonawsGlueAwsglueState::job_runs_mut`]), so every read and
/// write that addresses the DEFINITION still answers the modelled miss.
#[derive(Debug, Clone)]
pub struct DeletedJobRuns {
    /// The removed job record, held for the runs on it.
    pub job: JobEntry,
    /// WHEN the delete removed it, which is the order the oldest-first eviction follows.
    pub deleted_on: SystemTime,
}

/// How many job run ids this process has minted. A nonce source for
/// [`new_job_run_id`], exactly as [`MINTED_DATABASE_IDS`] is for a database id.
pub(super) static MINTED_JOB_RUN_IDS: AtomicU64 = AtomicU64::new(0);

/// A fresh `JobRunId`: the id the service assigns a job run when it starts.
///
/// [`JOB_RUN_ID_PREFIX`] followed by 64 lowercase hexadecimal characters, i.e. 256 bits,
/// which is the shape a Glue job run id has on the wire and is inside `IdString`'s
/// `length 1..255`. The bits come from [`mint_hex_id`], as a database id's do,
/// so two runs started in the same nanosecond cannot be given the same id. It is stored
/// on the run, so every later read of that run reports the same id.
///
/// This names a RESOURCE, not a credential: a credential would come from the credential
/// store, never from here.
pub fn new_job_run_id() -> String {
    format!(
        "{JOB_RUN_ID_PREFIX}{}",
        mint_hex_id(&MINTED_JOB_RUN_IDS, JOB_RUN_ID_WORDS)
    )
}

/// How many 64-bit words a Glue job run id carries: four, i.e. 256 bits rendered as 64
/// lowercase hexadecimal characters.
pub(super) const JOB_RUN_ID_WORDS: usize = 4;

/// The job-run request an `Action` of a fired trigger amounts to: the run of `job_name`
/// that action initiates, carrying every override the two shapes share — `Arguments`,
/// `Timeout`, `SecurityConfiguration` and `NotificationProperty`, each documented on the
/// action in the words `StartJobRunRequest` documents it in — and nothing else, because an
/// action names no capacity, no execution class and no previous run to retry. Reading the
/// run off this is what makes a run a firing began the same record a direct start records
/// ([`JobRunEntry::start`]).
pub(super) fn job_run_request_for_action(action: &Action, job_name: &str) -> StartJobRunInput {
    StartJobRunInput {
        job_name: job_name.to_string(),
        arguments: action.arguments.clone(),
        timeout: action.timeout,
        security_configuration: action.security_configuration.clone(),
        notification_property: action.notification_property.clone(),
        ..StartJobRunInput::default()
    }
}

/// One run of a job definition, as a start of that job or a trigger's firing recorded it.
///
/// A run carries the job's own configuration with the members the `StartJobRun` request
/// overrode applied on top — "This value overrides the timeout value set in the parent
/// job" (`StartJobRun$Timeout`) is the rule for each of them — plus the members only a
/// run has: its id, its attempt, its state and the instants it moved between them.
#[derive(Debug, Clone)]
pub struct JobRunEntry {
    /// `JobRun$Id`, minted by [`new_job_run_id`].
    pub id: String,
    /// The name of the job definition this is a run of.
    pub job_name: String,
    /// `JobRun$TriggerName`: "The name of the trigger that started this job run", and
    /// `None` for a run a caller started directly, which no trigger started.
    pub trigger_name: Option<String>,
    /// `JobRun$Attempt`; one past the retried run's attempt when this run retries one.
    pub attempt: i32,
    /// `JobRun$PreviousRunId`: "the `JobRunId` specified in the `StartJobRun` action",
    /// i.e. the run this one retries, when the request named one.
    pub previous_run_id: Option<String>,
    pub job_mode: String,
    /// Whether this run was considered for queueing: what the start named, else the job's
    /// own flag ([`JobEntry::job_run_queuing_enabled`]).
    pub job_run_queuing_enabled: bool,
    /// Server-set: the instant `StartJobRun` recorded this run.
    pub started_on: SystemTime,
    /// Server-set: moves with every state change of this run.
    pub last_modified_on: SystemTime,
    /// Server-set when the run reaches a terminal state, and absent until then.
    pub completed_on: Option<SystemTime>,
    /// One of the modelled `JobRunState` values.
    pub state: String,
    /// The instant the clock owes this run its next state; `None` while it owes none —
    /// once the run has come to rest, and while it is in [`JOB_RUN_STATE_RUNNING`] waiting
    /// for the one execution of its script it is still owed
    /// ([`JobRunEntry::awaiting_script`]), which is what then decides the state it comes to
    /// rest in and when ([`JobRunEntry::record_execution`]).
    pub settles_at: Option<SystemTime>,
    /// The `JobRunState` the clock owes this run at [`JobRunEntry::settles_at`]:
    /// [`JOB_RUN_STATE_RUNNING`] while the run has not been through that state yet, the
    /// state its own execution came to once it has been there ([`JobRunEntry::rests_in`]),
    /// and [`JOB_RUN_STATE_STOPPED`] once a stop has been submitted for it.
    pub settles_to: String,
    /// The instant the clock owes this run the `TIMEOUT` state, and `None` for a run nothing
    /// owes one — a QUEUED run, which is consuming no resources yet.
    ///
    /// `Timeout` is "the maximum time that a job run can consume resources before it is
    /// terminated and enters `TIMEOUT` status" (`JobRun$Timeout`), so the instant is recorded
    /// when the run BEGINS, from the timeout it begins with — like every other instant the
    /// clock owes a run ([`JobRunEntry::settles_at`]) — rather than recomputed per read.
    pub times_out_at: Option<SystemTime>,
    /// `JobRun$ErrorMessage` the run carries once it has come to rest, and `None` for a run
    /// that comes to rest having failed at nothing: the reason travels with the run from
    /// the instant the execution answered until the clock settles it, so the message a run
    /// reports is the one its own execution produced.
    pub settles_error: Option<String>,
    /// The instant the clock owes this run the state it comes to REST in, once it has been
    /// through [`JOB_RUN_STATE_RUNNING`] — and `None` while no execution has decided one.
    ///
    /// A run whose script has been executed is owed TWO further states: `RUNNING`, at
    /// [`JobRunEntry::settles_at`], and then the state that execution came to, here. That is
    /// what makes a run OCCUPY `RUNNING` for a span of its own instead of passing straight
    /// from the state its start put it in to the state it ends in
    /// ([`JobRunEntry::record_execution`]).
    pub rests_at: Option<SystemTime>,
    /// The `JobRunState` owed at [`JobRunEntry::rests_at`]: the state this run's own
    /// execution came to, held until the run has been through [`JOB_RUN_STATE_RUNNING`].
    pub rests_in: Option<String>,
    /// The `JobRun$ErrorMessage` that goes with [`JobRunEntry::rests_in`], held with it.
    pub rests_error: Option<String>,
    /// Whether an EXECUTOR was provisioned for this run and ran its script.
    ///
    /// A run begins having had none — nothing has been provisioned for a run that has only
    /// just been recorded — and the execution path sets this where the script really was
    /// handed to the interpreter ([`super::job_script`]), so it says of a FINISHED run
    /// whether anything of the job ever ran. The run of a job the service could not dispatch
    /// at all — one whose execution role it cannot assume, whose script it cannot read, whose
    /// language it cannot run — fails BEFORE any executor exists and so leaves this false.
    ///
    /// It is what `JobRun$ExecutionTime` is read off ([`JobRunEntry::execution_time_seconds`]):
    /// that member is "the amount of time (in seconds) that the job run consumed resources",
    /// and a run no executor was provisioned for consumed none.
    pub executor_ran: bool,
    /// Whether this run still owes its job's script ONE execution.
    ///
    /// A run begins owing it, and the execution path clears this when the script has been
    /// performed ([`JobRunEntry::record_execution`]) or when a submitted stop has brought
    /// the run to rest before anything ran it — so no run is ever performed twice, and a
    /// run nothing has performed yet is found by [`JobEntry::claim_run_awaiting_script`]
    /// rather than reported as having come to any outcome.
    pub awaiting_script: bool,
    /// Whether the terminal state this run came to rest in has already been queued for
    /// publication as a `Glue Job State Change` event ([`super::job_run_events`]).
    ///
    /// A run begins having published nothing — it has come to rest at nothing — and the one
    /// place that turns a terminal state into an event
    /// ([`ComAmazonawsGlueAwsglueState::record_job_run_state_changes`]) sets this when it
    /// queues the run's change, so a run is published exactly once however it was brought
    /// to rest. It is bookkeeping about the publication and no part of what any read of the
    /// run reports.
    pub state_change_published: bool,
    /// `JobRun$Arguments`: "the job arguments associated with this run" — the arguments the
    /// START of this run carried, and `None` for a run started with none at all.
    ///
    /// They are the run's OWN arguments: "for this job run, they replace the default
    /// arguments set in the job definition itself" (`StartJobRun$Arguments`) says what they
    /// do to the definition's `DefaultArguments` when the run is executed, not that the run
    /// is recorded carrying them — those stay on the definition, where every read of the job
    /// reports them. So a run a start sent no arguments with records none, however many the
    /// job definition it runs carries.
    ///
    /// They are also what `JobRun$ExecutionArguments` reports, which differs only in being
    /// reported whatever it holds: a run started with none carries the empty map there
    /// ([`JobRunEntry::to_job_run`]).
    pub arguments: Option<HashMap<String, String>>,
    /// The arguments the run's SCRIPT is given: the job's `DefaultArguments` with this run's
    /// own applied over them, then the job's `NonOverridableArguments` — the "arguments for
    /// this job that are not overridden when providing job arguments in a job run"
    /// (`CreateJob$NonOverridableArguments`).
    ///
    /// This is what one execution of the script resolves its arguments off
    /// ([`super::JobScriptPlan`]) and no part of what a read of the run reports.
    pub effective_arguments: HashMap<String, String>,
    pub error_message: Option<String>,
    pub max_capacity: Option<f64>,
    pub timeout: i32,
    pub worker_type: Option<String>,
    pub number_of_workers: Option<i32>,
    pub security_configuration: Option<String>,
    pub notification_property: Option<NotificationProperty>,
    pub glue_version: String,
    /// `JobRun$LogGroupName`: the group this run's logs are written under, as
    /// [`job_run_log_group`] resolves it from the job's command and this run's security
    /// configuration. Written once at start, so every read of the run reports one group.
    pub log_group_name: String,
    /// `JobRun$PredecessorRuns`: "a list of predecessors to this job run" — the runs "used in
    /// the predicate of a conditional trigger that triggered this job run" (`Predecessor`),
    /// which is empty for a run a caller started directly and for one a trigger with no
    /// satisfied predicate began.
    pub predecessors: Vec<Predecessor>,
    pub execution_class: Option<String>,
    pub maintenance_window: Option<String>,
    pub execution_role_session_policy: Option<String>,
    /// The `AnalysisId` of the auto-upgrade assessment this run was OBSERVED under, and `None`
    /// for a run of a job no assessment was observing when it began.
    ///
    /// A job on the automatic release channel is assessed while it runs
    /// ([`super::job_upgrade_analysis`]), so a run started while an assessment is in progress
    /// is part of what that assessment observes and every read of the run reports it
    /// (`JobRun$UpgradeAnalysisMetadata`). It is recorded at the START, so a run carries the
    /// assessment that was observing the job while it ran rather than whichever one a later
    /// read happens to find.
    pub upgrade_analysis_id: Option<String>,
    /// The `JobCommand$ScriptLocation` this run executed, resolved when the run started.
    ///
    /// A run reports it as part of the assessment it was observed under — the code the
    /// assessment judged the upgrade against — so it is held with the run rather than read off
    /// the definition later, which a further write could have moved.
    pub script_location: Option<String>,
}

impl JobRunEntry {
    /// Record a run of `job` as the `StartJobRun` request asks for it, in
    /// [`JOB_RUN_STATE_STARTING`] with its next state due [`JOB_RUN_SETTLES_AFTER`] out.
    ///
    /// `retries` is the `(id, attempt)` of the run this one retries, when the request's
    /// `JobRunId` ("The ID of a previous JobRun to retry") named one.
    ///
    /// `triggered_by` is the trigger whose firing initiated this run (`JobRun$TriggerName`,
    /// "The name of the trigger that started this job run"), and `None` for a run a caller
    /// started directly.
    pub fn start(
        job: &JobEntry,
        input: &StartJobRunInput,
        id: String,
        now: SystemTime,
        retries: Option<(String, i32)>,
        triggered_by: Option<&str>,
    ) -> Self {
        let (previous_run_id, attempt) = match retries {
            Some((previous_id, previous_attempt)) => {
                (Some(previous_id), previous_attempt.saturating_add(1))
            }
            None => (None, FIRST_JOB_RUN_ATTEMPT),
        };
        // Each capacity member of the run is the one the request named, else the job's,
        // and the DPU figure is then derived from that pair exactly as a job's is.
        let worker_type = input.worker_type.clone().or_else(|| job.worker_type.clone());
        let number_of_workers = input.number_of_workers.or(job.number_of_workers);
        let max_capacity = capacity_from(
            input.max_capacity,
            input.allocated_capacity,
            worker_type.as_deref(),
            number_of_workers,
        )
        .or(job.max_capacity);

        let effective_arguments = effective_job_run_arguments(job, input.arguments.as_ref());

        // "Jobs must have timeout values less than 7 days or 10080 minutes" and "any existing
        // Glue jobs that had a timeout value greater than 7 days will be defaulted to 7 days.
        // For instance if you have specified a timeout of 20 days for a batch job, it will be
        // stopped on the 7th day" (`JobRun$Timeout`): a start that asks for a longer timeout is
        // HELD at the published ceiling rather than refused, so the run is bounded by the
        // longest span the service runs one for.
        let timeout = input
            .timeout
            .unwrap_or(job.timeout)
            .min(MAX_TIMEOUT_MINUTES);

        Self {
            id,
            job_name: job.name.clone(),
            trigger_name: triggered_by.map(str::to_string),
            attempt,
            previous_run_id,
            job_mode: job.job_mode.clone(),
            // "If this field does not match the value set in the job run, then the value
            // from the job run field will be used."
            job_run_queuing_enabled: input
                .job_run_queuing_enabled
                .unwrap_or(job.job_run_queuing_enabled),
            started_on: now,
            last_modified_on: now,
            completed_on: None,
            state: JOB_RUN_STATE_STARTING.to_string(),
            settles_at: Some(now.checked_add(JOB_RUN_SETTLES_AFTER).unwrap_or(now)),
            // The run's script has not been executed yet, so the state the clock owes a
            // run that nobody stops is the one a run whose script is running is in; the
            // state it comes to REST in is whatever that execution comes to
            // ([`JobRunEntry::record_execution`]).
            settles_to: JOB_RUN_STATE_RUNNING.to_string(),
            settles_error: None,
            // No execution has decided the state this run comes to rest in yet.
            rests_at: None,
            rests_in: None,
            rests_error: None,
            awaiting_script: true,
            // Nothing has been provisioned for a run the start has just recorded.
            executor_ran: false,
            // Nothing has come to rest, so nothing has been published about this run.
            state_change_published: false,
            arguments: input.arguments.clone(),
            effective_arguments,
            // Nothing has failed yet: a run carries an error message only once it has.
            error_message: None,
            max_capacity,
            // "Jobs must have timeout values less than 7 days or 10080 minutes" and "any
            // existing Glue jobs that had a timeout value greater than 7 days will be
            // defaulted to 7 days" (`JobRun$Timeout`): a start that asks for a longer timeout
            // is HELD at the published ceiling rather than refused, so the run is bounded by
            // the longest span the service runs one for.
            timeout,
            // "The maximum time that a job run can consume resources before it is terminated
            // and enters `TIMEOUT` status": the instant that span runs out, recorded here, so
            // the run is terminated then whatever is or is not still running its script.
            times_out_at: now
                .checked_add(timeout_minutes_as_duration(timeout, MAX_TIMEOUT_MINUTES)),
            worker_type,
            number_of_workers,
            security_configuration: input
                .security_configuration
                .clone()
                .or_else(|| job.security_configuration.clone()),
            notification_property: input
                .notification_property
                .clone()
                .or_else(|| job.notification_property.clone()),
            // `GlueVersion` is not a `StartJobRun` member: a run uses its job's — and a job on
            // the automatic release channel names no runtime of its own, so the run reports
            // the RELEASE it really ran on ([`JobEntry::current_glue_version`]).
            glue_version: job.current_glue_version().to_string(),
            // Which log group the run writes under follows from the job's command and the
            // security configuration the run ends up with, so it is resolved here, once.
            log_group_name: job_run_log_group(
                &job.command,
                &job.role,
                input
                    .security_configuration
                    .as_deref()
                    .or(job.security_configuration.as_deref()),
            ),
            // A run a caller started is preceded by nothing; a firing whose predicate named
            // runs records them on the run it begins.
            predecessors: Vec::new(),
            execution_class: input
                .execution_class
                .clone()
                .or_else(|| job.execution_class.clone()),
            // Nor is `MaintenanceWindow`.
            maintenance_window: job.maintenance_window.clone(),
            execution_role_session_policy: input.execution_role_session_policy.clone(),
            // A run of a job the service is ASSESSING for an automatic upgrade is part of what
            // that assessment observes, so the run records the assessment that was in progress
            // when it began ([`JobEntry::live_upgrade_analysis`]), and a run of a job nothing
            // is assessing records none.
            upgrade_analysis_id: job
                .live_upgrade_analysis()
                .map(|analysis| analysis.analysis_id.clone()),
            // The code this run executed, as the definition pointed at it when the run began.
            script_location: job.command.script_location.clone(),
        }
    }

    /// Record what ONE execution of this run's script came to, which is the state the run
    /// comes to REST in: `SUCCEEDED` for a script that exited cleanly, the modelled failure
    /// state carrying the script's own error for one that raised, and the state a run that
    /// ran past its `Timeout` reports ([`super::JobRunOutcome`]).
    ///
    /// The run does NOT go straight there. A started run occupies each state of its
    /// lifecycle for a span of its own: it is [`JOB_RUN_STATE_STARTING`] until the span its
    /// start owes it passes, [`JOB_RUN_STATE_RUNNING`] for at least one span of its own, and
    /// then the state that execution came to. So what is recorded here is the state the run
    /// comes to REST in ([`JobRunEntry::rests_in`]) and WHEN — one span after `RUNNING`
    /// begins, or the instant the execution ANSWERED where the script took longer than that
    /// span, whichever is later — while the `RUNNING` transition the clock already owed
    /// stands. A client polling the run for progress observes it running whether its script
    /// was quick or slow, and `JobRun$ExecutionTime` — the whole elapsed time of the run —
    /// grows with what the script took.
    ///
    /// The rest is NOT held back a further span past the answer: the work the run reports on
    /// is over the instant its execution answered, so a run whose script has already occupied
    /// `RUNNING` for the span the clock owes that state comes to rest then rather than a span
    /// later — that further span would report a run as still running when nothing of it is.
    ///
    /// A run that is already running is owed the rest directly, because the state it was
    /// going to pass through is the one it is in.
    ///
    /// A run a stop has already been submitted for keeps the stop it was owed: a client
    /// asked for that run to stop, and the script's own outcome does not undo it. Nor does
    /// this move a run that has already come to rest.
    ///
    /// `executor_ran` is whether an executor was provisioned for this run and ran its script,
    /// which is what the run's `ExecutionTime` is read off
    /// ([`JobRunEntry::executor_ran`]): it is recorded whatever state the run is in, because
    /// it states what HAPPENED rather than what the run is owed next.
    pub fn record_execution(
        &mut self,
        outcome: &super::JobRunOutcome,
        executor_ran: bool,
        now: SystemTime,
    ) {
        // Whatever happens below, this run no longer owes its script an execution: it has
        // had one.
        self.awaiting_script = false;
        // An executor that ran is a fact about this run, so it is kept however the run came
        // to rest, and nothing takes it back.
        self.executor_ran |= executor_ran;
        if self.is_terminal()
            || self.state == JOB_RUN_STATE_STOPPING
            || self.settles_to == JOB_RUN_STATE_STOPPED
        {
            return;
        }
        // When this run is (or becomes) RUNNING: the instant the clock owes it that state,
        // or the instant it entered it where that has already happened.
        let running_from = match self.settles_at {
            Some(due) => due,
            None => self.last_modified_on,
        };
        // One span of `RUNNING` of its own, or the instant the execution ANSWERED for a
        // script that took longer than that span — whichever is later. A script that ran past
        // the span keeps its run `RUNNING` for as long as it ran, and nothing is added past
        // the answer: the run's work is over when its execution answered.
        let mut rests_at = running_from
            .checked_add(JOB_RUN_SETTLES_AFTER)
            .unwrap_or(running_from)
            .max(now);
        let rests_in = outcome.job_run_state().to_string();
        let mut rests_error = outcome.error_message();
        // A run whose script was stopped for taking too long is terminated by the bound
        // `JobRun$Timeout` documents — "the maximum time that a job run can consume resources
        // before it is terminated and enters `TIMEOUT` status" — so where the span the script
        // was given was the run's OWN timeout, the run comes to rest AT the instant that bound
        // runs out, carrying the reason the run reports for it, rather than at the instant the
        // script was stopped. Where this emulator's own ceiling clamped that span DOWN
        // ([`super::JOB_SCRIPT_RUN_CEILING`]), the run never reached its own bound and reports
        // the ceiling that stopped its script instead.
        if matches!(outcome, super::JobRunOutcome::TimedOut(_))
            && timeout_minutes_as_duration(self.timeout, MAX_TIMEOUT_MINUTES)
                <= super::JOB_SCRIPT_RUN_CEILING
        {
            if let Some(due) = self.times_out_at {
                rests_at = rests_at.max(due);
                rests_error = Some(job_run_timed_out(self.timeout));
            }
        }
        if self.settles_at.is_some() {
            // The `RUNNING` transition is still owed, so the rest falls due after it.
            self.rests_at = Some(rests_at);
            self.rests_in = Some(rests_in);
            self.rests_error = rests_error;
        } else {
            // The run is already running: the rest is the next state it is owed.
            self.settles_at = Some(rests_at);
            self.settles_to = rests_in;
            self.settles_error = rests_error;
        }
    }

    /// Whether this stored run has finished, by [`TERMINAL_JOB_RUN_STATES`].
    pub fn is_terminal(&self) -> bool {
        TERMINAL_JOB_RUN_STATES.contains(&self.state.as_str())
    }

    /// Whether this run occupies one of its job's concurrent-run slots: one that has neither
    /// finished nor is still QUEUED for a slot to free ([`JobEntry::runs_in_flight`]).
    pub fn is_in_flight(&self) -> bool {
        !self.is_terminal() && self.state != JOB_RUN_STATE_WAITING
    }

    /// Record this run as QUEUED rather than begun: the state a start that would exceed its
    /// job's `ExecutionProperty$MaxConcurrentRuns` leaves a run with job run queuing enabled
    /// in.
    ///
    /// The clock owes a queued run nothing — what it waits for is a SLOT, not a span — so it
    /// carries no due instant until one frees ([`JobEntry::begin_queued_runs`]).
    pub fn queue(&mut self) {
        self.state = JOB_RUN_STATE_WAITING.to_string();
        self.settles_at = None;
    }

    /// Begin a run this job had QUEUED, at the instant the slot it waited for freed.
    ///
    /// From here it is an ordinary started run: it is [`JOB_RUN_STATE_STARTING`] with
    /// [`JOB_RUN_STATE_RUNNING`] owed one span later, it owes its job's script the one
    /// execution every run owes, and its `StartedOn` is the instant it really began — which is
    /// also when its own `Timeout` starts to run. A slot cannot free for a run before that run
    /// JOINED the queue, so a run that joined later begins when it joined.
    pub fn begin_queued_run(&mut self, freed: SystemTime) {
        let began = freed.max(self.started_on);
        self.state = JOB_RUN_STATE_STARTING.to_string();
        self.started_on = began;
        self.last_modified_on = began;
        self.settles_at = Some(began.checked_add(JOB_RUN_SETTLES_AFTER).unwrap_or(began));
        self.settles_to = JOB_RUN_STATE_RUNNING.to_string();
        // The run's own `Timeout` bounds the resources it consumes, which it begins consuming
        // now: a run that waited in the queue spent none of it waiting.
        self.times_out_at = began
            .checked_add(timeout_minutes_as_duration(self.timeout, MAX_TIMEOUT_MINUTES));
    }

    /// The instant the clock owes this run the `TIMEOUT` state, or `None` when it owes none.
    ///
    /// The instant was recorded when the run began ([`JobRunEntry::times_out_at`]); a run that
    /// has already finished is terminated by nothing, and a run a stop has been submitted for
    /// is coming to rest on that stop.
    pub fn timeout_due_at(&self) -> Option<SystemTime> {
        if self.is_terminal()
            || self.state == JOB_RUN_STATE_WAITING
            || self.state == JOB_RUN_STATE_STOPPING
        {
            return None;
        }
        self.times_out_at
    }

    /// The earliest instant the clock owes this run anything at: the next state it is owed,
    /// and the instant its own `Timeout` runs out.
    pub fn next_due_at(&self) -> Option<SystemTime> {
        [self.settles_at, self.timeout_due_at()]
            .into_iter()
            .flatten()
            .min()
    }

    /// The RETRY of this run: the next attempt of the same job, under the configuration
    /// this attempt ran with, carrying one past this run's `Attempt` ("The number of the
    /// attempt to run this job") and naming this run as the `PreviousRunId` it retries
    /// ("The ID of the previous run of this job").
    ///
    /// It begins the instant this attempt FINISHED, because that is the instant the retry
    /// became owed — taking it from the stored instant rather than from when somebody read
    /// the chain is what makes two reads of the chain report the same runs — and like any
    /// other run it owes its own terminal state one span later
    /// ([`JOB_RUN_SETTLES_AFTER`]), so a caller walking the chain observes each attempt in
    /// flight before the next one exists. Nothing has failed in the new attempt yet, so it
    /// carries no `ErrorMessage` of its own and no completion instant.
    ///
    /// Scheduled by [`JobEntry::record_owed_attempts`], which decides WHETHER an attempt is
    /// owed; this builds the record of one. A retry of a run a TRIGGER began keeps that run's
    /// `TriggerName`, because the attempt is of the work that firing initiated; the workflow
    /// run that firing belongs to still reports the attempt IT recorded, since its actions
    /// name the run ids they began.
    pub(super) fn retry(&self, id: String) -> Self {
        let started_on = self.completed_on.unwrap_or(self.last_modified_on);
        Self {
            id,
            attempt: self.attempt.saturating_add(1),
            previous_run_id: Some(self.id.clone()),
            started_on,
            last_modified_on: started_on,
            completed_on: None,
            state: JOB_RUN_STATE_STARTING.to_string(),
            settles_at: Some(
                started_on
                    .checked_add(JOB_RUN_SETTLES_AFTER)
                    .unwrap_or(started_on),
            ),
            // This attempt's script has not been executed yet either, so it owes one and
            // the clock owes it the state a run whose script is running is in until that
            // execution answers.
            settles_to: JOB_RUN_STATE_RUNNING.to_string(),
            settles_error: None,
            // The attempt's own `Timeout` runs from the instant the attempt began, not from
            // the instant the attempt it retries did.
            times_out_at: started_on
                .checked_add(timeout_minutes_as_duration(self.timeout, MAX_TIMEOUT_MINUTES)),
            // Nor has anything decided what this attempt comes to rest in: its own
            // execution will.
            rests_at: None,
            rests_in: None,
            rests_error: None,
            awaiting_script: true,
            // Nothing has been provisioned for a fresh attempt either, whatever ran for the
            // attempt it retries.
            executor_ran: false,
            // A fresh attempt has come to rest at nothing, whatever was published about the
            // attempt it retries.
            state_change_published: false,
            error_message: None,
            ..self.clone()
        }
    }

    /// Move this run into the state the clock owed it at `now`, if it owed one.
    ///
    /// The run was due to leave the state a call put it in at [`JobRunEntry::settles_at`]
    /// whether or not anybody called, and the instants recorded are that DUE instant, not
    /// the instant somebody read it — so two reads of a settled run report the same run.
    ///
    /// A run can be owed MORE than one state at once: one whose script has been executed
    /// owes [`JOB_RUN_STATE_RUNNING`] and then the state that execution came to
    /// ([`JobRunEntry::rests_in`]). Every state already due is materialised, which is the
    /// state the clock itself had reached; a state not yet due stops the walk, so a caller
    /// reading inside the span the run spends running still sees it running.
    pub fn settle_if_due(&mut self, now: SystemTime) {
        while let Some(due) = self.settles_at {
            if due > now {
                break;
            }
            self.settles_at = None;
            self.state = self.settles_to.clone();
            // `JobRun$ErrorMessage` is "the error message associated with this job run": the
            // run carries the reason its own execution answered with, and a run that comes to
            // rest having failed at nothing — one that succeeded, and one a submitted stop
            // brought to rest — carries none.
            if self.is_terminal() {
                self.error_message = self.settles_error.take();
                self.completed_on = Some(due);
            }
            self.last_modified_on = due;
            // The state the run's own execution decided follows the one it has just reached,
            // at the instant that execution made it due.
            if let (Some(rests_at), Some(rests_in)) = (self.rests_at, self.rests_in.take()) {
                self.rests_at = None;
                self.settles_at = Some(rests_at);
                self.settles_to = rests_in;
                self.settles_error = self.rests_error.take();
            }
        }
        self.time_out_if_due(now);
    }

    /// Terminate this run in [`JOB_RUN_STATE_TIMEOUT`] if its own `Timeout` had run out by
    /// `now`.
    ///
    /// "This is the maximum time that a job run can consume resources before it is terminated
    /// and enters `TIMEOUT` status" (`JobRun$Timeout`) is a bound on the RUN, so it is the
    /// run's state machine that holds it: a run still in flight when the instant its start
    /// made due passes ([`JobRunEntry::times_out_at`]) was terminated then, whatever its script
    /// was doing and whether or not anything was still running one. Recorded at the DUE instant
    /// rather than at the instant somebody read it, like every other state the clock owes, and
    /// the run owes its script nothing further: it was terminated.
    fn time_out_if_due(&mut self, now: SystemTime) {
        let Some(due) = self.timeout_due_at() else {
            return;
        };
        if due > now {
            return;
        }
        self.state = JOB_RUN_STATE_TIMEOUT.to_string();
        self.error_message = Some(job_run_timed_out(self.timeout));
        self.completed_on = Some(due);
        self.last_modified_on = due;
        self.awaiting_script = false;
        self.times_out_at = None;
        self.settles_at = None;
        self.settles_error = None;
        self.rests_at = None;
        self.rests_in = None;
        self.rests_error = None;
    }

    /// Submit a stop for this run, as `BatchStopJobRun` asks for one, and answer whether
    /// the submission was accepted.
    ///
    /// A run that has not finished moves into [`JOB_RUN_STATE_STOPPING`] with
    /// [`JOB_RUN_STATE_STOPPED`] owed one span later, so a caller reading straight after
    /// the stop still sees the run stopping, and the slot it occupies is only freed once
    /// it has stopped. A run already stopping keeps the stop already owed it — a second
    /// submission for the same run neither postpones it nor records a different one — and
    /// a run that has already finished accepts no stop at all: there is nothing left to
    /// stop.
    pub fn submit_stop(&mut self, now: SystemTime) -> bool {
        if self.is_terminal() {
            return false;
        }
        if self.state == JOB_RUN_STATE_STOPPING {
            return true;
        }
        self.state = JOB_RUN_STATE_STOPPING.to_string();
        self.settles_at = Some(now.checked_add(JOB_RUN_SETTLES_AFTER).unwrap_or(now));
        self.settles_to = JOB_RUN_STATE_STOPPED.to_string();
        // A run that is stopping is not run: a client asked for it to stop, so its script
        // is no longer owed an execution, and the run comes to rest having failed at
        // nothing.
        self.awaiting_script = false;
        self.settles_error = None;
        // A stop a client submitted wins over whatever the run's own execution came to, so
        // the state that execution decided is no longer owed.
        self.rests_at = None;
        self.rests_in = None;
        self.rests_error = None;
        self.last_modified_on = now;
        true
    }

    /// `JobRun$ExecutionTime`: "The amount of time (in seconds) that the job run consumed
    /// resources" — the whole seconds between the run starting and finishing, and the
    /// model's own default of 0 while it has not finished.
    ///
    /// A run NO EXECUTOR was provisioned for consumed no resources, so it reports that same
    /// 0 however long it took the service to refuse it: a run that could not be dispatched
    /// at all ([`JobRunEntry::executor_ran`]) spent nothing of the capacity its definition
    /// asks for, and a figure derived from the record's age would report consumption for
    /// work nothing ran.
    pub(super) fn execution_time_seconds(&self) -> i32 {
        if !self.executor_ran {
            return 0;
        }
        let Some(completed_on) = self.completed_on else {
            return 0;
        };
        let elapsed = completed_on
            .duration_since(self.started_on)
            .unwrap_or_default();
        i32::try_from(elapsed.as_secs()).unwrap_or(i32::MAX)
    }

    /// Rebuild the modelled `JobRun` output shape from what is stored.
    pub fn to_job_run(&self) -> JobRun {
        JobRun {
            id: Some(self.id.clone()),
            attempt: self.attempt,
            previous_run_id: self.previous_run_id.clone(),
            // "The name of the trigger that started this job run": the trigger whose
            // firing initiated this run, and nothing for a run a caller started directly.
            trigger_name: self.trigger_name.clone(),
            job_name: Some(self.job_name.clone()),
            job_mode: Some(self.job_mode.clone()),
            job_run_queuing_enabled: Some(self.job_run_queuing_enabled),
            started_on: Some(to_date_time(self.started_on)),
            last_modified_on: Some(to_date_time(self.last_modified_on)),
            completed_on: self.completed_on.map(to_date_time),
            job_run_state: Some(self.state.clone()),
            arguments: self.arguments.clone(),
            // `JobRun$ExecutionArguments` is what the run was EXECUTED with: the job's
            // `DefaultArguments` with this run's own applied over them and its
            // `NonOverridableArguments` on top ([`effective_job_run_arguments`]) — the same
            // resolution the run's script resolves its arguments off, so a client reading a run
            // sees the arguments that run really ran with rather than only the overrides its
            // start sent. It is reported whatever it holds: a run of a job that carries no
            // arguments at all reports the EMPTY map rather than no member.
            execution_arguments: Some(self.effective_arguments.clone()),
            error_message: self.error_message.clone(),
            // "A job run that was used in the predicate of a conditional trigger that
            // triggered this job run" (`Predecessor`): the runs that preceded this one, which
            // is the EMPTY list for a run nothing preceded rather than no list at all. A run
            // this one retries is not one of them — that is `PreviousRunId`.
            predecessor_runs: Some(self.predecessors.clone()),
            // `AllocatedCapacity` is the same quantity as `MaxCapacity` — "This field is
            // deprecated. Use MaxCapacity instead" — so it reports the same number of
            // whole DPUs, and the model's own default of 0 for a run with no capacity.
            allocated_capacity: self.max_capacity.map_or(0, |capacity| capacity as i32),
            execution_time: self.execution_time_seconds(),
            timeout: Some(self.timeout),
            max_capacity: self.max_capacity,
            worker_type: self.worker_type.clone(),
            number_of_workers: self.number_of_workers,
            security_configuration: self.security_configuration.clone(),
            // "The name of the log group for secure logging": the group this run's logs are
            // written under, resolved when the run started.
            log_group_name: Some(self.log_group_name.clone()),
            notification_property: self.notification_property.clone(),
            glue_version: Some(self.glue_version.clone()),
            // "The total time each executor ran during the lifecycle of a job run in seconds,
            // multiplied by a DPU factor (1 for `G.1X`, 2 for `G.2X`, or 0.25 for `G.025X`
            // workers)": the resources this run consumed, which is the time it spent consuming
            // them ([`JobRunEntry::execution_time_seconds`]) over the DPUs it was given. It is
            // reported for every run, as the consumption figure the run has reached: a run that
            // has consumed nothing yet reports none consumed rather than no figure at all.
            dpu_seconds: Some(self.dpu_seconds()),
            execution_class: self.execution_class.clone(),
            maintenance_window: self.maintenance_window.clone(),
            // `ProfileName` names a usage profile, which neither `CreateJob` nor
            // `StartJobRun` can set.
            profile_name: None,
            // "For example, when a job run is in a WAITING state as a result of job run
            // queuing, the field has the reason why": a run job-run queuing is holding back
            // reports why it is waiting ([`JOB_RUN_QUEUED_STATE_DETAIL`]), and a run in any
            // other state reports none — the reason a run failed is its `ErrorMessage`.
            state_detail: (self.state == JOB_RUN_STATE_WAITING)
                .then(|| JOB_RUN_QUEUED_STATE_DETAIL.to_string()),
            execution_role_session_policy: self.execution_role_session_policy.clone(),
            // The auto-upgrade assessment this run was observed under, for a run of a job on
            // the automatic release channel: the assessment's own id, the release this run ran
            // on and the code it ran ([`JobRunEntry::upgrade_analysis_id`]). A run of a job
            // nothing was assessing carries none, exactly as such a job reports no assessment.
            upgrade_analysis_metadata: self.upgrade_analysis_id.as_ref().map(|analysis_id| {
                UpgradeAnalysisMetadata {
                    analysis_id: Some(analysis_id.clone()),
                    glue_version: Some(self.glue_version.clone()),
                    script_location: self.script_location.clone(),
                }
            }),
        }
    }

    /// `JobRun$DPUSeconds`: "the total time each executor ran during the lifecycle of a job run
    /// in seconds, multiplied by a DPU factor (1 for `G.1X`, 2 for `G.2X`, or 0.25 for `G.025X`
    /// workers)".
    ///
    /// The factor summed over the run's executors is the capacity the run was given, which is
    /// what `MaxCapacity` holds in DPUs ("a DPU is a relative measure of processing power",
    /// `JobRun$MaxCapacity`, and a worker type "maps to" that many of them,
    /// `CreateJob$WorkerType` — see [`dpu_per_worker`]). So the figure is the seconds this run
    /// consumed resources for ([`JobRunEntry::execution_time_seconds`]) over those DPUs, read
    /// the way the sibling interactive SESSION reads its own
    /// ([`super::SessionEntry::to_session`]).
    ///
    /// A run that has consumed nothing yet — one no executor ran for, and one that has not
    /// finished — reports zero, so no consumption is ever reported for work nothing ran.
    pub(super) fn dpu_seconds(&self) -> f64 {
        f64::from(self.execution_time_seconds()) * self.max_capacity.unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{CreateJobInput, JobCommand, StartJobRunInput};

    /// A stored job whose runs are bounded by a `Timeout` of `timeout_minutes`.
    fn job_with_timeout(timeout_minutes: i32, now: SystemTime) -> JobEntry {
        JobEntry::from_create_input(
            &CreateJobInput {
                name: "timed-job".to_string(),
                role: "arn:aws:iam::000000000000:role/glue".to_string(),
                command: JobCommand {
                    name: Some("pythonshell".to_string()),
                    script_location: Some("s3://scripts/etl.py".to_string()),
                    ..JobCommand::default()
                },
                timeout: Some(timeout_minutes),
                ..CreateJobInput::default()
            },
            now,
        )
    }

    /// One run of that job, started at `now`.
    fn run_of(job: &JobEntry, now: SystemTime) -> JobRunEntry {
        JobRunEntry::start(
            job,
            &StartJobRunInput {
                job_name: job.name.clone(),
                ..StartJobRunInput::default()
            },
            "jr_timed".to_string(),
            now,
            None,
            None,
        )
    }

    /// The state a run comes to rest in is due the instant its own execution ANSWERED, once the
    /// run has occupied `RUNNING` for the span the clock owes that state — never a further span
    /// past the answer, which would report a run as still running when nothing of it is.
    ///
    /// The rows differ along how long the execution took relative to that span: answering before
    /// the run has even reached `RUNNING`, answering just as it does, and answering well past it.
    #[test]
    fn a_runs_rest_is_due_when_its_execution_answered() {
        let began = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let span = JOB_RUN_SETTLES_AFTER;
        // (case, how long after the start the execution answered, when the rest is due)
        let rows: [(&str, Duration, Duration); 4] = [
            (
                "an execution that answered at once",
                Duration::ZERO,
                span * 2,
            ),
            (
                "an execution that answered inside the starting span",
                span / 2,
                span * 2,
            ),
            ("an execution that answered as RUNNING began", span, span * 2),
            (
                "an execution that answered well past that span",
                Duration::from_secs(120),
                Duration::from_secs(120),
            ),
        ];

        for (case, answered_after, due_after) in rows {
            let job = job_with_timeout(MAX_TIMEOUT_MINUTES, began);
            let mut run = run_of(&job, began);
            run.record_execution(
                &super::super::JobRunOutcome::Succeeded,
                true,
                began + answered_after,
            );
            // The `RUNNING` transition the start owed still stands, so the rest is held beside
            // it until the run has been through it.
            assert_eq!(
                run.settles_at,
                Some(began + span),
                "case {case:?}: the run still reaches RUNNING one span after its start, got \
                 {:?}",
                run.settles_at
            );
            assert_eq!(
                run.rests_at,
                Some(began + due_after),
                "case {case:?}: expected the rest due {due_after:?} after the start, got {:?}",
                run.rests_at
            );
            assert_eq!(
                run.rests_in.as_deref(),
                Some(JOB_RUN_STATE_SUCCEEDED),
                "case {case:?}: the run comes to rest in what its execution came to, got {:?}",
                run.rests_in
            );
        }
    }

    /// A run whose SCRIPT this emulator stopped for taking too long is terminated by the bound
    /// `JobRun$Timeout` documents — at the instant that bound runs out, carrying the reason the
    /// run reports for it — rather than at the instant the script was stopped.
    ///
    /// The rows differ along the run's own `Timeout`: the shortest the model admits, an hour,
    /// and the published ceiling, which is past the span this emulator gives one script and so
    /// is the row where the emulator's own ceiling — not the run's bound — stopped the script.
    #[test]
    fn a_script_stopped_for_taking_too_long_rests_on_the_runs_own_timeout() {
        let began = SystemTime::UNIX_EPOCH + Duration::from_secs(2_000_000);
        // The instant the script was stopped at: inside every row's own timeout, which is what
        // makes the bound the run reports its own rather than the instant of the stop.
        let stopped_at = began + Duration::from_secs(20);

        for timeout_minutes in [1, 60, MAX_TIMEOUT_MINUTES] {
            let job = job_with_timeout(timeout_minutes, began);
            let mut run = run_of(&job, began);
            run.record_execution(
                &super::super::JobRunOutcome::TimedOut(
                    super::super::job_run_script_ceiling_reached(),
                ),
                true,
                stopped_at,
            );
            let span = timeout_minutes_as_duration(timeout_minutes, MAX_TIMEOUT_MINUTES);
            let bounded_by_the_runs_own_timeout = span <= super::super::JOB_SCRIPT_RUN_CEILING;
            let (expected_due, expected_reason) = if bounded_by_the_runs_own_timeout {
                (began + span, job_run_timed_out(timeout_minutes))
            } else {
                // The span was clamped DOWN by this emulator's own ceiling, so the run never
                // reached its own bound and reports the ceiling that stopped its script.
                (
                    stopped_at,
                    super::super::job_run_script_ceiling_reached(),
                )
            };
            assert_eq!(
                run.rests_at,
                Some(expected_due),
                "case a timeout of {timeout_minutes} minute(s): expected the rest due at \
                 {expected_due:?}, got {:?}",
                run.rests_at
            );
            assert_eq!(
                run.rests_in.as_deref(),
                Some(JOB_RUN_STATE_TIMEOUT),
                "case a timeout of {timeout_minutes} minute(s): a run stopped for taking too \
                 long is terminated in {JOB_RUN_STATE_TIMEOUT}, got {:?}",
                run.rests_in
            );
            assert_eq!(
                run.rests_error.as_deref(),
                Some(expected_reason.as_str()),
                "case a timeout of {timeout_minutes} minute(s): expected the reason \
                 {expected_reason:?}, got {:?}",
                run.rests_error
            );
        }
    }
}
