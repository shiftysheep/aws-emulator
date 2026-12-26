// SPDX-License-Identifier: CC0-1.0

//! Whether the resource an event destination publishes to EXISTS, asked of the service that
//! OWNS it — the pre-flight every operation that STORES an event destination runs before it
//! persists anything.
//!
//! An event destination names "the Amazon Web Services service to which Amazon SES publishes
//! the email sending events associated with a configuration set"
//! (`CreateConfigurationSetEventDestination`), so the destination's target is another
//! service's resource and that service is the ONE answer to "is it there". A destination
//! whose target does not exist could never carry one event, so it is refused when it is
//! written rather than being accepted and then publishing every matching event into nothing —
//! and the refusal is the one the addressed member carries: `InvalidSNSDestination` for the
//! topic an `SNSDestination` names, `InvalidFirehoseDestination` for the stream a
//! `KinesisFirehoseDestination` names.
//!
//! A destination Amazon SES reaches UNDER A ROLE is read in the order Amazon SES reaches it
//! in: `KinesisFirehoseDestination$IAMRoleARN` is "the ARN of the IAM role under which Amazon
//! SES publishes email sending events to the Amazon Kinesis Firehose stream", so the role is
//! taken on FIRST, only then does the stream resolve, and only then is the role's own access to
//! that stream read. A role this service cannot act as therefore refuses the destination
//! whatever the stream turns out to be, and the three faults are never confused for one
//! another.
//!
//! The assume Amazon SES would make is an assume FOR ONE RESOURCE — the configuration set the
//! destination is being written to, whose events the role would be assumed to publish — so it
//! carries the confused-deputy keys of that work ([`SOURCE_ARN_CONDITION_KEY`] naming that set
//! and [`SOURCE_ACCOUNT_CONDITION_KEY`] naming the account it belongs to) and a trust
//! statement's `Condition` is part of its grant: a role whose trust is narrowed to one
//! configuration set is a role this service cannot assume for another, and naming it on that
//! other set is refused.
//!
//! Acting AS the role is not the whole of reaching the stream either: the publish Amazon SES
//! then makes is authorized against that role's own permissions rather than against the
//! caller's, so a role whose policies allow it no record on the named stream could never carry
//! one event there, and the destination is refused when it is written.
//!
//! The question is put the way the framework documents a handler reaching another emulated
//! service ([`smithy_server_runtime::OperationContext::callback`]), exactly as the receipt
//! rule's destination pre-flight beside this one does ([`super::receipt_destinations`]): the
//! AWS SDK over the emulator's own in-process transport, so nothing here opens a socket or
//! leaves the host. The call made is a READ, so a refused write leaves the target exactly as
//! the caller left it.
//!
//! A refusal is GROUNDED in what the owning service stated: only that service's own "no such
//! resource" is evidence the target is missing. An answer that is not that service stating
//! the target's facts — an emulator with no Amazon SNS mounted beside this one, a transport
//! that carried nothing, any failure to ask — establishes nothing, so it refuses nothing.
//!
//! Nothing is cached: a topic created a moment ago resolves at once, and one that was deleted
//! stops resolving at once.
//!
//! This reads only what [`super::check_event_destination`] has already held to the published
//! form of the member that names it, so a value reaching here is an ARN of this account, this
//! partition and the Region the request is signed for.

/// How Amazon SES words the refusal of an `SNSDestination` whose topic Amazon SNS holds
/// nothing under: the topic is named, in angle brackets, as not found.
///
/// Everything but the ARN is FIXED text, and the one variable part is the
/// `SNSDestination.TopicARN` the request carried. The caller answers it with the modelled
/// `InvalidSNSDestinationException`, whose Query API code is `InvalidSNSDestination` and
/// whose status is 400.
#[must_use]
pub fn sns_topic_not_found_message(topic_arn: &str) -> String {
    format!("SNS topic <{topic_arn}> not found.")
}

/// How Amazon SES words the refusal of a `KinesisFirehoseDestination` whose role it cannot
/// act as: the role is named, in angle brackets, as one that could not be assumed.
///
/// Everything but the ARN is FIXED text, and the one variable part is the
/// `KinesisFirehoseDestination.IAMRoleARN` the request carried. The caller answers it with the
/// modelled `InvalidFirehoseDestinationException`, whose Query API code is
/// `InvalidFirehoseDestination` and whose status is 400.
#[must_use]
pub fn unassumable_role_message(role_arn: &str) -> String {
    format!("Could not assume IAM role <{role_arn}>.")
}

/// How Amazon SES words the refusal of a `KinesisFirehoseDestination` whose delivery stream
/// Amazon Data Firehose holds nothing under: the stream is named, in angle brackets, as not
/// found.
///
/// Fixed text around the one variable part, the `KinesisFirehoseDestination.DeliveryStreamARN`
/// the request carried, and reported with the same modelled error
/// [`unassumable_role_message`] is.
#[must_use]
pub fn delivery_stream_not_found_message(delivery_stream_arn: &str) -> String {
    format!("Kinesis Firehose Stream <{delivery_stream_arn}> not found.")
}

/// How Amazon SES words the refusal of a `KinesisFirehoseDestination` whose stream the role it
/// publishes under cannot reach: the stream and the role are named, in angle brackets, as a
/// stream that could not be accessed using that role.
///
/// Fixed text around two variable parts — the `KinesisFirehoseDestination.DeliveryStreamARN` and
/// the `KinesisFirehoseDestination.IAMRoleARN` the request carried — and reported with the same
/// modelled error [`unassumable_role_message`] is. The sentence ends with the role, carrying no
/// terminal period.
#[must_use]
pub fn inaccessible_delivery_stream_message(delivery_stream_arn: &str, role_arn: &str) -> String {
    format!(
        "Could not access Kinesis Firehose Stream <{delivery_stream_arn}> using IAM role \
         <{role_arn}>"
    )
}

/// The condition key naming the RESOURCE a cross-service assume is made for, which for a
/// destination written to a configuration set is that configuration set.
pub const SOURCE_ARN_CONDITION_KEY: &str = "aws:SourceArn";

/// The condition key naming the ACCOUNT that resource belongs to.
pub const SOURCE_ACCOUNT_CONDITION_KEY: &str = "aws:SourceAccount";

/// The IAM actions the publish Amazon SES makes to an event destination's stream performs on
/// that stream: a record put on it one at a time ([`super::sending_events`]) or in a batch. A
/// role allowed either of them on the stream can carry the configuration set's events there.
const PUT_RECORD_ACTIONS: &[&str] = &["firehose:PutRecord", "firehose:PutRecordBatch"];

/// `arn:<partition>:ses:<region>:<account>:configuration-set/<name>` — the ARN of the
/// configuration set a destination is written to, which is the resource Amazon SES assumes the
/// destination's role FOR.
///
/// Built through the account contract's own ARN builder, under the namespace and the
/// `configuration-set/<name>` resource form every surface of Amazon SES addresses a
/// configuration set by, so the value a trust policy's condition is decided against is the one
/// a client would write into that condition.
#[must_use]
pub fn configuration_set_arn(region: &str, configuration_set_name: &str) -> String {
    ::engine::emulator_arn(
        crate::service::authorization::ACTION_PREFIX,
        region,
        &format!("configuration-set/{configuration_set_name}"),
    )
}

/// The condition keys the assume of an event destination's role FOR the configuration set
/// `configuration_set_arn` carries.
///
/// A key the set's own ARN does not state is left out rather than guessed at: a clause over a
/// key the assume carries no value for is a clause that cannot be shown to hold, which is the
/// fail-closed reading the shared evaluation takes of it.
#[must_use]
pub fn assume_context(configuration_set_arn: &str) -> Vec<(String, String)> {
    let mut context = vec![(
        SOURCE_ARN_CONDITION_KEY.to_string(),
        configuration_set_arn.to_string(),
    )];
    if let Some(account) = ::service_common::arn::parse(configuration_set_arn)
        .map(|arn| arn.account)
        .filter(|account| !account.is_empty())
    {
        context.push((
            SOURCE_ACCOUNT_CONDITION_KEY.to_string(),
            account.to_string(),
        ));
    }
    context
}

/// The resource type a delivery stream ARN names the stream under
/// (`arn:<partition>:firehose:<region>:<account>:deliverystream/<name>`), which the stream's
/// own name — the name Amazon Data Firehose's API addresses it by — is read out of.
///
/// Shared with the publication that PUTS an event on that stream ([`super::sending_events`]), so
/// the pre-flight and the publish address one stream.
pub(crate) const DELIVERY_STREAM_RESOURCE_TYPE: &str = "deliverystream";

/// Why the event destination `destination` names a target Amazon SES could not publish to,
/// and `None` when every target it names is there — or when nothing establishes otherwise.
///
/// `region` is the Region the REQUEST is signed for, which is the Region the destination and
/// its target belong to: no text of a request chooses which endpoint is asked.
/// `configuration_set_name` is the set the destination is being written to, which is the
/// resource the destination's role would be assumed FOR.
///
/// Two destination kinds name a target this emulator can ask the owner of: the topic an
/// `SNSDestination` names, which Amazon SNS states whether it holds ([`sns_topic_is_absent`]),
/// and the role plus delivery stream a `KinesisFirehoseDestination` names, read in the order
/// Amazon SES reaches them in ([`unpublishable_firehose_destination`]). A
/// `CloudWatchDestination` names no resource of another service, so there is nothing to
/// resolve for it.
pub async fn unreachable_event_destination(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    configuration_set_name: &str,
    destination: &crate::ops::types::EventDestination,
) -> Option<super::EventDestinationFault> {
    if let Some(fault) =
        unpublishable_firehose_destination(ctx, region, configuration_set_name, destination).await
    {
        return Some(fault);
    }
    let topic_arn = destination.sns_destination.as_ref()?.topic_arn.trim();
    sns_topic_is_absent(ctx, region, topic_arn)
        .await
        .then(|| super::EventDestinationFault::Sns(sns_topic_not_found_message(topic_arn)))
}

/// Why the `KinesisFirehoseDestination` `destination` carries is one Amazon SES could not
/// publish to, and `None` when it is not — including a destination naming no Firehose stream
/// at all.
///
/// Amazon SES does not reach the stream as its owner: it ACTS AS the role the destination
/// names ("the ARN of the IAM role under which Amazon SES publishes email sending events to
/// the Amazon Kinesis Firehose stream"), and only a call made under that role resolves the
/// stream or puts a record on it. So the questions are asked in that ORDER, and a destination
/// failing several of them earns the refusal of the earliest:
///
/// * the role has to be one this service can act as FOR THIS CONFIGURATION SET, which is IAM's
///   own answer about the trust policy the stored role carries for the assume Amazon SES would
///   make ([`::service_common::iam_role::held_role_assume_is_unauthorized`], asked with the
///   keys that assume carries, [`assume_context`]) — the one reading of a trust document in
///   this tree, so this crate neither keeps IAM records of its own nor re-derives what such a
///   document says. A role this emulator's IAM holds nothing under refuses nothing: an
///   event-publishing role is routinely provisioned out of band, so its absence is evidence
///   about this store rather than about the role the caller named;
/// * the stream has to BE there, which is Amazon Data Firehose's own answer
///   ([`::service_common::firehose_client::delivery_stream_is_absent`]);
/// * the role's own permissions have to let it put a record on that stream, which is IAM's
///   answer about the documents in force on the role
///   ([`stream_access_is_withheld`]): the publish is authorized against the role, not against
///   the caller, so a role allowed no record there could never carry one event.
///
/// Every other answer establishes nothing and so refuses nothing, exactly as for the topic
/// above.
async fn unpublishable_firehose_destination(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    configuration_set_name: &str,
    destination: &crate::ops::types::EventDestination,
) -> Option<super::EventDestinationFault> {
    let firehose = destination.kinesis_firehose_destination.as_ref()?;
    let role_arn = firehose.iam_role_arn.trim();
    if ::service_common::iam_role::held_role_assume_is_unauthorized(
        ctx,
        region,
        role_arn,
        super::receipt_destinations::SES_SERVICE_PRINCIPAL,
        &assume_context(&configuration_set_arn(region, configuration_set_name)),
    )
    .await
    {
        return Some(super::EventDestinationFault::Firehose(
            unassumable_role_message(role_arn),
        ));
    }
    let stream_arn = firehose.delivery_stream_arn.trim();
    // The stream NAME out of the ARN, which is what Amazon Data Firehose's own reader
    // addresses a stream by. A value naming no stream is refused on its form by
    // [`super::check_event_destination`] before this runs, so nothing here is refused for a
    // question that could not be put.
    let stream_name = ::service_common::arn::resource_id_of_type(
        stream_arn,
        DELIVERY_STREAM_RESOURCE_TYPE,
    )
    .filter(|name| !name.is_empty())?;
    if ::service_common::firehose_client::delivery_stream_is_absent(ctx, region, stream_name).await
    {
        return Some(super::EventDestinationFault::Firehose(
            delivery_stream_not_found_message(stream_arn),
        ));
    }
    stream_access_is_withheld(ctx, region, role_arn, stream_arn)
        .await
        .then(|| {
            super::EventDestinationFault::Firehose(inaccessible_delivery_stream_message(
                stream_arn, role_arn,
            ))
        })
}

/// Whether IAM ANSWERED that the permissions in force on the role `role_arn` let it put NO
/// record on the stream `stream_arn`.
///
/// The publish an event destination owes is made UNDER that role, so it is authorized against
/// the role's own documents ([`::service_common::iam_role::role_withholds_action`], this tree's
/// one reading of what a role may do): the documents in force are collected and decided by the
/// service that holds them, and this crate re-derives none of it. A grant of ANY of
/// [`PUT_RECORD_ACTIONS`] on the stream is access, because either call puts the configuration
/// set's events there.
///
/// `false` — refuse nothing — for every answer that is not IAM withholding all of them, exactly
/// as the role's assume is read above: a value that names no role of this account, a role this
/// account's IAM holds nothing under, an answer this emulator could not read, and an emulator
/// with no IAM mounted to ask.
async fn stream_access_is_withheld(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    stream_arn: &str,
) -> bool {
    for action in PUT_RECORD_ACTIONS {
        if !::service_common::iam_role::role_withholds_action(
            ctx, region, role_arn, action, stream_arn,
        )
        .await
        {
            return false;
        }
    }
    true
}

/// Whether Amazon SNS ANSWERED that it holds no topic under the ARN `topic_arn`.
///
/// `false` for a topic it holds AND for a question it could not be asked, which is what makes
/// a refusal grounded in this answer one the owner of topics really gave. The answer is read
/// through the ONE reading of it this service makes
/// ([`super::receipt_destinations::topic_answer`]), so the two pre-flights cannot drift apart
/// on which Amazon SNS answers mean "no such topic".
async fn sns_topic_is_absent(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    topic_arn: &str,
) -> bool {
    matches!(
        super::receipt_destinations::topic_answer(
            ctx,
            region,
            topic_arn,
            "the event destination's Amazon SNS topic",
        )
        .await,
        super::receipt_destinations::TopicAnswer::NoSuchTopic
    )
}
