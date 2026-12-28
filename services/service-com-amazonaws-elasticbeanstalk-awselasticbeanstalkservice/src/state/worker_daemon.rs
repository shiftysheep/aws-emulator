// SPDX-License-Identifier: CC0-1.0

//! The DAEMON a worker-tier environment runs beside its application: the process
//! that takes each task off the environment's work queue and hands it to that
//! application.
//!
//! RECORDED BEHAVIOUR. A worker environment is "an environment that pulls tasks
//! from an Amazon SQS queue": the daemon on each of its instances reads the
//! environment's work queue, POSTS the body of every message it takes to the
//! application over HTTP — at the path its own configuration names
//! (`aws:elasticbeanstalk:sqsd` / `HttpPath`), with the media type that
//! configuration states and the `X-Aws-Sqsd-*` headers that describe the message —
//! and then decides the message's fate from what the application ANSWERED:
//!
//! * an acknowledgement (a 2xx) means the task was carried out, so the message is
//!   DELETED from the queue and no consumer sees it again;
//! * anything else is a refusal, so the message is RETURNED to the queue — made
//!   visible again after the daemon's own `ErrorVisibilityTimeout` — and offered
//!   once more. Each of those deliveries counts against the work queue's own
//!   redrive policy, so a task the application keeps refusing ends up in the
//!   dead-letter queue that policy names once it has been delivered as often as
//!   `MaxRetries` allows, which is Amazon SQS's own doing rather than this
//!   module's.
//!
//! Nothing here is synthesised. The queue is read through Amazon SQS itself
//! ([`::service_common::sqs_client`], over this emulator's in-process callback),
//! so a delivery the daemon makes counts exactly as a client's own
//! `ReceiveMessage` does; the application is RUN
//! ([`DeployedApplication::serve`]), so the status that decides the message's
//! fate is the one the deployed code answered; and the delete and the release are
//! made with the receipt that read handed over.
//!
//! # How a pass is driven
//!
//! Nothing sleeps inside a request, and no request waits for a pass. One pass over
//! the environments of a store is [`deliver_worker_tasks`], and the TASK each store
//! is polled by makes it ([`drive_worker_daemons`], claimed once per store and
//! armed by every answered call of this service): it settles what the CLOCK has
//! already made due, makes a pass, hands the runtime back for [`POLL_INTERVAL`]
//! and makes another — so an environment's queue is drained with no client action
//! at all, which is the whole of what a worker tier is, and a client watching the
//! queue the application writes its results to sees what the daemon did without
//! calling this service again.
//!
//! That the CLOCK's own work comes first is part of the same rule: the launch an
//! environment settles in is owed at its due instant whether or not anybody reads
//! the environment ([`super::PendingStatus`]), and it is the launch that puts the
//! daemon on the instances — so an environment nobody has read since its launch is
//! one whose daemon is polling all the same, rather than one left in `Launching`
//! until some caller happens to look.
//!
//! At most one delivery of one ENVIRONMENT runs at a time ([`claim_delivery`]) —
//! an environment runs one daemon — while the deliveries of two environments run
//! beside each other, as two environments' instances do; and a pass is bounded in
//! what it takes on ([`MAX_ENVIRONMENTS_PER_PASS`], [`MAX_TASKS_PER_PASS`]). The
//! bound is a bound on ONE pass and not on which environments run a daemon: the
//! passes go round the store in ROTATION, so every environment's queue is read
//! whatever a store holds beside it
//! ([`ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::worker_daemons`]).

use super::*;

use ::std::sync::Arc;

/// The `User-Agent` the daemon identifies itself to the application by.
pub const SQSD_USER_AGENT: &str = "aws-sqsd/3.0";

/// The id of the message this request carries the body of.
pub const HEADER_SQSD_MESSAGE_ID: &str = "x-aws-sqsd-msgid";

/// The queue the daemon took it from.
pub const HEADER_SQSD_QUEUE: &str = "x-aws-sqsd-queue";

/// When the daemon first received that message, as an instant.
pub const HEADER_SQSD_FIRST_RECEIVED_AT: &str = "x-aws-sqsd-first-received-at";

/// How many times the message has been delivered, this delivery included.
pub const HEADER_SQSD_RECEIVE_COUNT: &str = "x-aws-sqsd-receive-count";

/// Who sent the message, as Amazon SQS reports the sender of it.
pub const HEADER_SQSD_SENDER_ID: &str = "x-aws-sqsd-sender-id";

/// The prefix each of the message's own ATTRIBUTES is carried under:
/// `X-Aws-Sqsd-Attr-<attribute name>`.
pub const HEADER_SQSD_ATTRIBUTE_PREFIX: &str = "x-aws-sqsd-attr-";

/// The message attribute Amazon SQS reports the number of deliveries in.
const ATTRIBUTE_RECEIVE_COUNT: &str = "ApproximateReceiveCount";

/// The one it reports the first delivery's instant in, as epoch milliseconds.
const ATTRIBUTE_FIRST_RECEIVE_TIMESTAMP: &str = "ApproximateFirstReceiveTimestamp";

/// The one it reports the sender in.
const ATTRIBUTE_SENDER_ID: &str = "SenderId";

/// How long the task between two passes hands the runtime back for.
///
/// An EMULATOR cadence, not a span the service documents: the daemon polls its
/// queue continuously, and this is how often this process looks. Short enough
/// that a task sent to the queue is handed to the application at once, and long
/// enough that an idle environment costs one queue read per interval — which is
/// all it costs, because what a delivery needs beyond that read is read only once
/// a task is in hand ([`RunningApplication`]).
const POLL_INTERVAL: Duration = Duration::from_millis(200);

/// How many environments ONE pass drains, and how many tasks it takes from each
/// of their queues: bounds on the work one pass does. The pass is the polling
/// TASK's own, so the environment bound is as wide as the environments one store
/// holds daemons for rather than as narrow as a request could afford — and a store
/// holding more than this many is read in rotation, a pass at a time, so the bound
/// leaves no environment unread.
const MAX_ENVIRONMENTS_PER_PASS: usize = 64;
/// See [`MAX_ENVIRONMENTS_PER_PASS`]. Ten is the most messages one Amazon SQS
/// read may ask for.
const MAX_TASKS_PER_PASS: i32 = 10;

/// What the daemon of ONE worker environment needs to make a pass, read off the
/// stored environment: the queue it reads, where and how it hands a task to the
/// application, and the spans its configuration states.
#[derive(Debug, Clone)]
pub struct WorkerDaemon {
    /// The environment whose instances run the daemon.
    pub environment_id: String,
    /// The Region its queue lives in, which is the environment's own.
    pub region: String,
    /// "The URL of the queue used to hold messages": the work queue, as the
    /// environment's own inventory reports it ([`QUEUE_ROLE_WORKER`]).
    pub queue_url: String,
    /// The NAME of that queue, which is what the daemon tells the application it
    /// took the task from.
    pub queue_name: String,
    /// `aws:elasticbeanstalk:sqsd` / `HttpPath`: the path each task is posted to.
    pub http_path: String,
    /// `aws:elasticbeanstalk:sqsd` / `MimeType`: the media type the posted body
    /// is declared with.
    pub mime_type: String,
    /// `aws:elasticbeanstalk:sqsd` / `VisibilityTimeout`: how long a task the
    /// daemon has taken stays invisible to every other reader while it is being
    /// handed to the application.
    pub visibility_timeout: i32,
    /// `aws:elasticbeanstalk:sqsd` / `ErrorVisibilityTimeout`: how long a task the
    /// application REFUSED waits before it is offered again.
    pub error_visibility_timeout: i32,
}

impl ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState {
    /// The daemons this store's environments run, at most `limit` of them,
    /// starting with the environment that follows `after`.
    ///
    /// A worker environment runs one as soon as its LAUNCH has completed — the
    /// daemon runs on the instances that launch provisioned — and a terminated
    /// environment runs none, since it runs nothing at all. An environment whose
    /// inventory holds no work queue has nothing to read, and so is not one.
    ///
    /// EVERY one of them runs a daemon, which is what `after` is for: one pass is
    /// bounded ([`MAX_ENVIRONMENTS_PER_PASS`]), so a store holding more worker
    /// environments than one pass takes on is read in ROTATION — each pass starts
    /// after the environment the pass before it stopped at and wraps round the end
    /// — rather than reading the same first few queues for ever and leaving every
    /// environment behind them with a daemon that never looks at its queue. `None`
    /// starts at the beginning, which is where a store that has not been passed
    /// over yet starts.
    ///
    /// An environment that has nothing to hand a task TO runs no daemon either:
    /// the application its instances run is read when a task is in hand
    /// ([`RunningApplication`]), and an environment this emulator can start none
    /// for would have to put every task it took back, so its queue is left alone
    /// instead of read.
    ///
    /// The spans and the path come from the environment's RESOLVED configuration
    /// ([`Self::resolved_configuration_settings`]), so an option the caller left
    /// out is the value the published catalog states for it — the same value
    /// `DescribeConfigurationSettings` reads back.
    pub(super) fn worker_daemons(&self, after: Option<&str>, limit: usize) -> WorkerDaemonPass {
        // The environments that RUN a daemon, by id — found with a cheap read of
        // each environment's own record, so the configuration of one is resolved
        // and its application read only for the environments this pass takes on.
        let running: Vec<&str> = self
            .environments
            .values()
            .filter(|environment| !environment.is_terminated())
            .filter(|environment| environment.initial_launch_phase().is_none())
            .filter(|environment| self.holds_a_work_queue(environment))
            .filter(|environment| self.runs_an_application(environment))
            .map(|environment| environment.environment_id.as_str())
            .collect();
        if running.is_empty() || limit == 0 {
            return WorkerDaemonPass::default();
        }
        // Where this pass starts: the first environment past the one the pass
        // before it stopped at, and the beginning again once there is none —
        // which is both how the rotation wraps and where a pass whose environment
        // has since gone picks up.
        let start = after
            .and_then(|after| running.iter().position(|environment| *environment > after))
            .unwrap_or(0);
        let taken: Vec<&str> = running
            .iter()
            .copied()
            .cycle()
            .skip(start)
            .take(running.len().min(limit))
            .collect();
        WorkerDaemonPass {
            // The LAST environment this pass took on, whatever came of resolving
            // it: where the next pass starts is what this pass covered, so an
            // environment at the end of the window that resolves to no daemon
            // cannot hold the rotation still.
            passed: taken.last().map(|environment_id| (*environment_id).to_string()),
            daemons: taken
                .iter()
                .filter_map(|environment_id| self.environments.get(*environment_id))
                .filter_map(|environment| self.worker_daemon_of(environment))
                .collect(),
        }
    }

    /// Whether `environment`'s own inventory holds the tier's work queue, which is
    /// what the daemon reads ([`QUEUE_ROLE_WORKER`]).
    fn holds_a_work_queue(&self, environment: &Environment) -> bool {
        environment
            .resources
            .as_ref()
            .is_some_and(|resources| work_queue_of(resources).is_some())
    }

    /// Whether this emulator can start the application `environment`'s instances
    /// run — the release it reports deployed, or the sample application where it
    /// reports none — WITHOUT reading that application, which copies the bundle
    /// ([`Self::running_application`]).
    ///
    /// The conditions are that read's own: a version this service holds no
    /// readable bundle for, and which does not deploy the sample application, is
    /// one no application can be started from.
    fn runs_an_application(&self, environment: &Environment) -> bool {
        let Some(version_label) = environment.version_label.as_deref() else {
            // "If not specified, Elastic Beanstalk attempts to deploy the sample
            // application", which this emulator carries.
            return true;
        };
        self.application_versions
            .get(&(
                environment.application_name.clone(),
                version_label.to_string(),
            ))
            .is_some_and(|version| {
                version.bundle.is_some() || version.deploys_the_sample_application()
            })
    }

    /// The daemon `environment` runs, or `None` for an environment that runs
    /// none.
    fn worker_daemon_of(&self, environment: &Environment) -> Option<WorkerDaemon> {
        let queue = work_queue_of(environment.resources.as_ref()?)?;
        let settings = self.resolved_configuration_settings(
            &environment.region,
            environment.solution_stack_name.as_deref(),
            environment.platform_arn.as_deref(),
            &environment.option_settings,
            ConfigurationSetStack::Environment,
        );
        Some(WorkerDaemon {
            environment_id: environment.environment_id.clone(),
            region: environment.region.clone(),
            queue_url: queue.url.clone(),
            queue_name: queue.queue_name.clone(),
            http_path: sqsd_text(&settings, OPTION_HTTP_PATH),
            mime_type: sqsd_text(&settings, OPTION_MIME_TYPE),
            visibility_timeout: sqsd_seconds(&settings, OPTION_VISIBILITY_TIMEOUT),
            error_visibility_timeout: sqsd_seconds(&settings, OPTION_ERROR_VISIBILITY_TIMEOUT),
        })
    }
}

/// What ONE pass of a store's daemons takes on: the daemons it runs, and the last
/// environment it covered.
///
/// The two travel together because the rotation turns on the SECOND: the next pass
/// starts after the environment this one stopped at, whatever came of resolving the
/// daemons of the window ([`ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::worker_daemons`]).
#[derive(Debug, Default)]
pub(super) struct WorkerDaemonPass {
    pub(super) daemons: Vec<WorkerDaemon>,
    /// The last environment the window covered, `None` for a pass that covered
    /// none — which leaves the rotation where it was, since there was nothing to
    /// move it past.
    pub(super) passed: Option<String>,
}

/// The tier's WORK queue in the resource inventory `resources`, which is the queue
/// the daemon reads — stated once, so the cheap read that decides whether an
/// environment runs a daemon and the read that builds it cannot differ.
fn work_queue_of(resources: &EnvironmentResources) -> Option<&EnvironmentQueue> {
    resources
        .queues
        .iter()
        .find(|queue| queue.role == QUEUE_ROLE_WORKER)
}

/// The value the configuration `settings` puts in force for the sqsd option
/// `option_name`, as the text it is used as.
fn sqsd_text(settings: &[ConfigurationOptionSetting], option_name: &str) -> String {
    option_value(settings, NAMESPACE_SQSD, option_name)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| published_sqsd_default(option_name))
        .to_string()
}

/// The same value as a count of SECONDS, and the option's published default for
/// a value that is not a number at all — validating one option's syntax belongs
/// to the operations that TAKE option settings, not to the daemon that reads the
/// configuration they stored.
fn sqsd_seconds(settings: &[ConfigurationOptionSetting], option_name: &str) -> i32 {
    sqsd_text(settings, option_name)
        .parse::<i32>()
        .unwrap_or_else(|_| {
            published_sqsd_default(option_name)
                .parse::<i32>()
                .unwrap_or_default()
        })
}

/// Make ONE pass of this store's worker daemons: take what each environment's
/// work queue holds and hand it to that environment's application.
///
/// The CLOCK's own work comes first: a launch the clock has already completed is
/// what puts the daemon on the environment's instances, and it was due whether or
/// not anybody called — so a pass settles what the clock owes before it reads any
/// queue, rather than leaving an environment whose launch nothing has observed
/// with no daemon at all. That is the whole reason the pass is also made by a task
/// of its own: a client watching the queues calls Amazon SQS and nothing else.
///
/// The store's lock is taken in short critical sections and NEVER held across an
/// await: the queue reads are in-process calls into Amazon SQS and the application
/// is RUN, neither of which may happen under this service's lock. Call it with no
/// state guard held.
///
/// One pass is BOUNDED ([`MAX_ENVIRONMENTS_PER_PASS`]), so where it starts rotates:
/// this pass takes on the environments after the one the pass before it stopped at,
/// which is what gives every environment of a store its daemon rather than the
/// first few of them.
pub async fn deliver_worker_tasks<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) {
    let Some(state) = service_state(engine) else {
        // No store: the handler that answered this request has already reported
        // the store's absence with its own modelled server fault.
        return;
    };
    state.lock().materialize_due_transitions();
    // Where the pass before this one stopped, so the environments of a store are
    // read in rotation and none of them is left behind a bound
    // ([`ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::worker_daemons`]).
    let held = passes(engine);
    let after = held.as_ref().and_then(|held| held.lock().passed.clone());
    let pass = state
        .lock()
        .worker_daemons(after.as_deref(), MAX_ENVIRONMENTS_PER_PASS);
    if let (Some(held), Some(passed)) = (held.as_ref(), pass.passed) {
        held.lock().passed = Some(passed);
    }
    for daemon in pass.daemons {
        // ONE delivery in flight per ENVIRONMENT: an environment runs one daemon,
        // and that daemon is the environment's own — so a pass that finds this
        // environment's daemon still handing a task over leaves it to finish and
        // goes on to the next environment, rather than reading its queue twice or
        // waiting for it.
        let Some(claim) = claim_delivery(engine, &daemon.environment_id) else {
            continue;
        };
        // WHERE the application this environment's instances run is read from
        // once there is a task to hand to it — resolved then rather than now
        // ([`RunningApplication`]).
        //
        // The seam that application makes its own AWS calls over is resolved
        // HERE, because it is built from the ENGINE: the role the environment's
        // instances run as, exactly as when its address is dialled
        // ([`super::application_identity`]).
        let running = RunningApplication {
            held: state.clone(),
            environment_id: daemon.environment_id.clone(),
            aws: application_aws_access(
                engine,
                callback,
                // The pass belongs to the environment rather than to a call, so
                // it holds no credential store of its own: the session last
                // minted for the environment is the one its application
                // presents.
                None,
                &daemon.region,
                &daemon.environment_id,
            ),
        };
        deliver_beside_the_pass(callback, daemon, running, claim).await;
    }
}

/// Hand ONE environment's tasks over, on a task of its OWN.
///
/// A worker environment's daemon runs on THAT environment's instances, so the
/// deliveries of one environment are not work another environment's daemon waits
/// for: handing a task over runs the deployed application, which may take as long
/// as that application takes, and an environment whose application is slow to
/// answer — or does not answer at all — must not keep every other environment's
/// queue from being read. So each environment's delivery is spawned beside the
/// pass and the pass goes straight on to the next environment; the environment's
/// own claim is held until its delivery is over, which is what keeps one daemon
/// per environment.
///
/// With no async runtime to spawn onto there is no task, and the delivery is made
/// by the caller in turn.
async fn deliver_beside_the_pass(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    daemon: WorkerDaemon,
    running: RunningApplication,
    claim: DeliveryClaim,
) {
    if ::tokio::runtime::Handle::try_current().is_ok() {
        let callback = callback.clone();
        ::tokio::spawn(async move {
            // Given up when this delivery is over, however it ends, so the next
            // pass finds this environment's daemon free again.
            let _claim = claim;
            deliver_one_queue(&callback, &daemon, running).await;
        });
        return;
    }
    let _claim = claim;
    deliver_one_queue(callback, &daemon, running).await;
}

/// WHERE the application an environment's instances run is read from, read once a
/// task is in hand.
///
/// Reading it COPIES the deployed bundle and re-derives the configuration that
/// bundle runs under
/// ([`super::ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::running_application`]),
/// which is work an environment whose queue hands nothing over has nothing to do
/// with — and a daemon polls its queue whether or not there is anything on it. So
/// the pass carries this instead of the application itself, and a pass over an
/// environment with no task costs one queue read and nothing besides, however much
/// that environment deploys and however many environments a store holds daemons
/// for.
struct RunningApplication {
    /// The store the environment's release is read out of, as the handle it is:
    /// the lock is taken for the read alone, never held across an await.
    held: ::engine::ServiceState<ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState>,
    environment_id: String,
    /// What an AWS call of the application's OWN travels over, resolved by the
    /// pass because it is built from the engine
    /// ([`super::application_identity::application_aws_access`]).
    aws: Option<::service_com_amazonaws_lambda_awsgirapiservice::state::execution::AwsAccess>,
}

impl RunningApplication {
    /// The application this environment's INSTANCES run, which is what the daemon
    /// on them hands a task to: the release the environment reports deployed, and
    /// the sample application an environment that named no version runs instead —
    /// the same application its own address is answered by, so a worker
    /// environment's queue is drained by whichever application its instances are
    /// running.
    ///
    /// `None` for an environment that runs no application this emulator can start,
    /// which has nothing to hand a task to.
    fn read(self) -> Option<DeployedApplication> {
        let application = self.held.lock().running_application(&self.environment_id)?;
        Some(application.running_as(self.aws))
    }
}

/// Take what one environment's work queue holds and hand each task to its
/// application.
async fn deliver_one_queue(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    daemon: &WorkerDaemon,
    running: RunningApplication,
) {
    let client = ::service_common::sqs_client::sqs_client_over_callback(callback, &daemon.region);
    let read = client
        .receive_message()
        .queue_url(&daemon.queue_url)
        .max_number_of_messages(MAX_TASKS_PER_PASS)
        .visibility_timeout(daemon.visibility_timeout)
        .message_system_attribute_names(::aws_sdk_sqs::types::MessageSystemAttributeName::All)
        .message_attribute_names("All")
        .send()
        .await;
    let answered = match read {
        Ok(answered) => answered,
        Err(failure) => {
            ::tracing::debug!(
                queue = %daemon.queue_url,
                detail = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
                "the work queue of this worker environment did not answer the daemon's read",
            );
            return;
        }
    };
    if answered.messages().is_empty() {
        // The queue handed nothing over, so there is no task for the application
        // and no reason to read which application that is.
        return;
    }
    let Some(application) = running.read() else {
        // The release this environment reports deployed stopped being one an
        // application can be started from between the pass that took this
        // environment on and this read — the pass leaves an environment that runs
        // no such application alone
        // ([`ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::worker_daemons`]),
        // so this is that race and nothing else. There is nothing to hand these
        // tasks to, so each of them goes back to the queue the way a task the
        // application did not carry out does, rather than staying invisible for the
        // whole span the read above hid it for.
        for message in answered.messages() {
            if let Some(receipt) = message.receipt_handle() {
                returned_to_the_queue(&client, daemon, receipt).await;
            }
        }
        return;
    };
    for message in answered.messages() {
        let Some(receipt) = message.receipt_handle() else {
            continue;
        };
        let request = posted_task(daemon, message);
        let served = application.serve(&request).await;
        let acknowledged = served
            .response
            .as_ref()
            .is_some_and(|response| (200..300).contains(&response.status));
        if acknowledged {
            // The application carried the task out, so the task is OFF the queue:
            // no consumer of it sees the message again.
            if let Err(failure) = client
                .delete_message()
                .queue_url(&daemon.queue_url)
                .receipt_handle(receipt)
                .send()
                .await
            {
                ::tracing::debug!(
                    queue = %daemon.queue_url,
                    detail = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
                    "the acknowledged task could not be taken off this environment's work queue",
                );
            }
            continue;
        }
        // The application REFUSED the task, so it goes back to the queue: it
        // becomes visible again after the daemon's own error visibility timeout
        // and is offered once more, each delivery counting against the queue's
        // redrive policy.
        returned_to_the_queue(&client, daemon, receipt).await;
    }
}

/// RETURN one task to the environment's work queue: it becomes visible again after
/// the daemon's own error visibility timeout and is offered once more, each
/// delivery counting against that queue's redrive policy — which is what carries a
/// task the application never carries out to the dead-letter queue that policy
/// names.
async fn returned_to_the_queue(
    client: &::aws_sdk_sqs::Client,
    daemon: &WorkerDaemon,
    receipt: &str,
) {
    if let Err(failure) = client
        .change_message_visibility()
        .queue_url(&daemon.queue_url)
        .receipt_handle(receipt)
        .visibility_timeout(daemon.error_visibility_timeout)
        .send()
        .await
    {
        ::tracing::debug!(
            queue = %daemon.queue_url,
            detail = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
            "the refused task could not be returned to this environment's work queue",
        );
    }
}

/// The request the daemon POSTS one message to the application as: its body, at
/// the path the configuration names, with the media type that configuration
/// states and the headers that describe the message.
fn posted_task(daemon: &WorkerDaemon, message: &::aws_sdk_sqs::types::Message) -> GuestRequest {
    let attribute = |name: &str| {
        message
            .attributes()
            .and_then(|attributes| {
                attributes.get(&::aws_sdk_sqs::types::MessageSystemAttributeName::from(name))
            })
            .cloned()
    };
    let mut headers = vec![
        ("user-agent".to_string(), SQSD_USER_AGENT.to_string()),
        ("content-type".to_string(), daemon.mime_type.clone()),
        (
            HEADER_SQSD_QUEUE.to_string(),
            daemon.queue_name.clone(),
        ),
    ];
    if let Some(message_id) = message.message_id() {
        headers.push((HEADER_SQSD_MESSAGE_ID.to_string(), message_id.to_string()));
    }
    if let Some(count) = attribute(ATTRIBUTE_RECEIVE_COUNT) {
        headers.push((HEADER_SQSD_RECEIVE_COUNT.to_string(), count));
    }
    if let Some(sender) = attribute(ATTRIBUTE_SENDER_ID) {
        headers.push((HEADER_SQSD_SENDER_ID.to_string(), sender));
    }
    if let Some(first) = attribute(ATTRIBUTE_FIRST_RECEIVE_TIMESTAMP)
        .and_then(|millis| millis.parse::<i64>().ok())
        .map(received_at)
    {
        headers.push((HEADER_SQSD_FIRST_RECEIVED_AT.to_string(), first));
    }
    // "X-Aws-Sqsd-Attr-<name>": each of the message's OWN attributes, under the
    // name its sender gave it.
    for (name, value) in message.message_attributes().into_iter().flatten() {
        if let Some(value) = value.string_value() {
            headers.push((
                format!("{HEADER_SQSD_ATTRIBUTE_PREFIX}{name}"),
                value.to_string(),
            ));
        }
    }
    GuestRequest {
        method: "POST".to_string(),
        path: daemon.http_path.clone(),
        headers,
        body: message.body().unwrap_or_default().as_bytes().to_vec(),
    }
}

/// The instant `millis` epoch milliseconds names, as the daemon states it to the
/// application: the `date-time` rendering every instant this service reports
/// carries.
fn received_at(millis: i64) -> String {
    let at = ::aws_smithy_types::DateTime::from_millis(millis);
    at.fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default()
}

/// Which of this store's daemons are handing a task over right now, and whether
/// the task that polls the store has been claimed.
#[derive(Debug, Default)]
pub struct WorkerDaemonPasses {
    /// The environments whose daemon has a delivery in flight: ONE per
    /// environment, since an environment runs one daemon on its own instances
    /// ([`claim_delivery`]).
    delivering: ::std::collections::BTreeSet<String>,
    /// Whether the TASK that polls this store's queues has been claimed
    /// ([`drive_worker_daemons`]), so one store is polled by one task however
    /// many calls it serves.
    polled: bool,
    /// The environment the pass before this one stopped at, which the next pass
    /// starts after: one pass is bounded, so this is what rotates the bound over
    /// every environment of the store rather than over its first few
    /// ([`ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::worker_daemons`]).
    passed: Option<String>,
}

/// The claim ONE environment's daemon holds while it is handing a task over, given
/// up when that delivery is over however it ends.
struct DeliveryClaim {
    held: ::engine::ServiceState<WorkerDaemonPasses>,
    environment_id: String,
}

impl Drop for DeliveryClaim {
    fn drop(&mut self) {
        self.held.lock().delivering.remove(&self.environment_id);
    }
}

/// Claim the delivery of the environment `environment_id`, or `None` when that
/// environment's daemon already has one in flight.
fn claim_delivery<Eng: Send + Sync + 'static>(
    engine: &Eng,
    environment_id: &str,
) -> Option<DeliveryClaim> {
    let held = passes(engine)?;
    if !held.lock().delivering.insert(environment_id.to_string()) {
        return None;
    }
    Some(DeliveryClaim {
        held,
        environment_id: environment_id.to_string(),
    })
}

/// The claim the POLLING task holds, given up when that task ends however it ends
/// — so the next answered call of this service starts the polling again rather
/// than leaving a store nothing polls.
struct PollClaim(::engine::ServiceState<WorkerDaemonPasses>);

impl Drop for PollClaim {
    fn drop(&mut self) {
        self.0.lock().polled = false;
    }
}

/// This store's record of the passes its daemons are making, in the SAME shared
/// engine the store itself lives in.
fn passes<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<WorkerDaemonPasses>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<WorkerDaemonPasses>)
}

/// Start the TASK that polls this store's worker queues.
///
/// Called from the one place every answered call of this service passes through
/// (`crate::service::query_error_envelope`), so the daemon of an environment this
/// service has just launched is polling from that call onwards. The task is
/// claimed ONCE per store: a second call finds the claim taken and starts no
/// second poller. It returns at once — no call waits for a pass.
///
/// The claim is the TASK's, held until the task ends ([`PollClaim`]): a store
/// whose poller has stood down — because the engine it polls is gone, or because
/// the task ended some other way — is polled again from the next answered call, so
/// no environment is left with a daemon that never looks at its queue again.
///
/// With no async runtime to spawn onto there is no task, and the same pass can be
/// awaited directly instead ([`deliver_worker_tasks`]).
pub fn drive_worker_daemons<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
) {
    let Some(held) = passes(&**engine) else {
        return;
    };
    {
        let mut passes = held.lock();
        if passes.polled {
            return;
        }
        passes.polled = true;
    }
    let claim = PollClaim(held);
    if ::tokio::runtime::Handle::try_current().is_err() {
        // Nothing to spawn onto: the passes are the calls' own, and the claim is
        // given up here so a later call on a runtime starts the task.
        return;
    }
    let engine = Arc::downgrade(engine);
    let callback = callback.clone();
    ::tokio::spawn(async move {
        let _claim = claim;
        // The engine is held WEAKLY, so the task stands down with the store it
        // polls rather than keeping it alive for the life of the process: an
        // engine that is gone has no environment to serve a daemon for.
        while let Some(engine) = engine.upgrade() {
            deliver_worker_tasks(&*engine, &callback).await;
            drop(engine);
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A worker environment of a store that deploys `version_label`, launched and
    /// SETTLED — the state an environment runs its daemon in — identified by the
    /// ordinal its id and its name carry.
    ///
    /// Everything the rotation rule does not turn on is left at what a launch
    /// stating none of it resolves to, and the launch's own provisioning is what
    /// puts the work queue in the environment's inventory. A launch that names no
    /// version deploys the sample application, which this emulator carries.
    fn settled_worker_deploying(
        state: &mut ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
        ordinal: usize,
        version_label: Option<&str>,
    ) -> String {
        let environment_id = format!("e-rotation{ordinal:04}");
        let environment_name = format!("rotation-{ordinal:04}");
        let mut environment = Environment::launching(EnvironmentLaunch {
            environment_id: environment_id.clone(),
            environment_name: environment_name.clone(),
            sequence: ordinal as u64,
            region: "us-west-2",
            cname_prefix: environment_name,
            cname_prefix_stated: false,
            application_name: ROTATION_APPLICATION,
            version_label: version_label.map(str::to_string),
            solution_stack_name: None,
            platform_arn: None,
            template_name: None,
            description: None,
            tier: Some(EnvironmentTier {
                name: Some("Worker".to_string()),
                r#type: Some("SQS/HTTP".to_string()),
                version: Some("1.0".to_string()),
            }),
            option_settings: Vec::new(),
            operations_role: None,
            tags: Vec::new(),
            environment_links: Vec::new(),
            request_id: "the rotation request",
        });
        // The launch the CLOCK has already settled: the daemon runs on the
        // instances that launch provisioned ([`Environment::initial_launch_phase`]).
        environment.status = STATUS_READY.to_string();
        environment.pending_status = None;
        state
            .environments
            .insert(environment_id.clone(), environment);
        environment_id
    }

    /// The same environment deploying the sample application, which is what a
    /// launch that names no version of its own runs.
    fn settled_worker(
        state: &mut ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
        ordinal: usize,
    ) -> String {
        settled_worker_deploying(state, ordinal, None)
    }

    /// The application the rotation's environments are launched under.
    const ROTATION_APPLICATION: &str = "the rotation application";

    /// Record a version of [`ROTATION_APPLICATION`] whose bundle this service
    /// holds NO readable files for and which is not the sample application — the
    /// release an environment can have no application started from.
    fn version_with_no_readable_bundle(
        state: &mut ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState,
        version_label: &str,
    ) {
        let at = now();
        state.application_versions.insert(
            (ROTATION_APPLICATION.to_string(), version_label.to_string()),
            ApplicationVersion {
                application_name: ROTATION_APPLICATION.to_string(),
                version_label: version_label.to_string(),
                arn: String::new(),
                description: None,
                // A location of the CALLER's, so this is that caller's archive
                // rather than the sample application's.
                source_bundle: Some(S3Location {
                    s3_bucket: Some("the-callers-own-bucket".to_string()),
                    s3_key: Some("bundles/unread.zip".to_string()),
                }),
                bundle: None,
                undeployable_bundle: false,
                process: None,
                status: VERSION_STATUS_UNPROCESSED.to_string(),
                date_created: at,
                date_updated: at,
                tags: Vec::new(),
                sequence: 1,
                pending_processing: None,
            },
        );
    }

    /// RULE: an environment with no application to hand a task TO runs no daemon,
    /// so its queue is not read at all — and it does not hold the rotation still
    /// either: the environments beside it are reached just the same.
    #[test]
    fn an_environment_with_no_application_runs_no_daemon_and_holds_no_rotation() {
        let mut state = ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::default();
        // Three environments: one deploying a release this service holds no
        // readable bundle for, between two that run the sample application.
        let unreadable = "v-unreadable";
        version_with_no_readable_bundle(&mut state, unreadable);
        let first = settled_worker(&mut state, 0);
        let without = settled_worker_deploying(&mut state, 1, Some(unreadable));
        let last = settled_worker(&mut state, 2);

        // One pass wide enough for all three: the one with no application is not
        // among the daemons, and the two beside it are.
        let taken = state.worker_daemons(None, 8);
        let reached: Vec<String> = taken
            .daemons
            .iter()
            .map(|daemon| daemon.environment_id.clone())
            .collect();
        assert_eq!(
            reached,
            vec![first.clone(), last.clone()],
            "expected the environments that run an application and no others, got {reached:?}"
        );
        assert!(
            !reached.contains(&without),
            "an environment with no application to hand a task to must run no daemon, got \
             {reached:?}"
        );

        // And a pass that takes on ONE at a time still reaches both of them, so
        // the environment without an application is not a pass the rotation spends
        // on nothing.
        let mut after: Option<String> = None;
        let mut rotated: Vec<String> = Vec::new();
        for _ in 0..2 {
            let taken = state.worker_daemons(after.as_deref(), 1);
            rotated.extend(
                taken
                    .daemons
                    .iter()
                    .map(|daemon| daemon.environment_id.clone()),
            );
            after = taken.passed;
        }
        assert_eq!(
            rotated,
            vec![first, last],
            "expected the rotation to reach each environment that runs a daemon, got {rotated:?}"
        );
    }

    /// One row: how many worker environments the store holds, and how many of them
    /// ONE pass takes on.
    struct RotationRow {
        case: &'static str,
        environments: usize,
        /// The bound on one pass, which [`MAX_ENVIRONMENTS_PER_PASS`] is one value
        /// of: the rule is about the bound, not about its size.
        limit: usize,
    }

    /// RULE: every environment that runs a daemon is reached. One pass is bounded
    /// ([`MAX_ENVIRONMENTS_PER_PASS`]), so the passes go round the store in
    /// ROTATION — each starts after the environment the one before it stopped at
    /// and wraps at the end — and a store holding more worker environments than one
    /// pass takes on has every one of its queues read within as many passes as the
    /// bound divides it into, rather than its first few read for ever and the rest
    /// left with a daemon that never looks.
    #[test]
    fn every_worker_environment_is_reached_however_many_the_store_holds() {
        // The rows span what the rule generalises over: a store with nothing to
        // poll, one holding fewer environments than a pass takes on, one holding
        // exactly that many, and ones holding more — including a count the bound
        // does not divide, where the last pass wraps past the end.
        let rows = [
            RotationRow {
                case: "a store holding no environment at all",
                environments: 0,
                limit: 4,
            },
            RotationRow {
                case: "fewer environments than one pass takes on",
                environments: 3,
                limit: 4,
            },
            RotationRow {
                case: "exactly as many as one pass takes on",
                environments: 4,
                limit: 4,
            },
            RotationRow {
                case: "twice as many as one pass takes on",
                environments: 8,
                limit: 4,
            },
            RotationRow {
                case: "more than one pass takes on, and not a whole number of passes",
                environments: 7,
                limit: 3,
            },
            RotationRow {
                case: "many environments and a pass that takes on one",
                environments: 5,
                limit: 1,
            },
        ];
        for row in rows {
            let RotationRow {
                case,
                environments,
                limit,
            } = row;
            let mut state = ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::default();
            let mut expected: Vec<String> = (0..environments)
                .map(|ordinal| settled_worker(&mut state, ordinal))
                .collect();
            expected.sort();

            // As many passes as the bound divides the store into, each starting
            // where the one before it stopped — and at least one, so a store with
            // nothing to poll is passed over too.
            let mut reached: ::std::collections::BTreeSet<String> =
                ::std::collections::BTreeSet::new();
            let mut after: Option<String> = None;
            for pass in 0..environments.div_ceil(limit).max(1) {
                let taken = state.worker_daemons(after.as_deref(), limit);
                assert_eq!(
                    taken.daemons.len(),
                    environments.min(limit),
                    "case {case:?} (pass {pass}): expected a pass to take on what the bound \
                     allows, got {:?}",
                    taken
                        .daemons
                        .iter()
                        .map(|daemon| daemon.environment_id.clone())
                        .collect::<Vec<String>>()
                );
                for daemon in &taken.daemons {
                    reached.insert(daemon.environment_id.clone());
                }
                after = taken.passed;
            }
            let reached: Vec<String> = reached.into_iter().collect();
            assert_eq!(
                reached, expected,
                "case {case:?}: expected every worker environment to be reached, got {reached:?}"
            );
        }
    }

    /// RULE: a delivery is claimed PER ENVIRONMENT — one environment runs one
    /// daemon, so that environment has at most one delivery in flight, while the
    /// deliveries of two environments are claimed beside each other; and a claim
    /// given up leaves the environment's daemon free to deliver again.
    #[test]
    fn one_delivery_in_flight_per_environment_and_one_per_environment_only() {
        let engine = ::engine::InMemoryEngine::new();
        // The environments, named as the store mints their ids. Three of them, so
        // a claim held on one says nothing about the next two.
        let environments = ["e-first0000", "e-second000", "e-third0000"];
        let claims: Vec<DeliveryClaim> = environments
            .iter()
            .map(|environment| {
                claim_delivery(&engine, environment).unwrap_or_else(|| {
                    panic!("case {environment:?}: an idle daemon must be claimable")
                })
            })
            .collect();
        for environment in environments {
            assert!(
                claim_delivery(&engine, environment).is_none(),
                "case {environment:?}: a daemon already handing a task over must not be \
                 claimed a second time"
            );
        }
        // The claim of ONE environment is given up; only that environment's
        // daemon becomes free again.
        let mut claims = claims;
        let released = claims.remove(1);
        drop(released);
        for (environment, free) in environments.iter().zip([false, true, false]) {
            let claimed = claim_delivery(&engine, environment);
            assert_eq!(
                claimed.is_some(),
                free,
                "case {environment:?}: expected claimable {free}, got {:?}",
                claimed.is_some()
            );
        }
    }

    /// One sqsd option setting.
    fn sqsd(option_name: &str, value: &str) -> ConfigurationOptionSetting {
        ConfigurationOptionSetting {
            resource_name: None,
            namespace: Some(NAMESPACE_SQSD.to_string()),
            option_name: Some(option_name.to_string()),
            value: Some(value.to_string()),
        }
    }

    /// One configuration the daemon reads, and what it then reads out of it: a
    /// row of [`the_daemon_reads_its_own_configuration`].
    struct ConfiguredRow {
        case: &'static str,
        /// The settings the environment's configuration carries.
        settings: Vec<ConfigurationOptionSetting>,
        /// The path each task is posted to, and the media type it is declared
        /// with.
        path: &'static str,
        mime_type: &'static str,
        /// The spans a taken task and a refused task are held for.
        visibility: i32,
        error_visibility: i32,
    }

    /// RULE: what the daemon posts a task to, and the spans it holds a task for,
    /// are the values the environment's configuration puts in force — the
    /// published default where it states none, and the published default again
    /// for a span that is not a number at all.
    #[test]
    fn the_daemon_reads_its_own_configuration() {
        let rows = [
            ConfiguredRow {
                case: "a configuration that states none of them",
                settings: Vec::new(),
                path: published_sqsd_default(OPTION_HTTP_PATH),
                mime_type: published_sqsd_default(OPTION_MIME_TYPE),
                visibility: 300,
                error_visibility: 2,
            },
            ConfiguredRow {
                case: "a configuration that states every one of them",
                settings: vec![
                    sqsd(OPTION_HTTP_PATH, "/work"),
                    sqsd(OPTION_MIME_TYPE, "text/plain"),
                    sqsd(OPTION_VISIBILITY_TIMEOUT, "43200"),
                    sqsd(OPTION_ERROR_VISIBILITY_TIMEOUT, "0"),
                ],
                path: "/work",
                mime_type: "text/plain",
                visibility: 43200,
                error_visibility: 0,
            },
            ConfiguredRow {
                case: "a span that is not a number",
                settings: vec![sqsd(OPTION_VISIBILITY_TIMEOUT, "soon")],
                path: published_sqsd_default(OPTION_HTTP_PATH),
                mime_type: published_sqsd_default(OPTION_MIME_TYPE),
                visibility: 300,
                error_visibility: 2,
            },
        ];
        for row in &rows {
            let ConfiguredRow {
                case,
                settings,
                path,
                mime_type,
                visibility,
                error_visibility,
            } = row;
            let actual_path = sqsd_text(settings, OPTION_HTTP_PATH);
            assert_eq!(
                actual_path, *path,
                "case {case:?}: expected the path {path:?}, got {actual_path:?}"
            );
            let actual_mime = sqsd_text(settings, OPTION_MIME_TYPE);
            assert_eq!(
                actual_mime, *mime_type,
                "case {case:?}: expected the media type {mime_type:?}, got {actual_mime:?}"
            );
            let actual_visibility = sqsd_seconds(settings, OPTION_VISIBILITY_TIMEOUT);
            assert_eq!(
                actual_visibility, *visibility,
                "case {case:?}: expected the visibility timeout {visibility}, got \
                 {actual_visibility}"
            );
            let actual_error = sqsd_seconds(settings, OPTION_ERROR_VISIBILITY_TIMEOUT);
            assert_eq!(
                actual_error, *error_visibility,
                "case {case:?}: expected the error visibility timeout {error_visibility}, got \
                 {actual_error}"
            );
        }
    }

    /// RULE: the request the daemon posts carries the message's body and the
    /// headers that describe it — the queue it came from, its id, how often it
    /// has been delivered, who sent it, when it was first received, and each of
    /// the message's own attributes.
    #[test]
    fn the_posted_task_carries_the_message_and_what_describes_it() {
        let daemon = WorkerDaemon {
            environment_id: "e-worker1234".to_string(),
            region: "us-west-2".to_string(),
            queue_url: "https://sqs.us-west-2.amazonaws.com/000000000000/work".to_string(),
            queue_name: "work".to_string(),
            http_path: "/work".to_string(),
            mime_type: "application/json".to_string(),
            visibility_timeout: 300,
            error_visibility_timeout: 2,
        };
        let message = ::aws_sdk_sqs::types::Message::builder()
            .message_id("11112222-3333-4444-5555-666677778888")
            .receipt_handle("receipt")
            .body("{\"task\":\"one\"}")
            .attributes(
                ::aws_sdk_sqs::types::MessageSystemAttributeName::ApproximateReceiveCount,
                "2",
            )
            .attributes(
                ::aws_sdk_sqs::types::MessageSystemAttributeName::SenderId,
                "AIDASENDER",
            )
            .attributes(
                ::aws_sdk_sqs::types::MessageSystemAttributeName::ApproximateFirstReceiveTimestamp,
                "1764000000000",
            )
            .message_attributes(
                "kind",
                ::aws_sdk_sqs::types::MessageAttributeValue::builder()
                    .data_type("String")
                    .string_value("report")
                    .build()
                    .expect("a well-formed attribute"),
            )
            .build();
        let posted = posted_task(&daemon, &message);
        assert_eq!(
            posted.method, "POST",
            "a task is POSTed to the application, got {:?}",
            posted.method
        );
        assert_eq!(
            posted.path, daemon.http_path,
            "expected the configured path, got {:?}",
            posted.path
        );
        assert_eq!(
            posted.body,
            b"{\"task\":\"one\"}".to_vec(),
            "expected the message's own body, got {:?}",
            String::from_utf8_lossy(&posted.body)
        );
        // (the header, the value the message describes)
        let expected: &[(&str, &str)] = &[
            ("content-type", "application/json"),
            ("user-agent", SQSD_USER_AGENT),
            (HEADER_SQSD_QUEUE, "work"),
            (
                HEADER_SQSD_MESSAGE_ID,
                "11112222-3333-4444-5555-666677778888",
            ),
            (HEADER_SQSD_RECEIVE_COUNT, "2"),
            (HEADER_SQSD_SENDER_ID, "AIDASENDER"),
            ("x-aws-sqsd-attr-kind", "report"),
        ];
        for (name, value) in expected {
            let actual = posted
                .headers
                .iter()
                .find(|(header, _)| header == name)
                .map(|(_, value)| value.as_str());
            assert_eq!(
                actual,
                Some(*value),
                "case {name:?}: expected {value:?}, got {actual:?} in {:?}",
                posted.headers
            );
        }
        let first_received = posted
            .headers
            .iter()
            .find(|(header, _)| header == HEADER_SQSD_FIRST_RECEIVED_AT)
            .map(|(_, value)| value.clone())
            .expect("the daemon states when it first received the message");
        assert_eq!(
            first_received, "2025-11-24T16:00:00Z",
            "expected the instant the queue reported, got {first_received:?}"
        );
    }
}
