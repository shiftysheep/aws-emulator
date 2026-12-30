// SPDX-License-Identifier: CC0-1.0

//! Running the builds the clock owes a run, where the account's object store can be
//! reached.
//!
//! # The rule this module implements
//!
//! A build's run is not only its commands: its INPUT comes out of the object store (the
//! source archive it was pointed at, the cache its project carries) and its OUTPUT goes
//! back into it (the artifact objects the buildspec declared, the cache it leaves for the
//! next build). Those are calls to another service, so a build is run HERE — from an
//! operation, over the emulator's in-process transport — rather than inside the store
//! lock, which can reach nothing.
//!
//! What this module adds is only WHERE the steps happen; the order is the build's own:
//!
//! 0. the stream the build's output is delivered to is provisioned, which is a decision about
//!    the role the build runs as ([`withheld_log_delivery`]) — a build whose role does not let
//!    CodeBuild deliver there reports nothing and runs nothing, because every step after this
//!    one reports what it did into that stream;
//! 1. the variables the build environment is given are resolved, which for a variable naming
//!    a value another service holds is a call to that service ([`super::build_secrets`],
//!    [`super::build_parameters`]) — a build whose environment cannot be given them runs
//!    nothing at all, and a value one of them resolved to is withheld from the log the build
//!    delivers ([`super::build_secrets::masked_records`]);
//! 2. the source archive is downloaded and unpacked into the working tree, and the cached
//!    paths are restored into it ([`super::build_source`], [`super::build_cache`]);
//! 3. the buildspec's phases run over that tree ([`super::run_commands`]), with the TOOLS the
//!    build environment carries ([`super::build_tools`]), whose calls those commands really
//!    make;
//! 4. what the commands produced is put where the build's artifacts say
//!    ([`super::artifact_upload`]), the report runs its `reports` sections declared are read
//!    from the result files those commands wrote ([`super::build_reports`]), and the declared
//!    cache paths are saved;
//! 5. the build records what every step answered ([`super::finish_build`]).
//!
//! # Why a reporting operation drives it
//!
//! The transition out of `IN_PROGRESS` is owed at the instant the clock made it due
//! whether or not anybody called, so it is materialised by whoever reads the build next —
//! the same rule every other settle in this crate follows. What is different here is only
//! that the run happens OUTSIDE the store's lock: it reads a caller-supplied buildspec and
//! it calls another service, and neither belongs in a critical section every other request
//! of this service shares. A run is CLAIMED out of the store before it starts
//! ([`ComAmazonawsCodebuildCodebuild20161006State::claim_due_build_runs`]) and recorded
//! into it after, so two calls that arrive together run one build once; a build whose run
//! is still in flight is still `IN_PROGRESS`, which is what it is. A call that goes away
//! before it records anything gives the claim BACK ([`HeldClaim`]): nothing of that build's
//! transition happened, so the clock owes it again rather than the build holding a claim
//! nobody is honouring.
//!
//! Every claimed run is RECORDED, whatever it came to ([`performed_run`]): a run that is lost
//! outright ends its build on the build's own `FAULT` rather than leaving a record no reader
//! can ever report an outcome for.
//!
//! What one run costs is bounded before it starts: the bytes a source or cache object
//! contributes ([`super::build_source`], [`super::build_cache`]), the entries and the
//! expansion of the archive they arrive in ([`super::source_archive`]), the working tree
//! the commands write, and the command budget every command of the buildspec spends
//! (`::service_common::posix_shell_session`), whatever form that command takes — and what it
//! costs the CALLER is bounded too: the claims one pass may hold ([`UnhandedClaims`]) and the
//! runs this process performs at once ([`super::build_queue`]).

use ::std::time::Duration;

use ::smithy_server_runtime::EmbeddedEmulator;

use super::{
    artifact_upload, build_cache, build_secrets, build_source, now_millis, BuildRun, BuildSeed,
    ComAmazonawsCodebuildCodebuild20161006State,
};
use crate::ops::types::{Build, BuildArtifacts, BuildPhase, PhaseContext, ProjectArtifacts};

/// What a build whose run did not come back at all reports, as the phase that provisions it
/// states the condition. AWS publishes no sentence for it — a real build environment is a
/// container CodeBuild starts — so it states the condition in this service's own terms.
const RUN_DID_NOT_ANSWER_MESSAGE: &str =
    "The build environment stopped answering, so no outcome of this build's commands was \
     recorded";

/// How many of these background settles ONE STORE has performed at once.
///
/// A counted slot is taken out of the store before one is started and given back however it
/// ends, so the tasks a client can have this service performing are bounded by this rather than
/// by how often it calls. It is [`super::build_queue::MAX_RUNS_IN_FLIGHT`]: what such a task
/// does is perform the runs the store owes, no more of which are performed at once than that, so
/// a further task could do nothing a waiting one is not already there to do. A mint that finds
/// no slot free starts none and leaves the run OWED — the next reader materialises it exactly as
/// it did before — so nothing of the build is lost.
const MAX_SETTLES_IN_FLIGHT: usize = super::build_queue::MAX_RUNS_IN_FLIGHT;

/// One counted slot of [`MAX_SETTLES_IN_FLIGHT`], given back when the task holding it ends —
/// however it ends, since the slot is dropped with the task.
struct SettleSlot {
    /// The store the slot was taken out of.
    state: ::engine::ServiceState<ComAmazonawsCodebuildCodebuild20161006State>,
}

impl SettleSlot {
    /// A free slot of `state`, or `None` when that store is already having as many settles
    /// performed as it has at once.
    fn taken(
        state: &::engine::ServiceState<ComAmazonawsCodebuildCodebuild20161006State>,
    ) -> Option<Self> {
        let mut held = state.lock();
        if held.settles_in_flight >= MAX_SETTLES_IN_FLIGHT {
            return None;
        }
        held.settles_in_flight = held.settles_in_flight.saturating_add(1);
        drop(held);
        Some(Self {
            state: state.clone(),
        })
    }
}

impl Drop for SettleSlot {
    fn drop(&mut self) {
        let mut held = self.state.lock();
        held.settles_in_flight = held.settles_in_flight.saturating_sub(1);
    }
}

/// One build whose run the clock owes, claimed out of the store
/// ([`ComAmazonawsCodebuildCodebuild20161006State::claim_due_build_runs`]) by the
/// operation that is performing it.
#[derive(Debug, Clone)]
pub struct ClaimedRun {
    /// The id the store keys this build by, which is the id the build reports.
    pub id: String,
    /// The build's record as it stands, which is what the run is driven from.
    pub build: Build,
    /// The project this build belongs to, read off the record or off the id it is keyed
    /// by, so the cache it carries is scoped to a project rather than to nothing.
    pub project_name: String,
    /// The destination of the build's primary output artifacts.
    pub artifacts: Option<ProjectArtifacts>,
    /// The destinations of its secondary output artifacts.
    pub secondary_artifacts: Vec<ProjectArtifacts>,
    /// Epoch millis the build was started at.
    pub start_millis: i64,
    /// Epoch millis its terminal transition became due at.
    pub due_millis: i64,
    /// Whether this build may restore its project's cache: a project whose cache was
    /// reset after the last save has nothing a build may restore.
    pub cache_restorable: bool,
    /// The CREDENTIAL this run's calls to another service are signed with: the session
    /// CodeBuild assumed the project's service role in for this build
    /// ([`super::build_role_session`]), minted by the call that claimed the run, where the
    /// credential store is. `None` where this emulator can establish nothing about the role.
    pub role_session: Option<super::build_role_session::BuildRoleSession>,
}

/// The claims ONE PASS took that no task holds yet, given back as a group if this call never
/// hands them over.
///
/// A pass claims every run it is about to perform under one guard and then hands each to a task
/// of its own ([`settle_due_builds`]). Between those two points the claims belong to the CALL,
/// and what the call does there reaches other services — the metrics a completed build is
/// metered by, the interface a build runs on, the session each run acts in — so it is the one
/// window where a step can fail before any task exists. A claim left behind there is held by
/// nobody: nothing records that build, nothing owes it another run, and every later read reports
/// it `IN_PROGRESS` in its `QUEUED` phase for the rest of this emulator's life. So the claims are
/// given BACK if this call does not reach the task that would honour them, which is the state the
/// build was in before the claim — waiting for capacity, holding none — and the next pass owes it
/// its run again.
struct UnhandedClaims<'a> {
    /// The store the claims live in.
    state: &'a ::engine::ServiceState<ComAmazonawsCodebuildCodebuild20161006State>,
    /// The builds this pass claimed that no task holds yet.
    ids: Vec<String>,
}

impl UnhandedClaims<'_> {
    /// Stop holding the claim on `id`, because the task that performs its run now does
    /// ([`HeldClaim`]).
    fn handed(&mut self, id: &str) {
        self.ids.retain(|held| held != id);
    }
}

impl Drop for UnhandedClaims<'_> {
    fn drop(&mut self) {
        if self.ids.is_empty() {
            return;
        }
        let mut guard = self.state.lock();
        for id in &self.ids {
            guard.release_claimed_run(id);
        }
    }
}

/// The claim ONE RUN holds on the build it is performing, given back only if the task
/// performing it dies without recording what it answered.
///
/// The claim exists so that two calls which arrive together run one build once
/// ([`ComAmazonawsCodebuildCodebuild20161006State::due_builds`]), and it is the running
/// build's own once the run has been recorded. In between it belongs to the run: the task that
/// performs it holds this guard, so a run that is lost — a panic — leaves the transition the
/// clock owes that build owed exactly as it was before the claim
/// ([`ComAmazonawsCodebuildCodebuild20161006State::release_claimed_run`]), and the next pass
/// over the queue owes it again. Without that, a build would hold a claim nobody is honouring
/// and report `IN_PROGRESS` for ever, however often it is read, never reaching a terminal
/// `buildStatus` at all.
///
/// The guard lives in the RUN'S OWN task and not in the call that admitted the build, which is
/// what keeps one build's run to one: a caller that stops waiting for its answer does not take
/// the run with it ([`settle_due_builds`]), so nothing a caller does can start a second run of
/// a build whose first one is still being performed, and what a run does happens once. It is
/// also why every run a pass claims is handed to its task before that call awaits anything: a
/// claim that no task holds yet is a claim a caller can lose.
struct HeldClaim<'a> {
    /// The store the claim lives in.
    state: &'a ::engine::ServiceState<ComAmazonawsCodebuildCodebuild20161006State>,
    /// The id the store keys the claimed build by.
    id: &'a str,
    /// Set once this run has been recorded, which is when the claim stops being the run's to
    /// give back.
    recorded: bool,
}

impl Drop for HeldClaim<'_> {
    fn drop(&mut self) {
        if self.recorded {
            return;
        }
        self.state.lock().release_claimed_run(self.id);
    }
}

/// Run every build whose run the clock owes and which needs the object store, and record
/// what each one answered.
///
/// Called from an operation that is about to READ or decide on a build, with no guard of
/// the store held: it takes the lock itself, once to claim the runs and once per run to
/// record it, and the steps between them are calls to another emulated service. `engine` is
/// the shared engine those services' own stores live in, which is what the verdicts a build's
/// environment turns on are asked of ([`super::build_secrets`]).
///
/// Each run is performed by a TASK OF ITS OWN, and every run this pass claimed is handed to
/// its task BEFORE this call awaits anything: a caller that waits is told what each build came
/// to, and a caller that goes away — an abandoned or timed-out request, whose future this
/// service stops driving — leaves every run with its task, which still records it. The build
/// therefore advances on the clock rather than inside the request that happened to read it, and
/// it does so ONCE: the claim a run holds is resolved by the task that performs it
/// ([`HeldClaim`]), so however many calls a client abandons, one build has one run — and no
/// build is left holding a claim no task is honouring, which is the state a reader would report
/// as `IN_PROGRESS` for ever.
///
/// `ctx` is the request this pass is performed from: beside the in-process transport the run's
/// own calls travel over, it carries the credential store the session each run acts in is
/// minted through ([`super::build_role_session`]) — which the task performing a run cannot
/// reach, since it holds nothing of the request.
pub async fn settle_due_builds<Eng: Send + Sync + 'static>(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    engine: &::std::sync::Arc<Eng>,
    state: &::engine::ServiceState<ComAmazonawsCodebuildCodebuild20161006State>,
    region: &str,
) {
    let callback = ctx.callback();
    // Where every build now stands: the ones a machine is free for are admitted here, the
    // ones still running report the phase they are in, and the ones whose queue window ran
    // out end here ([`super::build_queue`]).
    let due = state.lock().due_builds(now_millis());
    // The claims this pass just took, held until each one is handed to the task that honours
    // it ([`UnhandedClaims`]): nothing between the claim and that task may leave a build
    // claimed by nobody.
    let mut unhanded = UnhandedClaims {
        state,
        ids: due.runs.iter().map(|run| run.id.clone()).collect(),
    };
    // What each build this pass ENDED without a run of its own is metered by — a queue window
    // that ran out, a run whose window closed — goes into the CloudWatch store of the SAME
    // engine, with this service's own store no longer held: a client watching build health
    // over time reads that series rather than the build record ([`super::build_metrics`]).
    super::build_metrics::publish_completed_builds(&**engine, &due.completed);
    // The interface each build just admitted onto a machine reaches its project's VPC through
    // is created in the store that OWNS interfaces, and the one each FINISHED build ran on is
    // torn down there, with this service's own store no longer held: a build of a
    // VPC-configured project runs inside that VPC from the instant its environment is
    // provisioned until it has finished ([`super::build_network_interface`]). Made before the
    // runs below are performed, so the identity is on the record by the time this call reports
    // the build.
    super::build_network_interface::settle_build_network_interfaces(&**engine, state, region);
    // EVERY run this pass claimed is handed to a task of its own HERE, before this call awaits
    // anything at all. The claims were taken together, under the one guard
    // ([`ComAmazonawsCodebuildCodebuild20161006State::due_builds`], which bounds how many one
    // pass takes), so a run still waiting for
    // its turn is a run some build is already claimed for: a call that stops being driven
    // between two of them — a request past the deadline the server gives one, a client that
    // went away — would leave each run it never reached claimed by NOBODY, and those builds
    // would report `IN_PROGRESS` for ever however often they are read, which is the one state
    // a claim may never be left in ([`ComAmazonawsCodebuildCodebuild20161006State::release_claimed_run`]).
    // Spawning them all before the first await is what makes a claim and the task that honours
    // it inseparable, and it is what the builds of an account do anyway: they run alongside
    // each other rather than one after another.
    let performing: Vec<_> = due
        .runs
        .into_iter()
        .map(|mut run| {
            // The credential this run's own calls are signed with: the session CodeBuild
            // assumed the project's service role in for this build, minted HERE because the
            // credential store lives on the request and the task that performs the run does
            // not hold the request ([`super::build_role_session`]). It is minted once per run,
            // which is once per build: the run was claimed out of the store above.
            run.role_session = super::build_role_session::build_role_session(
                &**engine,
                ctx.credential_store(),
                run.build.service_role.as_deref(),
                &run.id,
                &super::project_arn(region, &run.project_name),
                ::std::time::SystemTime::now(),
            );
            // From here this run belongs to its own task, which resolves the claim it holds.
            unhanded.handed(&run.id);
            ::tokio::spawn({
                // What the run is performed with, held by the task rather than by the request:
                // the store, the engine the services it calls live in, the emulator those calls
                // are dispatched through, and the Region they are made in.
                let callback = callback.clone();
                let engine = ::std::sync::Arc::clone(engine);
                let state = state.clone();
                let region = region.to_string();
                async move {
                    // The claim this run holds, given back only if this task dies before
                    // recording what the run answered ([`HeldClaim`]).
                    let mut claim = HeldClaim {
                        state: &state,
                        id: &run.id,
                        recorded: false,
                    };
                    let recorded = performed_run(&callback, &engine, &region, &run, &state).await;
                    let completed: Vec<_> = state
                        .lock()
                        .record_build_run(&run, &region, recorded)
                        .into_iter()
                        .collect();
                    claim.recorded = true;
                    // What the build this run ENDED is metered by, and the state changes it
                    // materialised, are published by the task that performed it — so a build
                    // whose caller went away is metered and published exactly as one whose
                    // caller waited ([`super::build_metrics`], [`super::build_events`]).
                    super::build_metrics::publish_completed_builds(&*engine, &completed);
                    super::build_events::publish_build_state_changes(&callback, &state, &region)
                        .await;
                }
            })
        })
        .collect();
    // The runs this call is still waiting for are waited for here, so the answer this call
    // gives is the one each build came to. A caller that is no longer waiting drops this
    // future, and the tasks above go on without it.
    for performed in performing {
        let _ = performed.await;
    }
    // The interface of every build the runs above FINISHED is torn down here, before this call
    // answers: a build that has finished runs nothing in its VPC any more, so a client that
    // polled the build until it was done and then takes its subnet and security groups down
    // finds the interface already gone ([`super::build_network_interface`]).
    super::build_network_interface::settle_build_network_interfaces(&**engine, state, region);
    // Every build state change a concurrent call left unpublished goes onto the account's
    // default EventBridge bus, with this service's own store no longer held: a client that
    // gates on build state reads the events rather than the build record
    // ([`super::build_events`]).    // the build record ([`super::build_events`]).
    super::build_events::publish_build_state_changes(callback, state, region).await;
}

/// How long the task that performs this store's due runs waits before each of its passes.
///
/// The span a build's environment is provisioned in ([`super::BUILD_SETTLE_MILLIS`]): a build is
/// owed its run one such span after the call that minted it, and a batch is owed one per level
/// of the builds it fans out into, so a pass per span reaches each of them as it falls due.
const SETTLE_ROUND_PAUSE: Duration =
    Duration::from_millis(super::BUILD_SETTLE_MILLIS.unsigned_abs());

/// How many passes that task makes before it leaves the rest to whoever reads next.
///
/// A build is owed its run one span after it was minted and a batch's deepest level one span per
/// level, which is what this has to cover ([`super::batch_fan_out`] bounds a batch's levels); past
/// it the transition is still owed and still materialised by the next read, so the ceiling delays
/// nothing a client can observe and bounds what one started build costs when nobody looks again.
const SETTLE_ROUNDS: usize = 8;

/// Perform the runs this store owes AS THEY FALL DUE, from a task of this emulator's own rather
/// than from the next request that happens to read a build.
///
/// # The rule this implements
///
/// A build is WORK AWS performs, not a status it reports: `StartBuild` "starts running a build"
/// and the build then runs, walks its phases and settles on a terminal `StatusType` whether or
/// not any client looks at it. So a client that starts a build, waits, and reads it ONCE — a CI
/// script that sleeps before it reports, a waiter whose first poll is also its last — reads the
/// outcome its build came to, exactly as it does on AWS. A build whose run only happens inside
/// the request that reads it is a build nothing ever ran.
///
/// Called by every operation that MINTS a build, with no guard of this service's store held. The
/// task it spawns waits out the span a build's environment is provisioned in and then performs
/// the runs the clock owes ([`settle_due_builds`]) — the same pass a reader makes, so a run
/// happens once however the two interleave: the claim is what decides which of them performs it.
/// Nothing a request does waits for this task, and a reader still materialises what the clock
/// owes, so a build settles whether the task reached it or not.
///
/// What one of these costs is bounded on both axes: how long one lasts ([`SETTLE_ROUNDS`] of
/// [`SETTLE_ROUND_PAUSE`], ending as soon as the store owes nothing) and HOW MANY this process
/// performs at once ([`MAX_SETTLES_IN_FLIGHT`], a counted slot taken before the task is started
/// and given back with it). A call that finds no slot free starts none: the run stays owed, and
/// the next reader materialises it exactly as it did before this existed.
pub fn settle_due_builds_in_the_background<Eng: Send + Sync + 'static>(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    engine: &::std::sync::Arc<Eng>,
    state: &::engine::ServiceState<ComAmazonawsCodebuildCodebuild20161006State>,
    region: &str,
) {
    // The slot this task holds for as long as it runs, taken BEFORE it is started so no number
    // of calls can start more of them than this process performs at once.
    let Some(slot) = SettleSlot::taken(state) else {
        ::tracing::warn!(
            performing = MAX_SETTLES_IN_FLIGHT,
            "this account is already settling as many builds in the background as this service \
             does at once, so the runs it owes are left to whoever reads them next"
        );
        return;
    };
    // What a pass needs, held by the task rather than by the request it was started from: the
    // in-process transport its calls travel over, the identity this service serves under, the
    // engine the services it calls live in, this store, and the Region the calls are made in.
    let callback = ctx.callback().clone();
    let identity = ctx.identity().clone();
    let engine = ::std::sync::Arc::clone(engine);
    let state = state.clone();
    let region = region.to_string();
    ::tokio::spawn(async move {
        // Held by the task, so the slot is given back however the task ends.
        let _slot = slot;
        for _ in 0..SETTLE_ROUNDS {
            ::tokio::time::sleep(SETTLE_ROUND_PAUSE).await;
            // Nothing is owed any more: every build of this store has reached its outcome or is
            // already being performed, so there is nothing for a pass to admit.
            if !state.lock().owes_a_run() {
                break;
            }
            // The request such a pass is performed from, built here because this task holds none:
            // a pass reads the in-process transport and the credential store off it, and both
            // belong to the emulator rather than to any one request.
            let (parts, ()) = ::http::Request::new(()).into_parts();
            let ctx = ::smithy_server_runtime::OperationContext::new(
                &parts,
                &identity,
                callback.clone(),
            );
            settle_due_builds(&ctx, &engine, &state, &region).await;
        }
    });
}

/// What one build's run came to, as the store records it.
#[derive(Debug, Clone)]
pub struct RecordedRun {
    /// What running the build answered: its status, its phases and its exported
    /// variables.
    pub run: BuildRun,
    /// What the build reports for its primary output artifacts once they were put at
    /// their destination — `None` for a build that put none there.
    pub artifacts: Option<BuildArtifacts>,
    /// The same for each of its secondary output artifacts, by the identifier that
    /// addresses one.
    pub secondary_artifacts: Vec<(String, BuildArtifacts)>,
    /// The instant this build's cache was saved at — `None` when it saved none.
    pub cache_saved_millis: Option<i64>,
    /// The report runs this build produced, one per report group its buildspec declared —
    /// empty for a build that declared none, or one that never ran its commands.
    pub reports: Vec<super::ReportRun>,
    /// How the build addresses the compressed log object its Amazon S3 delivery wrote
    /// ([`super::build_log_object`]) — `None` for a build that delivered its log to no
    /// bucket, or whose role did not let it write there.
    pub log_object: Option<super::DeliveredLogObject>,
}

/// How many SECONDARY sources one build fetches: the most a build may be given, which is the
/// model's own bound on the list that carries them
/// (`smithy_query(query="shape",shape="ProjectSources")`: `@length(max: 12)`, on
/// `secondarySources` and on `StartBuild`'s `secondarySourcesOverride` alike).
///
/// Applied HERE as well as at the front door because this is where the sources are fetched:
/// each one is an archive of its own, so what a build's input comes to is this count times
/// what one archive may contribute ([`MAX_SOURCE_TREE_BYTES`]), and the product is what has to
/// be bounded.
const MAX_SECONDARY_SOURCES: usize = 12;

/// How many bytes ONE build's sources may contribute to its working tree, across the primary
/// source and every secondary one.
///
/// CHOSEN, not an AWS limit: the archives are caller-supplied and are held in this process
/// until the build's commands have run, so what all of them come to is bounded here as well as
/// per archive (`super::build_source`). A source reached once this much is already seeded is
/// not unpacked at all, so the sources cannot be multiplied into the tree one at a time. Far
/// above any real source tree, and the working tree the files are then seeded into has bounds
/// of its own (`::service_common::posix_shell_session::Bounds`).
const MAX_SOURCE_TREE_BYTES: usize = 16 * 1024 * 1024;

/// What the files seeded into a build's working tree come to so far, as one of them accounts
/// for its path and its contents — what [`MAX_SOURCE_TREE_BYTES`] bounds.
fn seeded_bytes(files: &[(String, String)]) -> usize {
    files
        .iter()
        .map(|(path, contents)| path.len().saturating_add(contents.len()))
        .sum()
}

/// Whether `identifier` is one CodeBuild accepts as a source identifier, and so one a source
/// DIRECTORY of the build's tree is named by: "the identifier can only contain alphanumeric
/// characters and underscores, and must be less than 128 characters in length"
/// (`smithy_query(query="shape",shape="ProjectSource")`, `sourceIdentifier`).
///
/// It is the identifier that names the directory a secondary source is unpacked into, so a
/// value outside that set names no directory at all — nothing of such a source is unpacked,
/// and no value of it can reach a path of the tree.
fn is_source_identifier(identifier: &str) -> bool {
    !identifier.is_empty()
        && identifier.len() < MAX_SOURCE_IDENTIFIER_LENGTH
        && identifier
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

/// The length a source identifier must be under; see [`is_source_identifier`].
const MAX_SOURCE_IDENTIFIER_LENGTH: usize = 128;

/// What the provisioning phase reports for a build whose command session could not be
/// started at all: the environment it was to run in was not provisioned, so no command of it
/// ran and nothing is claimed about any.///
/// AWS publishes no sentence for it — a real build environment is a container CodeBuild
/// starts — so it states the condition in this service's own terms.
const SESSION_NOT_STARTED_MESSAGE: &str =
    "The build environment's command session could not be started, so no command of this \
     build ran";

/// Run `claimed`'s buildspec, on a thread of the runtime's BLOCKING pool.
///
/// The session the commands run in is synchronous and the tools its commands use make calls
/// of their own ([`super::build_tools`]), so the commands are performed off the runtime's
/// workers: a call is then driven by blocking that thread on the runtime handle, which a
/// worker may not do. `None` is a session nothing ran, which is reported as a build
/// environment that was not provisioned rather than as commands that did nothing.
async fn performed_commands(
    callback: &EmbeddedEmulator,
    region: &str,
    claimed: &ClaimedRun,
    seed: BuildSeed,
) -> Option<super::CommandRun> {
    // The tools this build's commands are given, carrying the role the build RUNS AS: every
    // call they make is authorized against that role's own permissions. What they write on
    // standard error is kept where this call can read it back, because the build's log
    // carries it ([`super::build_tools::ToolDiagnostics`]).
    let diagnostics = super::build_tools::ToolDiagnostics::default();
    let tools = super::BuildTools::new(
        callback,
        region,
        claimed.build.service_role.as_deref(),
        // Whether this build may run the container daemon at all, as its own environment
        // records it: `ProjectEnvironment$privilegedMode` "enables running the Docker daemon
        // inside a Docker container", and a build whose environment states nothing is one
        // that was not given it.
        claimed
            .build
            .environment
            .as_ref()
            .and_then(|environment| environment.privileged_mode)
            .unwrap_or(false),
        &claimed.id,
        &diagnostics,
    );
    let build = claimed.build.clone();
    let start_millis = claimed.start_millis;
    let due_millis = claimed.due_millis;
    let mut run = ::tokio::task::spawn_blocking(move || {
        super::run_commands(&build, start_millis, due_millis, seed, tools)
    })
    .await
    .ok()?;
    run.written.extend(diagnostics.lines());
    Some(run)
}

/// The IAM actions CodeBuild performs a build's log delivery under ("Actions defined by Amazon
/// CloudWatch Logs", IAM Service Authorization Reference): the stream the build's output goes
/// to is created, and the build's records are put into it. Both are taken on the stream's own
/// ARN, which is the one the build reports.
const LOG_DELIVERY_ACTIONS: [&str; 2] = ["logs:CreateLogStream", "logs:PutLogEvents"];

/// CodeBuild's own sentence for a build whose service role does not let it deliver the
/// build's output to CloudWatch Logs: the role it was to deliver as, the build it was
/// delivering for, and the refusal the delivery would have been answered with — which names
/// the action that was withheld and the stream it was withheld on.
fn log_delivery_withheld_message(role_arn: &str, build_arn: &str, refusal: &str) -> String {
    format!(
        "Service role {role_arn} does not allow AWS CodeBuild to create Amazon CloudWatch Logs \
         log streams for build {build_arn}. Error message: {refusal}"
    )
}

/// `Some(context)` when the permissions in force on `build`'s service role do NOT let
/// CodeBuild deliver the build's output to the stream the build reports — the context the
/// phase that provisions the build then carries — and `None` when they do, when the build
/// delivers to no stream at all, or when nothing is known about the role.
///
/// A build's log stream is provisioned as CodeBuild starts the build, BEFORE its source is
/// fetched and before any command of any phase runs: the build's own agent reports everything
/// it does into that stream, so a build whose role withholds a delivery action is one CodeBuild
/// does not run at all. The decision is the one every call made for a build goes
/// through ([`super::build_tools::role_withholds`]), asked of the stream's own ARN, so a role
/// that states no policies withholds nothing.
async fn withheld_log_delivery(
    callback: &EmbeddedEmulator,
    region: &str,
    build: &Build,
    build_id: &str,
) -> Option<PhaseContext> {
    let logs = build.logs.as_ref()?;
    // The stream's own ARN is the resource the delivery actions are granted on, and a build
    // whose CloudWatch delivery is DISABLED reports none: nothing is delivered for it, so no
    // permission on a stream is needed.
    let stream_arn = logs.cloud_watch_logs_arn.as_deref()?;
    let role_arn = build.service_role.as_deref()?;
    // The principal a refusal names is the session CodeBuild assumes the role in for this
    // build, the same one every other call made for it is refused as.
    let principal =
        super::role_session_arn(role_arn, build_id).unwrap_or_else(|| role_arn.to_string());
    for action in LOG_DELIVERY_ACTIONS {
        let Some(withheld) = super::build_tools::role_withholds(
            callback,
            region,
            role_arn,
            // The project this build belongs to, which the delivery carries as its condition
            // context: a grant on the role scoped to that project is decided against it.
            &super::build_tools::build_project_arn(region, build_id),
            action,
            stream_arn,
        )
        .await
        else {
            continue;
        };
        let refusal = ::service_common::iam_authorization::not_authorized_by_identity_policy(
            &principal,
            action,
            stream_arn,
            &withheld.reason(action),
        );
        let message = log_delivery_withheld_message(
            role_arn,
            &super::build_arn(region, build_id),
            &refusal,
        );
        return Some(super::build_source::client_error(&message));
    }
    None
}

/// Deliver what `build`'s commands wrote into the log group and stream the build REPORTS
/// ([`super::build_logs`]).
///
/// A build's output is delivered to CloudWatch Logs as the build runs — which is what makes
/// `logs.groupName`/`logs.streamName` the documented way to read why a build failed — so the
/// records go into the very group and stream the build's own record names, through the
/// workspace's one vended-logs write (`::service_common::cloudwatch_logs`). A build whose
/// delivery is DISABLED names no group or stream and nothing is delivered.
///
/// Whether the build's service role lets CodeBuild deliver there at all is decided before the
/// build runs ([`withheld_log_delivery`]), so a build that got this far has a stream its role
/// may write.
async fn deliver_log(
    callback: &EmbeddedEmulator,
    region: &str,
    build: &Build,
    records: &[String],
) {
    if records.is_empty() {
        return;
    }
    let Some(logs) = build.logs.as_ref() else {
        return;
    };
    let (Some(group), Some(stream)) = (logs.group_name.as_deref(), logs.stream_name.as_deref())
    else {
        return;
    };
    ::service_common::cloudwatch_logs::delivered_over(callback, region, group, stream, records)
        .await;
}

/// The lines the build's AGENT contributes to its log for `phases`: the state each phase it
/// reached ended in, and the context a phase that did not succeed carries.
///
/// A CodeBuild log is not only what the commands wrote: the agent writes the phase
/// transitions and the context of a phase that failed into the same stream, which is what
/// makes the log readable as the account of why a build ended as it did — including a build
/// whose commands never ran, whose whole account is the phase that stopped it. The two lines
/// are the agent's own (`Phase complete: <phase> State: <state>` and `Phase context status
/// code: <code> Message: <message>`); every value in them is the phase's own. A phase whose
/// context reports NOTHING (the empty context a phase that ended cleanly carries) has
/// nothing for the second line to say, so none is written for it.
fn agent_lines(phases: &[BuildPhase]) -> Vec<String> {
    let mut lines = Vec::new();
    for phase in phases {
        let Some(phase_type) = phase.phase_type.as_deref() else {
            continue;
        };
        if let Some(state) = phase.phase_status.as_deref() {
            lines.push(format!("Phase complete: {phase_type} State: {state}"));
        }
        for context in phase.contexts.iter().flatten() {
            let status_code = context.status_code.clone().unwrap_or_default();
            let message = context.message.clone().unwrap_or_default();
            if status_code.is_empty() && message.is_empty() {
                continue;
            }
            lines.push(format!(
                "Phase context status code: {status_code} Message: {message}"
            ));
        }
    }
    lines
}

/// What to record for one claimed build, WHATEVER its run came to: what the run answered
/// ([`perform`]), and the build's own `FAULT` when the task performing it was LOST.
///
/// Every claimed run is recorded, because a claim that is neither recorded nor given back is a
/// build no reader can ever report an outcome for: the run is performed in a task of its OWN
/// here, so a run that is lost outright — a step of it that could not be carried through — is
/// still an answer this call has for the build. The build then ENDS, on the one `StatusType`
/// value a build the service could not carry through reports ([`super::run_faulted`]), rather
/// than resting in its `QUEUED` phase for the rest of the emulator's life.
async fn performed_run<Eng: Send + Sync + 'static>(
    callback: &EmbeddedEmulator,
    engine: &::std::sync::Arc<Eng>,
    region: &str,
    claimed: &ClaimedRun,
    state: &::engine::ServiceState<ComAmazonawsCodebuildCodebuild20161006State>,
) -> RecordedRun {
    let performing = ::tokio::spawn({
        let callback = callback.clone();
        let engine = ::std::sync::Arc::clone(engine);
        let region = region.to_string();
        let claimed = claimed.clone();
        let state = state.clone();
        async move { perform(&callback, &*engine, &region, &claimed, &state).await }
    });
    match performing.await {
        Ok(recorded) => recorded,
        // The run answered nothing at all: the task performing it was lost, so this build has
        // no account of itself to record, which is what its `FAULT` states.
        Err(lost) => {
            ::tracing::warn!(
                build = %claimed.id,
                %lost,
                "a build's run answered nothing, so the build is ended on its own fault"
            );
            RecordedRun {
                run: super::run_faulted(
                    claimed.start_millis,
                    claimed.due_millis,
                    RUN_DID_NOT_ANSWER_MESSAGE,
                ),
                artifacts: None,
                secondary_artifacts: Vec::new(),
                // Nothing this build did is claimed, so nothing it would have produced is
                // reported: no artifacts, no cache, no report run and no log object.
                cache_saved_millis: None,
                reports: Vec::new(),
                log_object: None,
            }
        }
    }
}

/// Perform one claimed build's run: its input, its commands, and its output.
///
/// `state` is this service's own store, read (and never held across a call) for the one step
/// that needs what the ACCOUNT holds rather than what the build carries: where the report runs
/// this build produced have to be exported to is a property of the report groups those runs
/// belong to ([`super::report_exports`]).
async fn perform<Eng: Send + Sync + 'static>(
    callback: &EmbeddedEmulator,
    engine: &Eng,
    region: &str,
    claimed: &ClaimedRun,
    state: &::engine::ServiceState<ComAmazonawsCodebuildCodebuild20161006State>,
) -> RecordedRun {
    let project_name = claimed.project_name.as_str();
    let mut seed = BuildSeed::default();
    // The stream the build's output is delivered to is provisioned before anything of the
    // build happens, because every later step reports what it did into it: a build whose role
    // does not let CodeBuild deliver there gets no environment at all — nothing runs, nothing
    // is delivered, and the phase that provisions it carries why.
    if let Some(context) =
        withheld_log_delivery(callback, region, &claimed.build, &claimed.id).await
    {
        return RecordedRun {
            run: super::environment_failure(claimed.start_millis, claimed.due_millis, context),
            artifacts: None,
            secondary_artifacts: Vec::new(),
            cache_saved_millis: None,
            // Nothing of this build ran, so it produced no result file to read a report run
            // from.
            reports: Vec::new(),
            // Nothing of this build ran, so it wrote no log to deliver anywhere.
            log_object: None,
        };
    }
    // The variables the build environment is given come first: they are in place before the
    // first command of any phase runs, and one that names a value another service holds is
    // substituted with that value. An environment that could not be given them is a build
    // that runs nothing — no source is fetched, no command runs and nothing is put anywhere.
    match build_secrets::resolve_environment(callback, engine, region, &claimed.build).await {
        build_secrets::ResolvedEnvironment::Resolved(resolved) => {
            seed.resolved_variables = resolved;
        }
        build_secrets::ResolvedEnvironment::Refused(context) => {
            return RecordedRun {
                run: super::environment_failure(claimed.start_millis, claimed.due_millis, context),
                artifacts: None,
                secondary_artifacts: Vec::new(),
                cache_saved_millis: None,
                // Nothing of this build ran, so it produced no result file to read a report
                // run from.
                reports: Vec::new(),
                // Nothing of this build ran, so it wrote no log to deliver anywhere.
                log_object: None,
            };
        }
    }
    // The build's own source, at the version the build was started with: the pinned
    // object when it names one, whatever the object holds now.
    if let Some(source) = claimed.build.source.as_ref() {
        match build_source::download(
            callback,
            region,
            source,
            claimed.build.source_version.as_deref(),
        )
        .await
        {
            build_source::SourceDownload::NotAnObject => {}
            build_source::SourceDownload::Unpacked(files) => seed.files.extend(files),
            build_source::SourceDownload::Refused(context) => {
                seed.source_failure = Some(context);
            }
        }
    }
    // Each SECONDARY source the build runs with, at its own pinned version: a build may be
    // given several sources, and each one is unpacked into the directory its own
    // `sourceIdentifier` names rather than over the primary source's files — which is what
    // `CODEBUILD_SRC_DIR_<identifier>` names for the build's commands
    // ([`super::session_variables`]).
    //
    // How many are fetched and how much they may contribute are bounded here
    // ([`MAX_SECONDARY_SOURCES`], [`MAX_SOURCE_TREE_BYTES`]): the sources are a
    // caller-supplied list and each one is an archive of its own, so what the build's input
    // comes to is the PRODUCT of the two and is capped as one.
    for source in claimed
        .build
        .secondary_sources
        .iter()
        .flatten()
        .take(MAX_SECONDARY_SOURCES)
    {
        let Some(identifier) = source
            .source_identifier
            .as_deref()
            .map(str::trim)
            .filter(|identifier| is_source_identifier(identifier))
        else {
            // A source whose identifier is not one CodeBuild accepts names no directory of
            // the build's tree, so nothing of it is unpacked anywhere.
            ::tracing::debug!(
                identifier = ?source.source_identifier,
                build = %claimed.id,
                "a build's secondary source carries no identifier a source directory is named by"
            );
            continue;
        };
        if seeded_bytes(&seed.files) >= MAX_SOURCE_TREE_BYTES {
            ::tracing::debug!(
                build = %claimed.id,
                "a build's sources came to more than its working tree is given, so the rest are \
                 not unpacked"
            );
            break;
        }
        let version = claimed
            .build
            .secondary_source_versions
            .iter()
            .flatten()
            .find(|pinned| pinned.source_identifier.trim() == identifier)
            .map(|pinned| pinned.source_version.clone());
        match build_source::download(callback, region, source, version.as_deref()).await {
            build_source::SourceDownload::NotAnObject => {}
            build_source::SourceDownload::Unpacked(files) => {
                seed.files.extend(
                    files
                        .into_iter()
                        .map(|(path, contents)| (format!("{identifier}/{path}"), contents)),
                );
            }
            // A source the build was to run on and could not obtain is the same failure of
            // the same phase, whichever of its sources it was: the FIRST one is what that
            // phase reports.
            build_source::SourceDownload::Refused(context) => {
                seed.source_failure = seed.source_failure.or(Some(context));
            }
        }
    }
    // The cache the project carries, unless it was reset after the cache was written: a
    // build started after `InvalidateProjectCache` restores nothing saved before it. WHICH
    // cache object that is depends on the paths this build's own buildspec declares — the
    // cache version ([`super::build_cache::cache_object`]) — so the specification is read for
    // them here, from the source tree the build was just given.
    let cache = claimed.build.cache.clone().unwrap_or_default();
    let cache_paths = super::buildspec::declared_cache_paths(
        super::buildspec::declared_buildspec(&claimed.build),
        &seed.files,
    );
    if claimed.cache_restorable {
        seed.files.extend(
            build_cache::restore(callback, region, &cache, project_name, &cache_paths).await,
        );
    }

    // The specification's OWN references: a buildspec declares variables that name a value
    // another service holds (`env/parameter-store`, `env/secrets-manager`) beside the ones it
    // carries in the clear, and the build's commands read each under the name the buildspec
    // gave it. They are resolved here rather than beside the environment's own variables
    // because the specification is read from the source tree, which is in hand only now — and
    // a reference the role may not read, or that names nothing, leaves the build a
    // specification it cannot be prepared from, which is what the phase that reads it reports.
    let declared_references = super::buildspec::declared_references(
        &claimed.build,
        super::buildspec::declared_buildspec(&claimed.build),
        &seed.files,
        claimed.start_millis,
        &seed.resolved_variables,
    );
    if !declared_references.is_empty() {
        match build_secrets::resolve_buildspec_references(
            callback,
            engine,
            region,
            &claimed.build,
            &declared_references,
        )
        .await
        {
            build_secrets::ResolvedEnvironment::Resolved(resolved) => {
                seed.resolved_spec_variables = resolved;
            }
            build_secrets::ResolvedEnvironment::Refused(context) => {
                seed.source_failure = seed.source_failure.or(Some(context));
            }
        }
    }

    // What the environment resolved, kept for the delivery below: a value another service
    // holds is withheld from the build's log, whatever a command of the build wrote.
    let resolved_variables = seed.resolved_variables.clone();
    let resolved_spec_variables = seed.resolved_spec_variables.clone();
    let run = match performed_commands(callback, region, claimed, seed).await {
        Some(run) => run,
        None => {
            // The session the build's commands run in could not be started at all, so no
            // command of this build ran: that is the environment this build was to be given
            // not having been provisioned, which is the phase that reports it.
            return RecordedRun {
                run: super::environment_failure(
                    claimed.start_millis,
                    claimed.due_millis,
                    super::build_source::client_error(SESSION_NOT_STARTED_MESSAGE),
                ),
                artifacts: None,
                secondary_artifacts: Vec::new(),
                cache_saved_millis: None,
                reports: Vec::new(),
                // Nothing of this build ran, so it wrote no log to deliver anywhere.
                log_object: None,
            };
        }
    };
    // What the commands wrote, and what the agent says about the phases they ran in, goes
    // where the build says its output goes — before anything else is decided about the
    // build: the log is how a client reads WHY a build ended as it did, including a build
    // that ended at the phase that just failed. A value the environment RESOLVED is withheld
    // from what is delivered, however a command of the build came to write it
    // ([`build_secrets::masked_records`]).
    let mut records = run.written.clone();
    records.extend(agent_lines(&run.phases));
    let records = build_secrets::masked_records(
        &[&resolved_variables, &resolved_spec_variables],
        &records,
    );
    // As WHOM this build writes everything it puts in the object store: the role it runs as,
    // and the session CodeBuild assumes that role in for it — the same principal every other
    // call made for the build is authorized and refused as. A build that names no role is
    // authorized against nothing. Composed here because the FIRST object a build writes is its
    // own log file; its artifacts and its exported report data are written as the same
    // identity below.
    let identity = claimed
        .build
        .service_role
        .as_deref()
        .map(|role_arn| artifact_upload::UploadIdentity {
            role_arn: role_arn.to_string(),
            principal: super::role_session_arn(role_arn, &claimed.id)
                .unwrap_or_else(|| role_arn.to_string()),
            // The project this build belongs to, which the write states in its condition
            // context: a grant on the role scoped to that project is decided against it
            // (`super::build_tools::BuildPrincipal`).
            project_arn: super::project_arn(region, project_name),
            // And the credential the write is SIGNED with, so the store decides it as a write
            // by that very session rather than by the emulator itself.
            session: claimed.role_session.clone(),
        });
    deliver_log(callback, region, &claimed.build, &records).await;
    // The same log also goes to the BUCKET the build's log configuration names, when that
    // delivery is enabled: ONE compressed object at the configured location, written as the
    // build, which the build then addresses ([`super::build_log_object`]).
    let log_object = match super::s3_log_destination(
        claimed.build.logs.as_ref(),
        &claimed.id,
        claimed.build.encryption_key.as_deref(),
    ) {
        Some(destination) => {
            super::deliver_log_object(callback, region, &destination, &records, identity.as_ref())
                .await
        }
        None => None,
    };

    // The report runs the buildspec declared are read from the result files the commands
    // wrote, which is part of the build's own finishing work: a build a phase failure ABORTED
    // does that work too, so a test report is produced for the build whose tests failed it
    // exactly as for one that passed. A build that never got a specification declared no
    // report at all.
    let reports = run.spec.as_ref().map_or_else(Vec::new, |spec| {
        super::report_runs(
            &spec.reports,
            &run.produced,
            // Where those files are: the directory the build's compute type runs its
            // commands in, which is what makes the path a run reports for a file it read the
            // path that file has in the build environment.
            super::buildspec::build_environment(&claimed.build).source_directory,
        )
    });

    // Nothing is put anywhere for a build that never reached its own finishing work.
    if !run.reached_output {
        return RecordedRun {
            run: super::finish_build(run, None),
            artifacts: None,
            secondary_artifacts: Vec::new(),
            cache_saved_millis: None,
            reports,
            log_object,
        };
    }
    let spec = run.spec.clone();
    let produced = run.produced.clone();
    // The id the store keys this build by, which is the id it reports: the destination's
    // namespace is composed from it, so it is never an empty segment.
    let build_id = claimed.id.as_str();

    // The primary destination, and then each secondary one: the same upload, each taking
    // the files the buildspec declared for it.
    //
    // The key the output is SEALED under is the build's own `encryptionKey` — the override
    // applied over the project's value and over the account's managed key for the object
    // store, resolved when the build was started — and each destination decides for itself
    // whether it is sealed at all (`artifact_upload::sealing_key`).
    let build_key = claimed.build.encryption_key.as_deref();
    let mut refusal = None;
    let mut uploaded = None;
    if let Some(artifacts) = claimed.artifacts.as_ref() {
        if let Some(destination) = artifact_upload::destination_of(artifacts, build_id) {
            let reported = claimed.build.artifacts.clone().unwrap_or_default();
            match artifact_upload::upload(
                callback,
                region,
                artifact_upload::UploadTarget {
                    destination: &destination,
                    sealed_under: artifact_upload::sealing_key(artifacts, build_key),
                },
                &reported,
                spec.as_ref().and_then(|spec| spec.artifacts.as_ref()),
                &produced,
                identity.as_ref(),
            )
            .await
            {
                artifact_upload::ArtifactUpload::Uploaded(artifacts) => {
                    uploaded = Some(artifacts);
                }
                artifact_upload::ArtifactUpload::Refused(context) => refusal = Some(context),
            }
        }
    }
    let mut secondary_artifacts = Vec::new();
    for artifacts in &claimed.secondary_artifacts {
        let Some(destination) = artifact_upload::destination_of(artifacts, build_id) else {
            continue;
        };
        // The identifier is what addresses this destination's own files in the buildspec
        // (`artifacts/secondary-artifacts/<identifier>`), so a destination with none, or
        // one the buildspec declares no section for, has nothing declared to upload —
        // which the upload below reports as the client error it is.
        let identifier = artifacts.artifact_identifier.clone().unwrap_or_default();
        let reported = claimed
            .build
            .secondary_artifacts
            .iter()
            .flatten()
            .find(|reported| reported.artifact_identifier.as_deref() == Some(&identifier))
            .cloned()
            .unwrap_or_default();
        match artifact_upload::upload(
            callback,
            region,
            artifact_upload::UploadTarget {
                destination: &destination,
                sealed_under: artifact_upload::sealing_key(artifacts, build_key),
            },
            &reported,
            spec.as_ref()
                .and_then(|spec| spec.secondary_artifacts.get(&identifier)),
            &produced,
            identity.as_ref(),
        )
        .await
        {
            artifact_upload::ArtifactUpload::Uploaded(artifacts) => {
                secondary_artifacts.push((identifier, artifacts));
            }
            // One destination that took nothing fails the phase, exactly as the primary
            // one does: the build did not produce what it declared.
            artifact_upload::ArtifactUpload::Refused(context) => {
                refusal = refusal.or(Some(context));
            }
        }
    }

    // The RAW DATA of each report run this build produced goes where the group that run
    // belongs to is configured to export it, which is part of the same output work: the
    // objects are written as the build, so an export the role may not make is refused before
    // anything is written and the phase that puts the build's output carries the refusal —
    // exactly as an artifact object the same role may not put does. Where each run's raw data
    // goes is read off the store once, with no call made while it is held.
    let exports = {
        let held = state.lock();
        super::report_exports(&held, claimed, &reports)
    };
    for export in &exports {
        if let Some(context) =
            super::export_raw_data(callback, region, export, identity.as_ref()).await
        {
            refusal = refusal.or(Some(context));
        }
    }

    // The cache the next build of this project restores is saved by the build that ran,
    // from the paths its own buildspec declared.
    let cached = match spec.as_ref().map(|spec| spec.cache_paths.clone()) {
        Some(paths) if !paths.is_empty() => {
            build_cache::save(callback, region, &cache, project_name, &paths, &produced).await
        }
        _ => false,
    };

    RecordedRun {
        run: super::finish_build(run, refusal),
        artifacts: uploaded,
        secondary_artifacts,
        cache_saved_millis: cached.then_some(claimed.due_millis),
        reports,
        log_object,
    }
}
