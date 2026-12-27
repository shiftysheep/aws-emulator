// SPDX-License-Identifier: CC0-1.0

//! The LAUNCH of an environment: every member a freshly launched environment
//! starts out carrying, and what storing one records.
//!
//! "Launches an environment for the specified application using the specified
//! configuration" is what `CreateEnvironment` does, and `ComposeEnvironments`
//! — "create or update a group of environments that each run a separate
//! component of a single application" — launches one per environment manifest
//! it was handed. The two resolve WHAT to launch from different places (one
//! from the request, the other from the manifest in a version's source bundle),
//! but a launched environment is the same resource either way: the same status
//! and health it starts in, the same address it publishes, the same resources
//! provisioned for it and the same move to `Ready` the clock owes it.
//!
//! So the record a launch produces is built HERE, from [`EnvironmentLaunch`],
//! and both operations hand their resolved values over rather than writing the
//! member list twice — two launches cannot disagree about what a new
//! environment carries.
//!
//! Split out of [`super`], which holds the store the environments live in.

use super::*;

/// What an operation that launches an environment has RESOLVED about it: the
/// identity the store minted for it, the address it publishes, and the
/// configuration it runs.
///
/// Every member is already resolved — a solution stack looked up in the
/// published catalog, a tier filled in from the model's defaults, the option
/// settings merged from whatever sources the operation draws on — so this
/// carries no request and makes no decision an operation's own contract owns.
#[derive(Debug)]
pub struct EnvironmentLaunch<'a> {
    /// The `EnvironmentId` the store minted ([`super::ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::next_environment_id`]).
    pub environment_id: String,
    pub environment_name: String,
    /// Creation order within this emulator
    /// ([`super::ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::next_counter`]).
    pub sequence: u64,
    /// The region the launching request was addressed to.
    pub region: &'a str,
    /// The CNAME prefix this environment takes: the one the request supplied, or
    /// the one generated for a launch that named none
    /// ([`super::launch_cname_prefix`], which both launching calls resolve it
    /// through).
    pub cname_prefix: String,
    /// Whether the CALLER STATED that prefix — through `CreateEnvironment`'s own
    /// `CNAMEPrefix` parameter, or through the `CName` the environment manifest
    /// declares — rather than this service generating it
    /// ([`super::launch_cname_prefix`]).
    ///
    /// Which decides whether the LAUNCH already knows the CNAME it will answer at:
    /// "If specified, the environment attempts to use this value as the prefix for
    /// the CNAME... If not specified, the CNAME is generated automatically by
    /// appending a random alphanumeric string to the environment name"
    /// (`CreateEnvironmentMessage$CNAMEPrefix`), so a stated prefix names the
    /// environment's CNAME from the accepted call onwards and a generated one is
    /// resolved by the provisioning ([`Environment::published_cname`]).
    pub cname_prefix_stated: bool,
    pub application_name: &'a str,
    pub version_label: Option<String>,
    pub solution_stack_name: Option<String>,
    pub platform_arn: Option<String>,
    pub template_name: Option<String>,
    pub description: Option<String>,
    /// The tier to launch, with every member the caller left out already filled
    /// in ([`super::environment_tier_with_defaults`]).
    pub tier: Option<EnvironmentTier>,
    pub option_settings: Vec<ConfigurationOptionSetting>,
    pub operations_role: Option<String>,
    pub tags: Vec<Tag>,
    /// "A list of links to other environments in the same group", which only an
    /// environment composed from a manifest that declares them has.
    pub environment_links: Vec<EnvironmentLink>,
    /// The request this launch belongs to, which the completion event is
    /// attributed to.
    pub request_id: &'a str,
}

impl Environment {
    /// The record a launch starts the environment out with: `Launching`
    /// ("Environment is in the process of initial deployment"), reporting the
    /// default health of a new environment, with its own Amazon Web Services
    /// resources provisioned and the move to `Ready` the clock owes it.
    pub fn launching(launch: EnvironmentLaunch<'_>) -> Self {
        let EnvironmentLaunch {
            environment_id,
            environment_name,
            sequence,
            region,
            cname_prefix,
            cname_prefix_stated,
            application_name,
            version_label,
            solution_stack_name,
            platform_arn,
            template_name,
            description,
            tier,
            option_settings,
            operations_role,
            tags,
            environment_links,
            request_id,
        } = launch;
        let created = now();
        // The NAME this environment CARRIES: the prefix it took, a label of its
        // own, the Region, and the zone this service's names sit in
        // ([`published_environment_cname`]) — the name whose first label is that
        // prefix, which `CheckDNSAvailability` reports the prefix reserves a name
        // for.
        //
        // RESOLVED BY THE LAUNCH, which is why the launching call itself answers
        // with the name: the name is the environment's from the moment the launch
        // takes that prefix, and taking it is what makes the prefix unavailable to
        // every later launch ([`environment_holding_cname_prefix`]).
        let cname = published_environment_cname(region, &cname_prefix, &environment_id);
        let mut environment = Self {
            arn: environment_arn(region, application_name, &environment_name),
            region: region.to_string(),
            application_name: application_name.to_string(),
            version_label,
            solution_stack_name,
            platform_arn,
            template_name,
            description,
            // The name this environment carries, and the prefix it RESERVES: the
            // launch took that prefix, so the name it forms is this
            // environment's — the name whose traffic it answers, and the prefix
            // reserved against every other launch for as long as this environment
            // lives and carries the name it took.
            cname,
            reserved_cname_prefix: Some(cname_prefix),
            cname_prefix_stated,
            // The socket this environment's own address is answered on is opened
            // by the launching CALL, once the record below holds the id that
            // socket serves ([`open_environment_address`]).
            endpoint_authority: None,
            // And so is the socket the NAME it carries is answered on
            // ([`open_environment_name_address`]).
            cname_authority: None,
            tier,
            option_settings,
            // A launch deploys the configuration it was given, so there is no
            // configuration waiting to be deployed beside it: a DRAFT
            // configuration is what an UPDATE of a running environment creates.
            draft_configuration: None,
            operations_role,
            // "Launching: Environment is in the process of initial deployment."
            status: STATUS_LAUNCHING.to_string(),
            // "Grey: Default health for a new environment."
            health: HEALTH_GREY.to_string(),
            health_status: Some(HEALTH_STATUS_PENDING.to_string()),
            abortable_operation_in_progress: false,
            date_created: created,
            date_updated: created,
            date_terminated: None,
            tags,
            sequence,
            // The launch provisions the instances below, which is when the week
            // until a managed replacement of them is due starts; the field is
            // dated with the launch so the record never carries no date at all.
            instances_replaced_at: created,
            // The process those instances run the application as: the launch
            // starts the FIRST one, and the number moves when it is replaced
            // ([`Environment::app_process_generation`]).
            app_process_generation: 1,
            // Nothing has dialled this environment's address yet, so its
            // application has answered no request for the health agent to report
            // on ([`super::served_requests`]).
            served_answers: Vec::new(),
            // The launch is this environment's own provisioning and no
            // deployment to instances it already runs, so there is no batched
            // deployment in flight over it ([`super::version_deployment`]): one
            // is recorded by the update that starts it.
            in_flight_deployment: None,
            // Nothing has been sent to this environment's instances yet, so the
            // round the load balancer spreads its traffic over starts at its
            // first instance ([`Environment::next_served_instance`]).
            served_instance_cursor: 0,
            // A launch deletes nothing: the queues a termination releases are
            // recorded when the clock completes that termination
            // ([`Environment::materialize_due`]).
            released_queues: Vec::new(),
            // "This number increases by one each time that you deploy source
            // code or change instance configuration settings": the launch is
            // this environment's first deployment, which is what its instances
            // report running.
            deployment_id: 1,
            // Provisioned below, from the tier and the options this record now
            // carries, so the inventory is derived from the stored environment
            // rather than from the launch a second time.
            resources: None,
            // The launch the clock owes: `Launching` -> `Ready`.
            pending_status: Some(PendingStatus::launch_completion(
                request_id,
                &environment_name,
            )),
            environment_links,
            environment_id,
            environment_name,
        };
        // "Launches an environment for the specified application using the
        // specified configuration": the launch provisions the environment's own
        // Amazon Web Services resources — its Auto Scaling group, the launch
        // template it launches instances from, those instances, and the load
        // balancer or the worker queue its tier and its options call for —
        // which is what `DescribeEnvironmentResources` then reports.
        environment.provision_resources();
        environment
    }
}

impl ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState {
    /// Store a freshly launched environment under both the keys an operation
    /// resolves one by, and record that the launching call's activity has
    /// STARTED.
    ///
    /// The completion event is recorded when the clock makes the move to
    /// `Ready` due, so what is recorded here is only that the launch began,
    /// under the request that asked for it. `operation_name` is the operation
    /// performing the launch, as the service names it in that message, since a
    /// client follows the launch through the call that asked for it.
    pub fn store_launched_environment(
        &mut self,
        environment: Environment,
        request_id: &str,
        operation_name: &str,
    ) {
        let subject = environment.event_subject();
        // Under the name in the namespace it belongs to: the Region the
        // environment was created in ([`Self::environment_name_index`]).
        self.environment_name_index.insert(
            (
                environment.region.clone(),
                environment.environment_name.clone(),
            ),
            environment.environment_id.clone(),
        );
        self.environments
            .insert(environment.environment_id.clone(), environment);
        self.record_activity_start(request_id, operation_name, subject);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The store scope the processes of these environments are keyed by
    /// ([`ProcessIdentity::of_generation`]). Named for this suite, so a start
    /// recorded here is a start of no other suite's process.
    const SCOPE: &str = "the launch-settling suite's own store";

    /// A launch of `environment_name` as an operation hands one over, with
    /// everything the rule does not turn on left at what a request that states
    /// none resolves to.
    fn launched(
        environment_id: &str,
        environment_name: &str,
        tier: Option<EnvironmentTier>,
        version_label: Option<&str>,
    ) -> Environment {
        Environment::launching(EnvironmentLaunch {
            environment_id: environment_id.to_string(),
            environment_name: environment_name.to_string(),
            sequence: 1,
            region: "us-west-2",
            cname_prefix: environment_name.to_string(),
            cname_prefix_stated: false,
            application_name: "the launch-settling application",
            version_label: version_label.map(str::to_string),
            solution_stack_name: None,
            platform_arn: None,
            template_name: None,
            description: None,
            tier,
            option_settings: Vec::new(),
            operations_role: None,
            tags: Vec::new(),
            environment_links: Vec::new(),
            request_id: "the launch-settling request",
        })
    }

    /// One shape of launch, and whether the application it deploys has been asked
    /// to start on the instances without having come up.
    struct Row<'a> {
        case: &'a str,
        environment_id: &'a str,
        environment_name: &'a str,
        /// The tier the launch names, `None` for the web tier a request that
        /// states none takes ("if the tier is not specified, the default is
        /// WebServer").
        tier: Option<EnvironmentTier>,
        /// The release the launch deploys, `None` for one that deploys the
        /// platform's sample application.
        version_label: Option<&'a str>,
        /// Whether a start of this environment's process is OUTSTANDING when the
        /// clock settles the launch: the state an application that has not come
        /// up on the instances leaves behind
        /// ([`process_start_outstanding`]).
        start_outstanding: bool,
    }

    /// The tier a worker environment names, as the model spells it.
    fn worker_tier() -> EnvironmentTier {
        EnvironmentTier {
            name: Some("Worker".to_string()),
            r#type: Some("SQS/HTTP".to_string()),
            version: Some("1.0".to_string()),
        }
    }

    /// RULE: a launch settles on the CLOCK alone. An environment a launch created
    /// reports `Launching` ("Environment is in the process of initial
    /// deployment") until one [`STATUS_TRANSITION_SPAN`] has passed and reports
    /// `Ready` ("Environment is available to have an action performed on it")
    /// from then on — whatever the application deployed on its instances is
    /// doing, since the launch waits for no process of this emulator's to come up
    /// ([`PendingStatus::waits_for_the_application`], which only a DEPLOYMENT to
    /// instances an environment already runs carries). So a client that polls a
    /// launch is answered `Ready` within that span, and the guards that turn on a
    /// running environment — the refusal `DeleteApplication` answers with, driven
    /// end to end in `tests/all/application_lifecycle_guard.rs` — become
    /// reachable.
    #[test]
    fn a_launch_settles_on_the_clock_alone_whatever_its_application_does() {
        // The rows span what the rule generalises over: the tier the launch names,
        // whether it deploys a release of its own or the sample application, and
        // whether the application it deploys has come up on the instances at all.
        let rows = [
            Row {
                case: "a web-tier launch deploying the sample application",
                environment_id: "e-settles-web",
                environment_name: "settles-web",
                tier: None,
                version_label: None,
                start_outstanding: false,
            },
            Row {
                case: "a web-tier launch deploying a release of its own",
                environment_id: "e-settles-release",
                environment_name: "settles-release",
                tier: Some(environment_tier_with_defaults(None)),
                version_label: Some("v1"),
                start_outstanding: false,
            },
            Row {
                case: "a worker-tier launch",
                environment_id: "e-settles-worker",
                environment_name: "settles-worker",
                tier: Some(worker_tier()),
                version_label: Some("v1"),
                start_outstanding: false,
            },
            Row {
                case: "a launch whose application has not come up on the instances",
                environment_id: "e-settles-stalled-start",
                environment_name: "settles-stalled",
                tier: None,
                version_label: Some("v1"),
                start_outstanding: true,
            },
        ];

        for row in rows {
            let case = row.case;
            let mut environment = launched(
                row.environment_id,
                row.environment_name,
                row.tier.clone(),
                row.version_label,
            );
            if row.start_outstanding {
                // The application the launch deploys has been ASKED to start and
                // has not come up, which is the state that would hold a
                // deployment back ([`process_start_outstanding`]). It is recorded
                // under the generation a wait CONSULTS — the process a deployment
                // is putting on the instances, which is the one past the
                // generation they are running
                // ([`Environment::waits_for_the_application_at`]) — so the row is
                // really in the state that would stall the settling, rather than
                // in one no wait would look at.
                let starting = ProcessIdentity::of_generation(
                    &environment,
                    SCOPE,
                    environment.app_process_generation.saturating_add(1),
                );
                record_process_start_requested(&starting);
                assert!(
                    process_start_outstanding(&starting),
                    "case {case:?}: the row needs an outstanding start, the register reports \
                     none"
                );
            }

            // What the launching call itself answers with, and what it owes.
            assert_eq!(
                environment.status, STATUS_LAUNCHING,
                "case {case:?}: expected the launch to report {STATUS_LAUNCHING:?}, got {:?}",
                environment.status
            );
            assert_eq!(
                environment.health, HEALTH_GREY,
                "case {case:?}: expected the default health of a new environment, got {:?}",
                environment.health
            );
            assert_eq!(
                environment.health_status.as_deref(),
                Some(HEALTH_STATUS_PENDING),
                "case {case:?}: expected a pending health status, got {:?}",
                environment.health_status
            );
            let waits = environment
                .pending_status
                .as_ref()
                .is_some_and(|pending| pending.waits_for_the_application);
            assert!(
                !waits,
                "case {case:?}: a launch must wait for nothing but the clock, its pending \
                 change is {:?}",
                environment.pending_status
            );

            // The span is never zero: a caller reading the environment straight
            // after the call still sees the status the launch is in.
            let accepted = Instant::now();
            let settled = environment.materialize_due(accepted, SCOPE);
            assert!(
                settled.is_none(),
                "case {case:?}: the launch must not be settled before its span has passed, it \
                 completed with {settled:?}"
            );
            assert_eq!(
                environment.status, STATUS_LAUNCHING,
                "case {case:?}: expected the environment to still report {STATUS_LAUNCHING:?}, \
                 got {:?}",
                environment.status
            );

            // And once the clock has made the move due — read at that instant
            // rather than waited out — the environment is available, reporting
            // the health of one that is, and the launch's completion is the
            // event it records.
            let due = accepted + STATUS_TRANSITION_SPAN;
            let completed = environment.materialize_due(due, SCOPE);
            let completed = completed.unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the launch to settle once its span had passed, the \
                     environment reports {:?}",
                    environment.status
                )
            });
            assert_eq!(
                environment.status, STATUS_READY,
                "case {case:?}: expected {STATUS_READY:?}, got {:?}",
                environment.status
            );
            assert_eq!(
                environment.health, HEALTH_GREEN,
                "case {case:?}: expected {HEALTH_GREEN:?}, got {:?}",
                environment.health
            );
            assert_eq!(
                environment.health_status.as_deref(),
                Some(HEALTH_STATUS_OK),
                "case {case:?}: expected {HEALTH_STATUS_OK:?}, got {:?}",
                environment.health_status
            );
            assert_eq!(
                completed.message,
                format!(
                    "Successfully launched environment: {}",
                    row.environment_name
                ),
                "case {case:?}: unexpected completion event message"
            );
            assert_eq!(
                completed.severity, SEVERITY_INFO,
                "case {case:?}: expected the completion to be informational, got {:?}",
                completed.severity
            );
        }
    }
}
