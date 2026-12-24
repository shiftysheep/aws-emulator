// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 instance an image build runs on, and the AMI the build makes OF that
//! instance.
//!
//! An image build does not register an image out of nothing: an infrastructure configuration is
//! "the environment in which your image will be built and tested" and names the network of "the
//! instance used to customize your Amazon EC2 AMI", a recipe's `parentImage` is "the base image
//! for customizations specified in the image recipe", and its `blockDeviceMappings` are the
//! devices that instance is launched with. So a build LAUNCHES an instance from the base image
//! it resolved, customizes it, and the AMI it hands back is an image OF that instance —
//! `ec2:CreateImage`, whose answer "creates an Amazon EBS-backed AMI from an Amazon EBS-backed
//! instance".
//!
//! That is what makes every member of the output AMI the AMI's own registration rather than a
//! default: EC2 derives the architecture, the root device and its mapping, the virtualization
//! type, the enhanced-networking, boot-mode and IMDS attributes and the provenance of an image
//! it creates from the instance it images and the AMI that instance runs. Nothing here states
//! any of them; this module launches the instance and asks EC2 to image it, and the AMI it
//! records is the one EC2 answered for.
//!
//! The two things Image Builder itself decides are the AMI's name and description
//! ([`super::PlannedImageBuild`], read off the build's own configurations) and the tags the
//! service applies to what it creates ([`CREATED_BY_TAG`], [`EC2_IMAGE_BUILDER_ARN_TAG`] — two
//! of the keys a caller may not write itself, "Tags that begin with `aws:` or match one of the
//! following reserved keys: CreatedBy, Ec2ImageBuilderArn, Name, or Tags").
//!
//! ## Why the imaging finishes in a task of its own
//!
//! An instance is not imageable the instant it is launched: EC2 answers a launch with a
//! `pending` instance and the move to `running` is its own clock's, while "creates an Amazon
//! EBS-backed AMI from an Amazon EBS-backed instance that is either running or stopped" is what
//! `CreateImage` serves. The call that queues a build therefore launches the build instance and
//! hands the imaging to a task that waits for EC2's clock — not for a span of its own — exactly
//! as the build itself waits for the stages it passes through ([`super::IMAGE_BUILD_SPAN`]).
//! Nothing a client reads depends on when that task runs: an image reports what its build
//! produced only from the instant the build is due on
//! ([`super::ImageBuildVersionRecord::output_resources`]), which is several stages after the
//! instance is imageable.
//!
//! That task is also what GIVES the instance back. An infrastructure configuration is "the
//! environment in which your image will be built and tested", so the instance it describes
//! exists for as long as that image creation does, and "Image Builder terminates build and test
//! instances when image creation ENDS" — not when the AMI has been made, which is one stage of
//! several. So the task waits for the build to reach one of the end states a build ends in and
//! terminates the instance then, and only where the configuration asks for that
//! ([`give_back_the_build_instance`]).
//!
//! The work in flight is CAPPED ([`MAX_CONCURRENT_BUILD_IMAGINGS`]): one slot is taken per build
//! and held for the WHOLE of it — the imaging and the giving back of the instance alike — so the
//! work this leaves behind cannot grow with the rate builds are queued at. A build that finds
//! every slot taken waits for one rather than losing the AMI it produced, and the number of
//! builds waiting is itself bounded: a task belongs to a build this store still holds, and a
//! store holds at most [`super::MAX_IMAGES`] of them.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use ::smithy_server_runtime::EmbeddedEmulator;

use crate::ops::types::InstanceBlockDeviceMapping;

use super::{
    ComAmazonawsImagebuilderImagebuilderState, OutputAmiRecord, IMAGE_STATUS_PENDING,
};

/// The tag Image Builder files the ARN of the build that produced a resource under, one of the
/// keys the service reserves for its own use ([`super::RESERVED_RESOURCE_TAG_KEYS`]).
pub const EC2_IMAGE_BUILDER_ARN_TAG: &str = "Ec2ImageBuilderArn";

/// The tag Image Builder marks a resource IT created with, the second of those reserved keys.
pub const CREATED_BY_TAG: &str = "CreatedBy";

/// What that tag carries: this service, under the name AWS publishes it as.
pub const CREATED_BY_VALUE: &str = "EC2 Image Builder";

/// The form an `ImageId` carries a reference Amazon EC2 resolves through Parameter Store in:
/// "Alternatively, you can specify a Systems Manager parameter, using one of the following
/// formats. The Systems Manager parameter will resolve to an AMI ID on launch"
/// (`ec2:RunInstances`' `ImageId`) — so a base image named by an `ssm:`-prefixed parameter is
/// handed to the launch in that form and resolved by the service that owns the parameter.
const EC2_SSM_IMAGE_REFERENCE_PREFIX: &str = "resolve:ssm:";

/// How many builds this process runs the EC2 work of at once: imaging the build instance and
/// giving it back.
const MAX_CONCURRENT_BUILD_IMAGINGS: usize = 16;

/// The slots that work takes, one per build, held until the build's instance has been given
/// back.
static IMAGING_SLOTS: ::tokio::sync::Semaphore =
    ::tokio::sync::Semaphore::const_new(MAX_CONCURRENT_BUILD_IMAGINGS);

/// How long the imaging waits for a state Amazon EC2's own clock owes a resource it holds.
///
/// Generous on purpose: what is waited for is the CONDITION — an instance that can be imaged, an
/// AMI that has finished registering — and the deadline is only there so a task cannot outlive
/// the emulator waiting for an answer that will never come.
const EC2_READINESS_DEADLINE: Duration = Duration::from_secs(120);

/// How long the imaging waits between two looks at that resource.
const EC2_READINESS_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Whether the build and test instances of a build that ended WITHOUT a failure are terminated
/// where the infrastructure configuration states nothing.
///
/// `terminateInstanceOnCompletion` is nullable and the model gives it no default, so a
/// configuration no request set it on states nothing about keeping its instances — and keeping
/// them is what a configuration asks for by setting the member, as the failure side's own
/// documentation says it is for ("When `false`, Image Builder retains the instance so that you
/// can debug it"). So the instances of such a build are given back, as
/// [`super::DEFAULT_TERMINATE_INSTANCE_ON_FAILURE`] has them be on the other ending.
const DEFAULT_TERMINATE_INSTANCE_ON_COMPLETION: bool = true;

/// How long the task that gives a build instance back waits for the build it runs to END.
///
/// Generous on purpose, like the EC2 wait above: what is waited for is the CONDITION — a build
/// that has reached one of its end states — and the deadline is only there so a task cannot
/// outlive the emulator waiting for an end that will never come.
const BUILD_END_DEADLINE: Duration = Duration::from_secs(600);

/// How long that task waits between two looks at the build.
///
/// A whole second, unlike the EC2 wait above: the build's own stages are spans of seconds
/// ([`super::IMAGE_BUILD_SPAN`]), so this is the granularity the end of one is observable at, and
/// a build that is still running costs this store's guard one acquisition a second rather than
/// ten.
const BUILD_END_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// How many instance types one build tries before giving up on launching its instance.
///
/// `instanceTypes` is a LIST — "the instance types of the build and test instances" — so a build
/// may be given several and launches on one of them; the candidates are tried in the order the
/// configuration named them, with the type EC2 offers for the base image's architecture behind
/// them ([`build_instance_types`]).
const MAX_BUILD_INSTANCE_TYPE_CANDIDATES: usize = 4;

/// What one build's instance and the AMI made of it are created as: everything the build, its
/// recipe and its configurations decide, read off this store where the build was filed.
#[derive(Debug, Clone)]
pub struct PlannedImageBuild {
    /// The ARN of the build version this is the build of, which the AMI is recorded on and
    /// which the service's own tag carries.
    pub build_version_arn: String,
    /// The Region the build runs in, which is the Region its instance and its AMI live in.
    pub region: String,
    /// The name the output AMI carries ([`super::output_ami_name`]).
    pub ami_name: String,
    /// The description it carries, when the build's configuration or its recipe gives one.
    pub ami_description: Option<String>,
    /// The tags the output AMI carries beside the two the service applies itself: the ones the
    /// build's distribution configuration and its recipe asked for.
    pub ami_tags: BTreeMap<String, String>,
    /// The base image the build resolved its recipe's `parentImage` to, which the build
    /// instance is launched from.
    pub base_image: String,
    /// "The instance types of the build and test instances", as the infrastructure
    /// configuration named them.
    pub instance_types: Vec<String>,
    /// "The subnet ID in which to place the instance used to customize your Amazon EC2 AMI".
    pub subnet_id: Option<String>,
    /// "The security group IDs to associate with the instance used to customize your Amazon
    /// EC2 AMI".
    pub security_group_ids: Vec<String>,
    /// "The block device mappings of the image recipe", which are the devices the build
    /// instance is launched with and therefore the devices its AMI describes.
    pub block_device_mappings: Vec<InstanceBlockDeviceMapping>,
    /// The OTHER target Regions the build's distribution configuration names, each of which
    /// gets a copy of the AMI this build registers ([`super::PlannedDistribution`]).
    pub distributions: Vec<super::PlannedDistribution>,
    /// Whether "Image Builder terminates build and test instances when image creation ends
    /// without a failure", as the build's infrastructure configuration holds it — `None` for a
    /// configuration no request set it on
    /// ([`super::InfrastructureConfigurationRecord::terminate_instance_on_completion`]).
    pub terminate_instance_on_completion: Option<bool>,
    /// Whether Image Builder "terminates the build and test instances when the image build
    /// fails", as that configuration holds it — a configuration that set it to `false` keeps the
    /// instance of a failed build, which is what that member says: "When `false`, Image Builder
    /// retains the instance so that you can debug it."
    pub terminate_instance_on_failure: bool,
}

/// Run the build `planned` describes: launch its instance with Amazon EC2 and record the AMI
/// EC2 makes of that instance on the build version.
///
/// Called by the operations that QUEUE a build, after the build version has been filed and this
/// store's guard is released. Nothing is reported as produced that EC2 did not answer for: the
/// AMI is read back through `ec2:DescribeImages` after it is created, and a build whose instance
/// could not be launched records nothing — no id EC2 would not resolve is invented here.
pub async fn build_output_ami_on_an_instance(
    callback: &EmbeddedEmulator,
    state: &::engine::ServiceState<ComAmazonawsImagebuilderImagebuilderState>,
    planned: PlannedImageBuild,
) {
    let Some(client) = super::ec2_client_for(callback, &planned.region) else {
        return;
    };
    let Some(base_image) = base_image_reference(state, &client, &planned).await else {
        // At `warn`: a base image this emulator resolves no AMI for is one no build instance
        // can be launched from, which IS why such a build reports no output AMI. The caller's
        // own value is rendered in its escaped `Debug` form, so a reference carrying a newline
        // cannot forge a log line.
        ::tracing::warn!(
            base_image = ?planned.base_image,
            "the base image of an image build names no AMI of this account, so the build \
             launched no instance and produced no AMI"
        );
        return;
    };
    let Some(instance_id) = launch_build_instance(&client, &planned, &base_image).await else {
        return;
    };
    image_the_build_instance_when_it_is_running(callback, state.clone(), planned, instance_id);
}

/// How Amazon EC2 addresses the base image the build instance is launched from, or `None` when
/// the reference names no image EC2 resolves.
///
/// Each identifier form `parentImage` admits is handed to the service that owns it rather than
/// resolved a second time here:
///
/// * an AMI id is EC2's own and is launched from as it stands;
/// * a Systems Manager parameter is launched from in the form EC2 resolves through Parameter
///   Store ([`EC2_SSM_IMAGE_REFERENCE_PREFIX`]);
/// * an image ARN of AWS's own published catalog names an image Amazon publishes an AMI for,
///   resolved against EC2's own catalog by the name Amazon publishes that base image under
///   ([`super::published_base_image`]);
/// * an Image Builder image ARN of this account names an image of this service, whose own
///   build recorded the AMI it produced — so the build runs on that AMI, which is what makes a
///   chain of builds build on one another;
/// * every other form names a catalog nothing here resolves an AMI from.
async fn base_image_reference(
    state: &::engine::ServiceState<ComAmazonawsImagebuilderImagebuilderState>,
    client: &::aws_sdk_ec2::Client,
    planned: &PlannedImageBuild,
) -> Option<String> {
    let reference = planned.base_image.as_str();
    if super::is_ami_id(reference) {
        return Some(reference.to_string());
    }
    if let Some(parameter) = super::ssm_parameter_reference(reference) {
        return Some(format!("{EC2_SSM_IMAGE_REFERENCE_PREFIX}{parameter}"));
    }
    if let Some((published, _)) = super::managed_image(reference, &planned.region) {
        return super::published_base_image(
            client,
            &planned.region,
            published.base_image_name_pattern,
        )
        .await
        .map(|ami| ami.image);
    }
    // The guard is taken and dropped here, so nothing of this store is held across the hops
    // above or below it.
    let built = {
        let store = state.lock();
        store
            .resolve_image(reference, &planned.region, ::std::time::SystemTime::now())
            .and_then(|record| record.output_amis.first().map(|ami| ami.image.clone()))
    };
    built.filter(|image| super::is_ami_id(image))
}

/// Launch the build instance of `planned` from `base_image` and answer the instance EC2 minted,
/// or `None` when no candidate instance type could be launched.
///
/// The instance is launched into the network the build was told to build on and with the devices
/// its recipe describes, so the AMI made of it describes those devices — and it carries the two
/// tags the service marks what it creates with, so a client can see which build an instance
/// belongs to.
async fn launch_build_instance(
    client: &::aws_sdk_ec2::Client,
    planned: &PlannedImageBuild,
    base_image: &str,
) -> Option<String> {
    let mappings = launch_block_device_mappings(&planned.block_device_mappings);
    let tags = service_applied_tags(&planned.build_version_arn);
    let candidates = build_instance_types(client, base_image, planned).await;
    for instance_type in &candidates {
        let launched = client
            .run_instances()
            .image_id(base_image)
            .min_count(1)
            .max_count(1)
            .set_instance_type(
                instance_type
                    .as_ref()
                    .map(|named| ::aws_sdk_ec2::types::InstanceType::from(named.as_str())),
            )
            .set_subnet_id(planned.subnet_id.clone())
            .set_security_group_ids(
                (!planned.security_group_ids.is_empty())
                    .then(|| planned.security_group_ids.clone()),
            )
            .set_block_device_mappings((!mappings.is_empty()).then(|| mappings.clone()))
            .tag_specifications(
                ::aws_sdk_ec2::types::TagSpecification::builder()
                    .resource_type(::aws_sdk_ec2::types::ResourceType::Instance)
                    .set_tags(Some(tags.clone()))
                    .build(),
            )
            .send()
            .await;
        match launched {
            Ok(answer) => {
                if let Some(instance_id) = answer
                    .instances()
                    .iter()
                    .filter_map(|instance| instance.instance_id())
                    .find(|instance_id| !instance_id.is_empty())
                {
                    return Some(instance_id.to_string());
                }
            }
            Err(error) => {
                // At `warn`: a build whose instance cannot be launched produces no AMI, which is
                // worth seeing, and EC2's own refusal is why.
                ::tracing::warn!(
                    instance_type = ?instance_type,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the build instance of an image build could not be launched with the \
                     emulator's EC2"
                );
            }
        }
    }
    None
}

/// The instance types the build tries, in order: the ones its infrastructure configuration
/// named, and behind them one Amazon EC2 offers for the architecture of the base image.
///
/// A `None` entry names NO type, which is the launch EC2 makes for a request that asks for none
/// — the fallback for a base image whose architecture EC2 was not asked about, a reference it
/// resolves on launch among them.
async fn build_instance_types(
    client: &::aws_sdk_ec2::Client,
    base_image: &str,
    planned: &PlannedImageBuild,
) -> Vec<Option<String>> {
    let mut candidates: Vec<Option<String>> = planned
        .instance_types
        .iter()
        .filter(|named| !named.is_empty())
        .take(MAX_BUILD_INSTANCE_TYPE_CANDIDATES)
        .map(|named| Some(named.clone()))
        .collect();
    candidates.push(match base_image_architecture(client, base_image).await {
        Some(architecture) => offered_instance_type(client, &architecture).await,
        None => None,
    });
    candidates
}

/// The architecture the AMI `base_image` was registered for, as EC2 answers for it, or `None`
/// when EC2 resolves no image under that reference — a reference it resolves only on launch
/// among them.
async fn base_image_architecture(
    client: &::aws_sdk_ec2::Client,
    base_image: &str,
) -> Option<String> {
    if !super::is_ami_id(base_image) {
        return None;
    }
    let described = client.describe_images().image_ids(base_image).send().await;
    let images = match described {
        Ok(answer) => answer.images,
        Err(error) => {
            ::tracing::warn!(
                base_image = ?base_image,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the base image of an image build could not be described by the emulator's EC2"
            );
            return None;
        }
    };
    images
        .unwrap_or_default()
        .first()
        .and_then(|image| image.architecture())
        .map(|architecture| architecture.as_str().to_string())
}

/// One instance type Amazon EC2 offers for `architecture`, as EC2's own catalog answers, or
/// `None` when it offers none.
///
/// "Specify an instance type and an AMI that have matching architectures": an instance runs the
/// machine code its AMI holds, so the type the build runs on is one of the types EC2 reports for
/// the base image's architecture — asked for by the filter EC2 publishes that fact under
/// (`ec2:DescribeInstanceTypes`' `processor-info.supported-architecture`) rather than chosen
/// from a list kept here.
async fn offered_instance_type(
    client: &::aws_sdk_ec2::Client,
    architecture: &str,
) -> Option<String> {
    let described = client
        .describe_instance_types()
        .filters(
            ::aws_sdk_ec2::types::Filter::builder()
                .name(SUPPORTED_ARCHITECTURE_FILTER)
                .values(architecture)
                .build(),
        )
        .send()
        .await;
    let offered = match described {
        Ok(answer) => answer.instance_types,
        Err(error) => {
            ::tracing::warn!(
                architecture = ?architecture,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the instance types of an architecture could not be read from the emulator's EC2"
            );
            return None;
        }
    };
    offered
        .unwrap_or_default()
        .first()
        .and_then(|info| info.instance_type())
        .map(|instance_type| instance_type.as_str().to_string())
}

/// The `ec2:DescribeInstanceTypes` filter that reports which architectures a type runs.
const SUPPORTED_ARCHITECTURE_FILTER: &str = "processor-info.supported-architecture";

/// Make the AMI of the build instance `instance_id` once Amazon EC2's clock has made that
/// instance imageable, and record it on the build version — in a task of its own, for the reason
/// the module docs give.
fn image_the_build_instance_when_it_is_running(
    callback: &EmbeddedEmulator,
    state: ::engine::ServiceState<ComAmazonawsImagebuilderImagebuilderState>,
    planned: PlannedImageBuild,
    instance_id: String,
) {
    let callback = callback.clone();
    // DETACHED on purpose: the work outlives the call that queued the build, exactly as the
    // build it belongs to does. Nothing of it is unbounded — one slot held for all of it, one
    // bounded wait per resource it waits for, one AMI, and one instance given back.
    ::tokio::spawn(async move {
        // One slot per build, taken before any of this build's EC2 work and held until the last
        // of it — so the cap bounds the WHOLE of what this task does, not just the imaging. A
        // build that finds every slot taken WAITS for one: its work is queued behind the builds
        // in flight, never dropped, so no build silently loses the AMI it produced.
        let Ok(_slot) = IMAGING_SLOTS.acquire().await else {
            return;
        };
        let Some(client) = super::ec2_client_for(&callback, &planned.region) else {
            return;
        };
        if let Some(produced) = imaged_build_instance(&client, &planned, &instance_id).await {
            // "The list contains one entry per AMI, including copies that distribution created
            // in each target Amazon Web Services Region": the AMI the build made of its
            // instance, and then the copy each other target Region of its distribution
            // configuration gets — which exist only once that AMI does.
            let distributed =
                super::distributed_output_amis(&callback, &planned, &produced).await;
            let mut amis = vec![produced];
            amis.extend(distributed);
            state
                .lock()
                .record_output_amis(&planned.build_version_arn, amis);
        }
        // The instance is the one the build is RUN on, so it is given back when that build
        // ends, and only when the configuration it ran under asks for it. What is left to do
        // for it is this store's own clock and one call per build instance
        // ([`give_back_the_build_instance`]), bounded by its own deadline and by the slot this
        // task still holds.
        give_back_the_build_instance(&client, &state, &planned, &instance_id).await;
    });
}

/// How a build ENDED, which is what decides whether the instance it ran on is given back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BuildEnd {
    /// It reached one of the end states a build that did not fail ends in — the available
    /// status of a build that produced its image, and the cancelled status of one something
    /// stopped — which is the ending `terminateInstanceOnCompletion` states the answer for
    /// ("when image creation ends without a failure").
    WithoutFailure,
    /// Its work could not be done, which is the ending `terminateInstanceOnFailure` states the
    /// answer for.
    WithFailure,
    /// It had not ended by the time this task stopped waiting for it, so nothing is established
    /// about how it ends and the instance is left exactly as it stands.
    Outstanding,
}

/// Give the build instance `instance_id` back once the build it runs has ENDED, if the
/// configuration that build ran under asks for that.
///
/// "Image Builder terminates build and test instances when image creation ends" — the instance
/// is the environment the image is "built and tested" in, so it exists for as long as that image
/// creation does and is terminated at its END, not when one stage of it is behind the build. The
/// two members that state it are read per ENDING: a build that did not fail answers to
/// `terminateInstanceOnCompletion`, one whose work could not be done to
/// `terminateInstanceOnFailure`, whose own documentation says what retaining it is for — "When
/// `false`, Image Builder retains the instance so that you can debug it."
async fn give_back_the_build_instance(
    client: &::aws_sdk_ec2::Client,
    state: &::engine::ServiceState<ComAmazonawsImagebuilderImagebuilderState>,
    planned: &PlannedImageBuild,
    instance_id: &str,
) {
    let ended = awaited_build_end(state, &planned.build_version_arn).await;
    let terminates = match ended {
        BuildEnd::WithoutFailure => planned
            .terminate_instance_on_completion
            .unwrap_or(DEFAULT_TERMINATE_INSTANCE_ON_COMPLETION),
        BuildEnd::WithFailure => planned.terminate_instance_on_failure,
        BuildEnd::Outstanding => false,
    };
    if !terminates {
        ::tracing::debug!(
            instance = %instance_id,
            ended = ?ended,
            "the build instance of an image build is kept, as the infrastructure configuration \
             it ran under asks"
        );
        return;
    }
    if let Err(error) = client
        .terminate_instances()
        .instance_ids(instance_id)
        .send()
        .await
    {
        ::tracing::warn!(
            instance = %instance_id,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the build instance of an image build could not be terminated with the \
             emulator's EC2"
        );
    }
}

/// How the build `build_version_arn` names ended, waited for until it HAS ended.
///
/// The status a build reports is its own clock's ([`super::ImageBuildVersionRecord::status_at`])
/// and nothing materialises it, so the instant it ends is looked for rather than slept to: this
/// store is read until the build reports one of the end states a build ends in
/// ([`super::TERMINAL_IMAGE_STATUSES`]), which is also the instant a build something CANCELLED
/// ends on. A build version this store no longer holds has no build left to run, so the instance
/// it ran on is nothing's to keep.
async fn awaited_build_end(
    state: &::engine::ServiceState<ComAmazonawsImagebuilderImagebuilderState>,
    build_version_arn: &str,
) -> BuildEnd {
    let deadline = Instant::now() + BUILD_END_DEADLINE;
    loop {
        let status = {
            let store = state.lock();
            store.images.get(build_version_arn).map(|record| {
                record
                    .status_at(::std::time::SystemTime::now())
                    .to_string()
            })
        };
        match status.as_deref() {
            None => return BuildEnd::WithoutFailure,
            Some(super::IMAGE_STATUS_FAILED) => return BuildEnd::WithFailure,
            Some(reported)
                if super::TERMINAL_IMAGE_STATUSES.contains(&reported) =>
            {
                return BuildEnd::WithoutFailure
            }
            Some(_) => {}
        }
        if Instant::now() >= deadline {
            ::tracing::warn!(
                build_version = %build_version_arn,
                "an image build had not ended within {BUILD_END_DEADLINE:?}, so its build \
                 instance is left as it stands"
            );
            return BuildEnd::Outstanding;
        }
        ::tokio::time::sleep(BUILD_END_POLL_INTERVAL).await;
    }
}

/// The AMI Amazon EC2 made of the build instance `instance_id`, as this service holds an AMI an
/// image reports, or `None` when EC2 made none.
///
/// The instance has to be imageable first — "either running or stopped" — which is EC2's own
/// clock's doing, so the state is POLLED for rather than waited out by a span of this service's
/// own. The AMI is then read back until it has finished registering, so what is recorded is the
/// image EC2 holds rather than the half-registered one the create answered.
async fn imaged_build_instance(
    client: &::aws_sdk_ec2::Client,
    planned: &PlannedImageBuild,
    instance_id: &str,
) -> Option<OutputAmiRecord> {
    if !build_instance_is_imageable(client, instance_id).await {
        ::tracing::warn!(
            instance = %instance_id,
            "the build instance of an image build never reached a state it could be imaged in, \
             so the build produced no AMI"
        );
        return None;
    }
    let tags = output_ami_tags(&planned.build_version_arn, &planned.ami_tags);
    let created = client
        .create_image()
        .instance_id(instance_id)
        .name(&planned.ami_name)
        .set_description(planned.ami_description.clone())
        .tag_specifications(
            ::aws_sdk_ec2::types::TagSpecification::builder()
                .resource_type(::aws_sdk_ec2::types::ResourceType::Image)
                .set_tags(Some(tags))
                .build(),
        )
        .send()
        .await;
    let image_id = match created {
        Ok(answer) => answer.image_id,
        Err(error) => {
            ::tracing::warn!(
                instance = %instance_id,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the output AMI of an image build could not be created from its build instance \
                 with the emulator's EC2"
            );
            return None;
        }
    }?;
    registered_output_ami(client, &planned.region, &image_id).await
}

/// Whether the build instance `instance_id` has reached a state `ec2:CreateImage` images an
/// instance in — "either running or stopped" — before the deadline.
async fn build_instance_is_imageable(client: &::aws_sdk_ec2::Client, instance_id: &str) -> bool {
    let deadline = Instant::now() + EC2_READINESS_DEADLINE;
    loop {
        let described = client
            .describe_instances()
            .instance_ids(instance_id)
            .send()
            .await;
        match described {
            Ok(answer) => {
                let state = answer
                    .reservations()
                    .iter()
                    .flat_map(::aws_sdk_ec2::types::Reservation::instances)
                    .find(|instance| instance.instance_id() == Some(instance_id))
                    .and_then(|instance| instance.state())
                    .and_then(|state| state.name())
                    .cloned();
                match state {
                    Some(
                        ::aws_sdk_ec2::types::InstanceStateName::Running
                        | ::aws_sdk_ec2::types::InstanceStateName::Stopped,
                    ) => return true,
                    // An instance that is on its way down, or gone, will never be imageable: no
                    // further looking can change that answer.
                    Some(
                        ::aws_sdk_ec2::types::InstanceStateName::ShuttingDown
                        | ::aws_sdk_ec2::types::InstanceStateName::Terminated,
                    )
                    | None => return false,
                    _ => {}
                }
            }
            Err(error) => {
                ::tracing::warn!(
                    instance = %instance_id,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the build instance of an image build could not be described by the \
                     emulator's EC2"
                );
                return false;
            }
        }
        if Instant::now() >= deadline {
            return false;
        }
        ::tokio::time::sleep(EC2_READINESS_POLL_INTERVAL).await;
    }
}

/// What Amazon EC2 answers about the AMI `image_id` once it has finished registering, as this
/// service holds an AMI an image reports.
///
/// "`pending` - The AMI is being created" (`ec2:Image`'s `State`): an image still being
/// assembled is one EC2's clock has not finished with, so the read is repeated until it reports
/// the state the image settles in — and what is recorded is EC2's last answer either way, never
/// a state invented here.
///
/// The one reader of a freshly made AMI of this crate: the image a build makes of its build
/// instance is read back through it, and so is each copy a distribution configuration's targets
/// get ([`super::distributed_output_amis`]).
pub async fn registered_output_ami(
    client: &::aws_sdk_ec2::Client,
    region: &str,
    image_id: &str,
) -> Option<OutputAmiRecord> {
    registered_output_ami_by(client, region, image_id, readiness_deadline()).await
}

/// The instant a wait for a state Amazon EC2's own clock owes a resource gives up at.
///
/// One deadline covers resources that were ASKED FOR together, which is what bounds the work a
/// build leaves behind by the wait itself rather than by how many resources it waited for
/// ([`super::distributed_output_amis`]).
#[must_use]
pub fn readiness_deadline() -> Instant {
    Instant::now() + EC2_READINESS_DEADLINE
}

/// [`registered_output_ami`], giving up at `deadline` rather than one of its own.
pub async fn registered_output_ami_by(
    client: &::aws_sdk_ec2::Client,
    region: &str,
    image_id: &str,
    deadline: Instant,
) -> Option<OutputAmiRecord> {
    let mut reported = None;
    loop {
        let described = client.describe_images().image_ids(image_id).send().await;
        match described {
            Ok(answer) => {
                reported = answer
                    .images()
                    .first()
                    .and_then(|image| super::answered_output_ami(region, image));
                if reported
                    .as_ref()
                    .is_some_and(|ami| ami.status != IMAGE_STATUS_PENDING)
                {
                    return reported;
                }
            }
            Err(error) => {
                ::tracing::warn!(
                    image_id = ?image_id,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the output AMI of an image build could not be read back from the \
                     emulator's EC2"
                );
                return reported;
            }
        }
        if Instant::now() >= deadline {
            return reported;
        }
        ::tokio::time::sleep(EC2_READINESS_POLL_INTERVAL).await;
    }
}

/// The tags EC2 is asked to put on an AMI this service creates for the build version `arn`: the
/// ones `configured` asked for, and the two tags the service marks what it creates with.
///
/// Merged BY KEY, the service's own value winning: those two keys are among the ones a caller
/// may not write itself ("Tag keys can't begin with `aws:` or match one of the following
/// reserved keys: CreatedBy, Ec2ImageBuilderArn, Name, or Tags"), so a configuration naming one
/// of them cannot hand EC2 the same key twice.
///
/// The one reader of that question for an AMI: the image a build makes of its build instance
/// carries these tags, and so does the copy each target Region of the build's distribution
/// configuration gets ([`super::distributed_output_amis`]).
#[must_use]
pub fn output_ami_tags(
    arn: &str,
    configured: &BTreeMap<String, String>,
) -> Vec<::aws_sdk_ec2::types::Tag> {
    let mut applied = configured.clone();
    applied.insert(EC2_IMAGE_BUILDER_ARN_TAG.to_string(), arn.to_string());
    applied.insert(CREATED_BY_TAG.to_string(), CREATED_BY_VALUE.to_string());
    applied
        .iter()
        .map(|(key, value)| {
            ::aws_sdk_ec2::types::Tag::builder()
                .key(key)
                .value(value)
                .build()
        })
        .collect()
}

/// The two tags Image Builder applies to the resources it creates for the build version `arn`:
/// the build that created the resource, and the service that created it.
fn service_applied_tags(arn: &str) -> Vec<::aws_sdk_ec2::types::Tag> {
    vec![
        ::aws_sdk_ec2::types::Tag::builder()
            .key(EC2_IMAGE_BUILDER_ARN_TAG)
            .value(arn)
            .build(),
        ::aws_sdk_ec2::types::Tag::builder()
            .key(CREATED_BY_TAG)
            .value(CREATED_BY_VALUE)
            .build(),
    ]
}

/// The recipe's `blockDeviceMappings` as the launch of the build instance carries them.
///
/// Each entry is handed over as the recipe wrote it: the device it names, the Amazon EBS volume
/// it describes, the virtual device of an instance store entry and the suppression of a device
/// the base image describes. What those values MEAN for the AMI made of the instance is EC2's
/// own reading of them, and completing a mapping is EC2's own work, so nothing is defaulted
/// here.
fn launch_block_device_mappings(
    mappings: &[InstanceBlockDeviceMapping],
) -> Vec<::aws_sdk_ec2::types::BlockDeviceMapping> {
    mappings
        .iter()
        .map(|mapping| {
            ::aws_sdk_ec2::types::BlockDeviceMapping::builder()
                .set_device_name(mapping.device_name.clone())
                .set_virtual_name(mapping.virtual_name.clone())
                .set_no_device(mapping.no_device.clone())
                .set_ebs(mapping.ebs.as_ref().map(|ebs| {
                    ::aws_sdk_ec2::types::EbsBlockDevice::builder()
                        .set_delete_on_termination(ebs.delete_on_termination)
                        .set_iops(ebs.iops)
                        .set_snapshot_id(ebs.snapshot_id.clone())
                        .set_volume_size(ebs.volume_size)
                        .set_volume_type(
                            ebs.volume_type
                                .as_deref()
                                .map(::aws_sdk_ec2::types::VolumeType::from),
                        )
                        .set_kms_key_id(ebs.kms_key_id.clone())
                        .set_throughput(ebs.throughput)
                        .set_encrypted(ebs.encrypted)
                        .build()
                }))
                .build()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! What the launch of a build instance is composed of, asserted without an EC2 to launch it
    //! against. The wire behaviour — that a build images an instance EC2 holds and that the AMI
    //! it produces describes that instance — is asserted through the router in
    //! `tests/all/output_ami_describes_its_build.rs`.

    use super::*;
    use crate::ops::types::EbsInstanceBlockDeviceSpecification;

    /// RULE: Image Builder marks every resource it creates for a build with the build that
    /// created it and with itself, under the keys it reserves for its own use.
    #[test]
    fn the_service_applied_tags_name_the_build_and_the_service() {
        let arn = "arn:aws:imagebuilder:us-west-2:000000000000:image/my-image/1.0.0/1";
        let applied: BTreeMap<String, String> = service_applied_tags(arn)
            .iter()
            .filter_map(|tag| {
                Some((tag.key()?.to_string(), tag.value()?.to_string()))
            })
            .collect();
        assert_eq!(
            applied.get(EC2_IMAGE_BUILDER_ARN_TAG).map(String::as_str),
            Some(arn),
            "case \"the build tag\": got {applied:?}"
        );
        assert_eq!(
            applied.get(CREATED_BY_TAG).map(String::as_str),
            Some(CREATED_BY_VALUE),
            "case \"the service tag\": got {applied:?}"
        );
    }

    /// RULE: the tags an output AMI is created with are the ones its configuration asked for
    /// together with the service's own two, merged by key with the service's value winning —
    /// those keys being ones a caller may not write itself, so EC2 is never handed one twice.
    #[test]
    fn an_output_amis_tags_merge_the_configured_ones_with_the_services_own() {
        let arn = "arn:aws:imagebuilder:us-west-2:000000000000:image/my-image/1.0.0/1";
        /// One case: its name, the tags the configuration asked for, and what the AMI carries
        /// for each key.
        type Row<'row> = (
            &'row str,
            &'row [(&'row str, &'row str)],
            &'row [(&'row str, &'row str)],
        );
        let rows: &[Row<'_>] = &[
            (
                "a configuration that asks for none",
                &[],
                &[
                    (EC2_IMAGE_BUILDER_ARN_TAG, arn),
                    (CREATED_BY_TAG, CREATED_BY_VALUE),
                ],
            ),
            (
                "a configuration that asks for its own",
                &[("Channel", "golden"), ("DistributionRegion", "us-east-2")],
                &[
                    ("Channel", "golden"),
                    ("DistributionRegion", "us-east-2"),
                    (EC2_IMAGE_BUILDER_ARN_TAG, arn),
                    (CREATED_BY_TAG, CREATED_BY_VALUE),
                ],
            ),
            (
                "a configuration that names one of the reserved keys",
                &[(CREATED_BY_TAG, "someone else")],
                &[
                    (EC2_IMAGE_BUILDER_ARN_TAG, arn),
                    (CREATED_BY_TAG, CREATED_BY_VALUE),
                ],
            ),
        ];
        for (case, configured, expected) in rows {
            let asked: BTreeMap<String, String> = configured
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            let applied = output_ami_tags(arn, &asked);
            let keys: Vec<&str> = applied.iter().filter_map(|tag| tag.key()).collect();
            assert_eq!(
                keys.len(),
                expected.len(),
                "case {case:?}: expected one tag per key, got {applied:?}"
            );
            let carried: BTreeMap<String, String> = applied
                .iter()
                .filter_map(|tag| Some((tag.key()?.to_string(), tag.value()?.to_string())))
                .collect();
            for (key, value) in *expected {
                assert_eq!(
                    carried.get(*key).map(String::as_str),
                    Some(*value),
                    "case {case:?}: expected the tag {key} to carry {value:?}, got {carried:?}"
                );
            }
        }
    }

    /// RULE: a recipe's block device mappings reach the launch of the build instance as the
    /// recipe wrote them — every member carried over, and nothing defaulted here.
    #[test]
    fn a_recipes_mappings_reach_the_launch_as_the_recipe_wrote_them() {
        let mappings = vec![
            InstanceBlockDeviceMapping {
                device_name: Some("/dev/xvda".to_string()),
                ebs: Some(EbsInstanceBlockDeviceSpecification {
                    volume_size: Some(30),
                    volume_type: Some("gp3".to_string()),
                    throughput: Some(200),
                    iops: Some(4_000),
                    delete_on_termination: Some(true),
                    ..EbsInstanceBlockDeviceSpecification::default()
                }),
                virtual_name: None,
                no_device: None,
            },
            InstanceBlockDeviceMapping {
                device_name: Some("/dev/sdb".to_string()),
                ebs: None,
                virtual_name: Some("ephemeral0".to_string()),
                no_device: None,
            },
        ];
        let launched = launch_block_device_mappings(&mappings);
        assert_eq!(
            launched.len(),
            mappings.len(),
            "case \"every mapping reaches the launch\": got {launched:?}"
        );
        let root = &launched[0];
        assert_eq!(
            root.device_name(),
            Some("/dev/xvda"),
            "case \"the device the recipe named\": got {root:?}"
        );
        let ebs = root
            .ebs()
            .expect("the Amazon EBS half of the root mapping");
        assert_eq!(
            (
                ebs.volume_size(),
                ebs.volume_type().map(|volume| volume.as_str()),
                ebs.throughput(),
                ebs.iops(),
                ebs.delete_on_termination(),
            ),
            (Some(30), Some("gp3"), Some(200), Some(4_000), Some(true)),
            "case \"the volume the recipe described\": got {ebs:?}"
        );
        assert_eq!(
            launched[1].virtual_name(),
            Some("ephemeral0"),
            "case \"an instance store entry\": got {:?}",
            launched[1]
        );
        assert!(
            launch_block_device_mappings(&[]).is_empty(),
            "case \"a recipe that describes no device\": expected no mappings"
        );
    }
}
