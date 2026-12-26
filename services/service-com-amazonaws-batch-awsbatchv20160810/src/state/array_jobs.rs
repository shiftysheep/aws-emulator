// SPDX-License-Identifier: CC0-1.0

//! ARRAY jobs: the children a submit spawns, and the parent they add up to.
//!
//! `SubmitJob$arrayProperties`: "If you specify array properties for a job, it becomes an
//! array job", and `ArrayProperties$size` is "the size of the array job". AWS Batch answers
//! such a submit with one job id — the PARENT — and spawns `size` children under it, each
//! carrying its own `ArrayPropertiesDetail$index` ("the job index within the array that's
//! associated with this job"), which is the index its container reads to pick the shard of
//! work it owns. A child's id is the parent's own id with its index after a colon, which is
//! the form `ListJobs$arrayJobId` ("lists all child jobs from within the specified array")
//! and every job-addressing call take.
//!
//! The parent runs no container: `JobDetail$createdAt` documents the division — for a parent
//! it is "when the job entered the SUBMITTED state ... specifically at the time SubmitJob was
//! called", while for "array child jobs, this is when the child job was spawned by its
//! parent". So the parent's own status is what its children add up to: it reaches a terminal
//! status when every child has, `SUCCEEDED` when they all succeeded and `FAILED` otherwise,
//! and `ArrayPropertiesDetail$statusSummary` ("a summary of the number of array job children
//! in each available job status") is counted from the children's records on every read rather
//! than kept beside them, so it cannot drift from the jobs it counts.

use super::*;

/// The id of the child of `parent_id` at `index`: the parent's id, a colon and the index.
///
/// The form every array-aware member of the API uses — `ListJobs$arrayJobId` lists the
/// children of a parent id, and a child is described, cancelled and terminated under this
/// id like any other job.
pub fn array_child_job_id(parent_id: &str, index: i32) -> String {
    format!("{parent_id}:{index}")
}

/// The id a job-addressing call NAMES, with the array-child form read apart: the PARENT's
/// id for a `<parent>:<index>` reference, and the reference itself for any other.
///
/// The inverse of [`array_child_job_id`] for the purpose of the rules that govern the
/// SHAPE of an identifier ([`super::unsupported_identifier`]): a child's id is a job id
/// with its index after a colon, so the pattern a Batch identifier is held to governs the
/// part before that colon — exactly as a job definition's `name:revision` reference is
/// governed on its name ([`super::job_definition_reference_name`]).
pub fn job_id_reference_name(job_id: &str) -> &str {
    job_id
        .rsplit_once(':')
        .filter(|(parent, index)| {
            !parent.is_empty()
                && !index.is_empty()
                && index.chars().all(|digit| digit.is_ascii_digit())
        })
        .map_or(job_id, |(parent, _)| parent)
}

/// What one CHILD of an array job depends on, given the dependencies its parent's submit
/// named and the child's own `index`.
///
/// `SubmitJob$dependsOn` documents both array forms, and this is where they are applied:
///
/// * "You can specify a SEQUENTIAL type dependency without specifying a job ID for array
///   jobs so that each child array job completes sequentially, starting at index 0" — so
///   the child at `index` waits for the child at `index - 1` of its OWN array, and the
///   child at index 0 waits for nothing. The TYPE is what says so, so an entry carrying a
///   job id as well orders the children just the same.
/// * "You can also specify an N_TO_N type dependency with a job ID for array jobs. In that
///   case, each index child of this job must wait for the corresponding index child of each
///   dependency" — so the entry is re-pointed at the dependency's child of the SAME index,
///   when the store holds one.
///
/// Every other entry is inherited as written: a dependency on a plain job holds the whole
/// array back, which is what a job id with no array form means.
///
/// WHICH array form an entry is, is decided by its TYPE and nothing else: a `SEQUENTIAL`
/// entry orders the array's own children whether or not it also carries a job id, because
/// ordering them is what the type means — "each child array job completes sequentially,
/// starting at index 0" — while a job id is what the OTHER form pairs by index ("you can
/// also specify an `N_TO_N` type dependency WITH A JOB ID for array jobs"). A job id such an
/// entry carries beside its ordering is still a job the whole array waits for, so it is
/// inherited as well.
///
/// An entry naming the array's OWN PARENT (or the child itself) is inherited by nothing: a
/// parent runs no container of its own and reaches a terminal status only once every child
/// has ([`ComAmazonawsBatchAwsbatchv20160810State::advance_array_parents`]), so a child held
/// on it could never run — and neither could the parent, which is waiting for that child.
pub fn array_child_dependencies(
    parent_dependencies: Option<&Vec<JobDependency>>,
    parent_id: &str,
    index: i32,
    holds: impl Fn(&str) -> bool,
) -> Option<Vec<JobDependency>> {
    let own_id = array_child_job_id(parent_id, index);
    let mapped: Vec<JobDependency> = parent_dependencies
        .into_iter()
        .flatten()
        .flat_map(|dependency| {
            let kind = dependency.r#type.as_deref();
            // A dependency on the array this child belongs to — its parent, or the child
            // itself — is one nothing could ever satisfy, so it holds the child for nothing.
            let named = dependency
                .job_id
                .as_deref()
                .filter(|id| *id != parent_id && *id != own_id.as_str());
            let mut entries: Vec<JobDependency> = Vec::new();
            // The ORDERING a `SEQUENTIAL` entry asks for: the child before this one.
            if kind == Some(ARRAY_DEPENDENCY_SEQUENTIAL) && index > 0 {
                entries.push(JobDependency {
                    job_id: Some(array_child_job_id(parent_id, index - 1)),
                    r#type: dependency.r#type.clone(),
                });
            }
            if let Some(depended_on) = named {
                let job_id = match kind {
                    // `N_TO_N` pairs by index: the dependency's child of the SAME index,
                    // when the store holds one.
                    Some(ARRAY_DEPENDENCY_N_TO_N) => {
                        let matching = array_child_job_id(depended_on, index);
                        if holds(&matching) {
                            matching
                        } else {
                            depended_on.to_string()
                        }
                    }
                    _ => depended_on.to_string(),
                };
                entries.push(JobDependency {
                    job_id: Some(job_id),
                    r#type: dependency.r#type.clone(),
                });
            }
            entries
        })
        .collect();
    (!mapped.is_empty()).then_some(mapped)
}

/// `ArrayJobDependency$N_TO_N` — the dependency type that pairs children by index.
pub const ARRAY_DEPENDENCY_N_TO_N: &str = "N_TO_N";

/// `ArrayJobDependency$SEQUENTIAL` — the dependency type that orders an array's own
/// children.
pub const ARRAY_DEPENDENCY_SEQUENTIAL: &str = "SEQUENTIAL";

/// `ArrayProperties$size` must be at least this.
///
/// `SubmitJob$arrayProperties`: "The array size can be between 2 and 10,000", so a submit
/// outside that range names no array AWS Batch would create. The member targets a plain
/// `Integer` (the model declares no range), so the bound is applied by the handler.
pub const MIN_ARRAY_SIZE: i32 = 2;

/// `ArrayProperties$size` must be at most this ("between 2 and 10,000", as above).
pub const MAX_ARRAY_SIZE: i32 = 10_000;

/// The detail a submit whose `arrayProperties.size` is BELOW the documented minimum is
/// refused with.
///
/// AWS Batch words the two ends of the range in two sentences — recorded behaviour, one per
/// bound — so a caller can tell which end it broke; each states the bound it names and no
/// value of the request, and neither closes with a period.
pub fn array_size_below_minimum_refusal() -> String {
    format!("Array Job size must be greater than {}", MIN_ARRAY_SIZE - 1)
}

/// The detail a submit whose `arrayProperties.size` is ABOVE the documented maximum is
/// refused with; see [`array_size_below_minimum_refusal`] for why there are two.
pub fn array_size_above_maximum_refusal() -> String {
    format!("Array Job size cannot be greater than {MAX_ARRAY_SIZE}")
}

/// The detail a submit whose `arrayProperties.size` is `size` is refused with: the sentence
/// for the bound that size broke ([`array_size_below_minimum_refusal`],
/// [`array_size_above_maximum_refusal`]), and `None` for a size inside the documented range.
pub fn array_size_refusal(size: i32) -> Option<String> {
    if size < MIN_ARRAY_SIZE {
        return Some(array_size_below_minimum_refusal());
    }
    (size > MAX_ARRAY_SIZE).then(array_size_above_maximum_refusal)
}

impl ComAmazonawsBatchAwsbatchv20160810State {
    /// The children this store holds for the array parent `parent_id`, in index order.
    ///
    /// Reached through the ids the parent's size names
    /// ([`array_child_job_id`]) rather than by scanning the store, so the cost is the
    /// array's own size and nothing else. Empty for every job that is not an array parent.
    pub fn array_children(&self, parent_id: &str) -> Vec<&Job> {
        let size = self
            .jobs
            .get(parent_id)
            .and_then(|parent| parent.array_size)
            .unwrap_or_default();
        (0..size)
            .filter_map(|index| self.jobs.get(&array_child_job_id(parent_id, index)))
            .collect()
    }

    /// `ArrayPropertiesDetail$statusSummary` for the array parent `parent_id`: how many of
    /// its children are in each `JobStatus`, and the latest instant one of them moved.
    ///
    /// Every modelled status is a key, including the ones no child is in, which is how AWS
    /// Batch reports the summary. The counts are read off the children's own records on
    /// every call, so no caller can see a summary that disagrees with the children it
    /// summarises. `None` for a job that is not an array parent.
    pub fn array_status_summary(&self, parent_id: &str) -> Option<(HashMap<String, i32>, i64)> {
        let parent = self.jobs.get(parent_id)?;
        parent.array_size?;
        let mut summary: HashMap<String, i32> = crate::ops::types::JOB_STATUS_VALUES
            .iter()
            .map(|status| ((*status).to_string(), 0))
            .collect();
        let mut last_updated = parent.status_since;
        for child in self.array_children(parent_id) {
            *summary.entry(child.status.clone()).or_default() += 1;
            last_updated = last_updated.max(child.status_since);
        }
        Some((summary, last_updated))
    }

    /// Make room for `wanted` more jobs in the bounded store, or answer the quota message
    /// a submit past the cap is refused with.
    ///
    /// Room is made by evicting the jobs that have been terminal longest — jobs no later
    /// call can move again — exactly as [`Self::insert_job`] does for a single job. An
    /// ARRAY asks for room for the whole of itself BEFORE any of it is built, so a submit
    /// that cannot fit is refused without first materialising the children it would have
    /// stored.
    pub fn make_room_for_jobs(&mut self, wanted: usize) -> Result<(), String> {
        let held = self.jobs.len();
        if held + wanted > limits::MAX_JOBS {
            self.evict_terminal_jobs(held + wanted - limits::MAX_JOBS);
        }
        if self.jobs.len() + wanted > limits::MAX_JOBS {
            return Err(quota_message("jobs", limits::MAX_JOBS));
        }
        Ok(())
    }

    /// Persist an array job: the `parent` and the `children` its submit spawned.
    ///
    /// The caller has already made room for the whole array
    /// ([`Self::make_room_for_jobs`]) — a half-created array would leave a parent whose
    /// children nothing can ever complete, and asking for the room BEFORE the children are
    /// built is what keeps one request's records bounded by the store's cap rather than by
    /// the size it named. Each insert still answers that bound for itself
    /// ([`Self::insert_job`]). The children go in in index order, so a `SEQUENTIAL` child's
    /// dependency on the index before it resolves as it is inserted.
    pub fn insert_array_job(&mut self, parent: Job, children: Vec<Job>) -> Result<(), String> {
        self.insert_job(parent)?;
        for child in children {
            self.insert_job(child)?;
        }
        Ok(())
    }

    /// Materialise the status the children of every array parent imply, at `now`.
    ///
    /// `ListJobs$jobStatus` states the rule for a parent: "Array job parents are updated to
    /// PENDING when any child job is updated to RUNNABLE and remain in PENDING status while
    /// child jobs are running. To view these jobs, filter by PENDING status until all child
    /// jobs reach a terminal state." So a parent leaves `SUBMITTED` for `PENDING` as soon as
    /// any child has left it, stays there while any child is live — it is never `RUNNABLE`,
    /// because it is never placed and so occupies no position in its queue's dispatch
    /// ordering — and becomes terminal when every child is: `SUCCEEDED` when they all
    /// succeeded and `FAILED` when any of them did not, at the instant the last of them
    /// ended.
    ///
    /// A terminal parent carries no `statusReason` of its own: AWS Batch sends one for the
    /// condition that ended a job, and what ended the parent is its children's outcomes,
    /// which the summary already reports. The one exception is a `CancelJob` the parent was
    /// given while it was `PENDING`, which `CancelJob` defers to exactly this point ("the
    /// array parent job is cancelled when all child jobs are completed"): the parent then
    /// records the reason that caller gave.
    ///
    /// Every instant written here is read off the children's own records, so what a later
    /// caller sees does not depend on when this ran.
    pub fn advance_array_parents(&mut self, now: i64) {
        let parents: Vec<String> = self
            .jobs
            .values()
            .filter(|job| job.array_size.is_some() && !is_terminal_status(&job.status))
            .map(|job| job.job_id.clone())
            .collect();
        for id in parents {
            let Some((status, at)) = self.array_parent_status(&id) else {
                continue;
            };
            if at > now {
                // The children have already decided what the parent becomes, but the instant
                // they decided it at is still ahead of this pass. That is a transition the
                // CLOCK owes, so it is recorded as one — the parent is never placed, so this
                // due instant is the only thing that will wake the clock for it — and the
                // parent keeps the status it has until that instant arrives.
                self.set_job_due(&id, Some(at));
                continue;
            }
            let cancelled = self
                .jobs
                .get(&id)
                .is_some_and(|parent| parent.cancel_requested.is_some());
            match (is_terminal_status(status), cancelled) {
                (true, true) => self.finish_cancelled(&id, at),
                (true, false) => self.finish_job(&id, status, None, at),
                (false, _) => {
                    if self.jobs.get(&id).is_some_and(|parent| parent.status != status) {
                        self.set_job_status(&id, status, at);
                        self.set_job_due(&id, None);
                    }
                }
            }
        }
    }

    /// The status the children of the array parent `id` imply, and the instant they implied
    /// it, or `None` for a job whose children this store holds none of.
    ///
    /// `PENDING` from the instant the FIRST child left `SUBMITTED`, the terminal pair from
    /// the instant the LAST child ended, and `SUBMITTED` reported as no change at all while
    /// every child is still there.
    pub(super) fn array_parent_status(&self, id: &str) -> Option<(&'static str, i64)> {
        let children = self.array_children(id);
        if children.is_empty() {
            return None;
        }
        let mut ended_at = i64::MIN;
        let mut succeeded = true;
        let mut all_terminal = true;
        let mut left_submitted: Option<i64> = None;
        for child in children {
            if child.status != JOB_SUBMITTED {
                let at = child.status_since;
                left_submitted = Some(left_submitted.map_or(at, |first: i64| first.min(at)));
            }
            if is_terminal_status(&child.status) {
                succeeded &= child.status == JOB_SUCCEEDED;
                ended_at = ended_at.max(child.ended_at.unwrap_or(child.status_since));
            } else {
                all_terminal = false;
            }
        }
        if all_terminal {
            return Some((if succeeded { JOB_SUCCEEDED } else { JOB_FAILED }, ended_at));
        }
        left_submitted.map(|at| (JOB_PENDING, at))
    }

    /// Owe the array PARENT of the child `id` the look its children have just made due, so the
    /// clock itself writes the status they add up to.
    ///
    /// An array parent's status is what its children add up to and nothing else
    /// ([`ComAmazonawsBatchAwsbatchv20160810State::advance_array_parents`]): it runs no
    /// container, it is never placed, and so nothing ever puts the parent record on the due
    /// index of its own accord. A child that MOVED has therefore moved its parent's status with
    /// it, and that move is one this service's clock owes — "AWS Batch sends job state change
    /// events to EventBridge" is the polling-free way to watch a job, so a parent whose terminal
    /// status only the next caller would materialise is a parent a client watching the event
    /// stream never sees finish, and one a client polls is a job waiting on a status no clock of
    /// this service is going to write.
    ///
    /// Called from every move of a child — the statuses the clock materialises
    /// (`State::set_job_status`) and the terminal ones every route writes (`State::finish_job`).
    /// What is owed is read off the CHILDREN's own records ([`Self::array_parent_status`])
    /// rather than from the move that led here, so the instant the parent then reports does not
    /// depend on when the clock looked; a move that leaves the parent reporting exactly what it
    /// already reports owes nothing at all, so an array's children cost the clock one look where
    /// they change what the parent says and none where they do not.
    ///
    /// Costs one reading of the array's own children, which its `size` bounds.
    pub(super) fn owe_array_parent_a_look(&mut self, id: &str) {
        let Some(parent_id) = self.jobs.get(id).and_then(|job| job.array_parent_id.clone()) else {
            return;
        };
        let Some(current) = self
            .jobs
            .get(&parent_id)
            .map(|parent| parent.status.clone())
            .filter(|status| !is_terminal_status(status))
        else {
            return;
        };
        let Some((_, at)) = self
            .array_parent_status(&parent_id)
            .filter(|(implied, _)| *implied != current)
        else {
            return;
        };
        let owed = self
            .jobs
            .get(&parent_id)
            .and_then(|parent| parent.next_phase_due_at)
            .map_or(at, |already| already.min(at));
        self.set_job_due(&parent_id, Some(owed));
    }

    /// The ids of the children this store holds for the array parent `id`, in index order,
    /// and none at all for every job that is not an array parent.
    ///
    /// The owned form of [`Self::array_children`], for a caller that goes on to WRITE each
    /// child.
    pub(super) fn array_child_ids(&self, id: &str) -> Vec<String> {
        self.array_children(id)
            .into_iter()
            .map(|child| child.job_id.clone())
            .collect()
    }

    /// Whether `job` is the child of an array parent this store still holds in a
    /// non-terminal status.
    ///
    /// Such a child is not evictable: the parent's status and summary are counted from its
    /// children's records, so one of them going would leave the parent with an array
    /// nothing could complete.
    pub(super) fn is_child_of_live_array_parent(&self, job: &Job) -> bool {
        job.array_parent_id.as_deref().is_some_and(|parent_id| {
            self.jobs
                .get(parent_id)
                .is_some_and(|parent| !is_terminal_status(&parent.status))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The job `id` in `status`, created at `created_at` — the handful of members these rules
    /// are about, and the defaults for the rest ([`Job`]).
    fn job(id: &str, status: &str, created_at: i64) -> Job {
        Job {
            job_id: id.to_string(),
            job_arn: ::engine::emulator_arn(ARN_SERVICE, DEFAULT_REGION, &format!("job/{id}")),
            job_name: format!("a-job-{id}"),
            status: status.to_string(),
            status_since: created_at,
            created_at,
            ..Job::default()
        }
    }

    /// One row: when the job a chain's next link waits on ENDED, against when that link was
    /// created.
    struct Row {
        case: &'static str,
        /// When both jobs of the row were created.
        created_at: i64,
        /// When the job the next link waits on reached its terminal status.
        ended_at: i64,
    }

    /// The rows differ along what the rule generalises over: WHEN the job a link waits on ended
    /// relative to that link's own creation — well after it (the shape every link of an array
    /// ordered by a `SEQUENTIAL` dependency takes), at the same instant, and BEFORE the waiting
    /// job existed at all (a submit naming a job that had already finished).
    const ROWS: &[Row] = &[
        Row {
            case: "a predecessor that ended long after the waiting job was created",
            created_at: 1_000,
            ended_at: 9_000,
        },
        Row {
            case: "a predecessor that ended at the instant the waiting job was created",
            created_at: 1_000,
            ended_at: 1_000,
        },
        Row {
            case: "a predecessor that had already ended before the waiting job existed",
            created_at: 5_000,
            ended_at: 1_000,
        },
    ];

    /// RULE: `PENDING` is where a job waits on the jobs it depends on and `RUNNABLE` is where
    /// the scheduler may place it, so a job stops being held at the instant the last job it
    /// waits on reached its terminal status — no span of this service's clock stands between
    /// those two facts, and the span the released job then pays is the PLACEMENT's.
    ///
    /// That is what a chain of jobs released one by one pays per link: an array ordered by a
    /// `SEQUENTIAL` dependency releases child `i` the moment child `i - 1` ended, so a client
    /// waiting on the whole chain pays one span per link rather than two.
    #[test]
    fn a_job_is_released_at_the_instant_the_job_it_waits_on_ended() {
        for row in ROWS {
            let case = row.case;
            let mut store = ComAmazonawsBatchAwsbatchv20160810State::default();
            let mut ahead = job("ahead", JOB_SUCCEEDED, row.created_at);
            ahead.status_since = row.ended_at;
            ahead.ended_at = Some(row.ended_at);
            store
                .insert_job(ahead)
                .unwrap_or_else(|message| panic!("case {case:?}: {message}"));
            let mut behind = job("behind", JOB_PENDING, row.created_at);
            behind.depends_on = Some(vec![JobDependency {
                job_id: Some("ahead".to_string()),
                r#type: Some(ARRAY_DEPENDENCY_SEQUENTIAL.to_string()),
            }]);
            // The wake-up the end of a dependency leaves on the job it released.
            behind.next_phase_due_at = Some(row.ended_at);
            store
                .insert_job(behind)
                .unwrap_or_else(|message| panic!("case {case:?}: {message}"));

            // Looked at well after both instants, so what is asserted is where the CLOCK put the
            // release and not when this test happened to look.
            store.materialize_due(row.created_at.max(row.ended_at) + 60_000);

            let released = store
                .jobs
                .get("behind")
                .unwrap_or_else(|| panic!("case {case:?}: the released job is held"));
            assert_eq!(
                released.status, JOB_RUNNABLE,
                "case {case:?}: a job whose dependency has succeeded is one the scheduler may \
                 place, got {released:?}"
            );
            // Never before the job itself existed: it cannot have been runnable while it was not
            // there, which is the instant `dependency_outcome` floors the release at.
            let owed = row.ended_at.max(row.created_at);
            assert_eq!(
                released.status_since, owed,
                "case {case:?}: expected the release at {owed}, the instant it stopped waiting, \
                 got {released:?}"
            );
        }
    }

    /// One row of the parent table: the outcomes an array's children ended with, and the status
    /// the parent they add up to is therefore owed.
    struct ParentRow {
        case: &'static str,
        /// The terminal status of each child, in index order.
        children: &'static [&'static str],
        /// The status the parent is owed once they have all ended.
        parent: &'static str,
    }

    /// The rows differ along what the rule generalises over: how many children the array has and
    /// which of them succeeded — all of them, none of them, and a mixture — because what the rule
    /// says is that the parent is owed the status its children add up to WHATEVER that status is.
    const PARENT_ROWS: &[ParentRow] = &[
        ParentRow {
            case: "two children that both succeeded",
            children: &[JOB_SUCCEEDED, JOB_SUCCEEDED],
            parent: JOB_SUCCEEDED,
        },
        ParentRow {
            case: "three children of which the last failed",
            children: &[JOB_SUCCEEDED, JOB_SUCCEEDED, JOB_FAILED],
            parent: JOB_FAILED,
        },
        ParentRow {
            case: "four children that all failed",
            children: &[JOB_FAILED, JOB_FAILED, JOB_FAILED, JOB_FAILED],
            parent: JOB_FAILED,
        },
        ParentRow {
            case: "eight children of which one failed in the middle",
            children: &[
                JOB_SUCCEEDED,
                JOB_SUCCEEDED,
                JOB_SUCCEEDED,
                JOB_FAILED,
                JOB_SUCCEEDED,
                JOB_SUCCEEDED,
                JOB_SUCCEEDED,
                JOB_SUCCEEDED,
            ],
            parent: JOB_FAILED,
        },
    ];

    /// When the children of the rows above end, relative to the instant the array was submitted.
    const CHILD_ENDED_AFTER_MILLIS: i64 = 4_000;

    /// RULE: an array parent's status is what its children add up to, so a child that reaches a
    /// terminal status has MOVED its parent — and that move is one this service's CLOCK owes:
    /// the parent runs no container and is never placed, so unless the store records that a look
    /// is owed, the status an array reaches when its last child ends is left to whoever happens
    /// to call next. A client watching the array — by polling it, or through the event stream
    /// AWS Batch publishes a job's moves to — would then never learn that it finished.
    #[test]
    fn the_clock_owes_an_array_parent_the_status_its_children_add_up_to() {
        for row in PARENT_ROWS {
            let case = row.case;
            let submitted_at = 1_000;
            let ended_at = submitted_at + CHILD_ENDED_AFTER_MILLIS;
            let size = i32::try_from(row.children.len()).unwrap_or_default();
            let mut store = ComAmazonawsBatchAwsbatchv20160810State::default();
            let mut parent = job("array", JOB_SUBMITTED, submitted_at);
            parent.array_size = Some(size);
            store
                .insert_job(parent)
                .unwrap_or_else(|message| panic!("case {case:?}: {message}"));
            for (index, status) in row.children.iter().enumerate() {
                let index = i32::try_from(index).unwrap_or_default();
                let mut child = job(
                    &array_child_job_id("array", index),
                    JOB_RUNNING,
                    submitted_at,
                );
                child.array_index = Some(index);
                child.array_parent_id = Some("array".to_string());
                child.started_at = Some(submitted_at);
                store
                    .insert_job(child)
                    .unwrap_or_else(|message| panic!("case {case:?}: {message}"));
                // The child ENDS, exactly as every route into a terminal status ends one.
                store.finish_job(
                    &array_child_job_id("array", index),
                    status,
                    None,
                    ended_at,
                );
            }

            // What the store owes is read BEFORE anything is materialised: the parent's own move
            // has to be one the clock knows about, because nothing else is going to wake it.
            let owed = store.next_owed_due_at();
            assert_eq!(
                owed,
                Some(ended_at),
                "case {case:?}: expected the clock to owe the parent a look at {ended_at}, the \
                 instant its last child ended, got {owed:?}"
            );

            // And one pass of that clock settles it on what the children add up to.
            store.materialize_due(ended_at);
            let settled = store
                .jobs
                .get("array")
                .unwrap_or_else(|| panic!("case {case:?}: the store holds the parent"));
            assert_eq!(
                settled.status, row.parent,
                "case {case:?}: expected the parent to report {}, got {settled:?}",
                row.parent
            );
            assert_eq!(
                settled.ended_at,
                Some(ended_at),
                "case {case:?}: expected the parent to end at the instant its last child did, \
                 {ended_at}, got {settled:?}"
            );
            // Nothing of the array is owed any more: every record it holds is terminal.
            let left = store.next_owed_due_at();
            assert_eq!(
                left, None,
                "case {case:?}: a settled array owes the clock nothing more, got {left:?}"
            );
        }
    }
}
