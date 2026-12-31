// SPDX-License-Identifier: CC0-1.0

//! Metric attributions: what one is, where its reports are written, and what a submission
//! naming an output configuration this service cannot write through is refused with.
//!
//! "A metric attribution creates reports on the data that you import into Amazon Personalize.
//! Depending on how you import the data, you can view reports in Amazon CloudWatch or Amazon
//! S3" (`smithy_query(query="doc", shape="MetricAttribution")`), and the role it writes those
//! reports under is the one its output configuration names: "the IAM service role that has
//! permissions to add data to your output Amazon S3 bucket and add metrics to Amazon
//! CloudWatch" (`smithy_query(query="doc", shape="MetricAttributionOutput",
//! member="roleArn")`).
//!
//! # The rule
//!
//! An output configuration is RESOLVED while the create is served, against the services that
//! own what it names, and a configuration those services answer cannot be written through is
//! refused with the operation's modelled `InvalidInputException` before anything is persisted
//! — a metric attribution whose reports could never be delivered is rejected at the call that
//! configures it rather than at the first report that is due.
//!
//! Three questions settle it, each asked of the service that holds the answer:
//!
//! * the role has to be one Amazon Personalize can act AS, which is its trust policy's to say
//!   ([`::service_common::iam_role::held_role_is_unassumable`]);
//! * a destination naming a KMS key has to name one KMS resolves
//!   ([`::service_common::kms_key::key_is_absent`]);
//! * the destination has to be a place the reports can be STORED: a bucket the object store
//!   holds, whose objects the permissions in force admit Amazon S3's write of — the role's own
//!   identity-based policies and the bucket's own policy weighed together the way IAM weighs
//!   them within one account, where an explicit `Deny` from either refuses and an `Allow` from
//!   either grants ([`::service_common::s3_object_authorization`]). A write neither document
//!   allows is withheld: the bucket is one the object store answered it HOLDS, so its policy was
//!   read rather than guessed, and a bucket that admits Amazon Personalize nothing admits
//!   nothing however little IAM says about the role.
//!
//! Only what the owning service ANSWERED refuses a submission: an emulator with no IAM, no
//! object store or no KMS mounted to ask, a role this account's IAM holds nothing under and
//! any failure of a hop establish NOTHING, so the create is served and the configuration is
//! stored as it stands. That is the rule every cross-service pre-condition of this tree
//! follows, and it is why a service role provisioned out of band does not make this operation
//! unreachable. A bucket the object store answered it HOLDS is the one case where the policies
//! on it are asked about at all, so a bucket nothing was established about is not refused for
//! the policy it does not carry.
//!
//! Nothing here reaches the network: every question goes over the in-process hop every
//! emulated service reaches another through, so no socket is opened and no address a request
//! body names is contacted.
//!
//! Re-exported from [`crate::state`], so a handler names `crate::state::…` for these exactly
//! as it does for the records they are about.

use std::time::SystemTime;

use crate::ops::types::{
    MetricAttribute, MetricAttribution, MetricAttributionOutput, MetricAttributionSummary,
};

/// The same bound this store keeps for every other resource kind
/// ([`crate::state::MAX_SCHEMAS`]): the EMULATOR's own ceiling, not an AWS account quota.
pub const MAX_METRIC_ATTRIBUTIONS: usize = 1_000;

/// The service principal a role has to trust for Amazon Personalize to act as it.
pub const SERVICE_PRINCIPAL: &str = "personalize.amazonaws.com";

/// Amazon S3's own write of one object: the call storing a report into the destination makes,
/// and so the action the destination's authorization is decided for — the permission
/// `MetricAttributionOutput$roleArn` names ("permissions to add data to your output Amazon S3
/// bucket").
pub const OUTPUT_WRITE_ACTION: &str = "s3:PutObject";

/// Amazon S3's own listing of a bucket: the second call storing a report in a destination makes,
/// and so the second action a destination's authorization is decided for — the permission the
/// documented bucket policy for Amazon Personalize grants beside the write.
pub const BUCKET_LIST_ACTION: &str = "s3:ListBucket";

/// The partition an Amazon S3 ARN of the destination carries when the configuration's role
/// ARN names none this emulator can read.
const DEFAULT_PARTITION: &str = "aws";

/// What Amazon Personalize answers for an output configuration whose reports it cannot write
/// into Amazon S3: the whole sentence is fixed text, naming neither the role, the bucket nor
/// which of the documents in force withheld the grant.
///
/// One sentence for every way the WRITE is withheld — a role whose permissions do not cover the
/// destination, a destination outside the grant the role does carry, and a bucket policy that
/// does not admit the service — because that is how the service words the class for the data it
/// writes into a caller's bucket under a caller's role (recorded for this operation and for
/// `CreateDatasetExportJob`, whose `jobOutput` is resolved against the same two documents).
pub const NO_S3_OUTPUT_ACCESS_MESSAGE: &str = "Insufficient privileges for writing data in S3. \
     Please ensure that the supplied role is configured correctly.";

/// What a configuration naming a role Amazon Personalize cannot act AS answers: a role it
/// cannot assume is one it can write no report under, so the sentence is the one the class of
/// "the reports cannot be written" is worded with, naming where those reports would have gone
/// — Amazon S3 for a configuration that names a destination there, and Amazon CloudWatch for
/// one that names none ("Depending on how you import the data, you can view reports in Amazon
/// CloudWatch or Amazon S3").
pub const NO_CLOUDWATCH_OUTPUT_ACCESS_MESSAGE: &str = "Insufficient privileges for writing data \
     in CloudWatch. Please ensure that the supplied role is configured correctly.";

/// The sentence an output configuration whose reports cannot be written is refused with: the
/// one that names where `output` sends them.
#[must_use]
pub fn no_output_access_message(output: &MetricAttributionOutput) -> &'static str {
    match output.s3_data_destination {
        Some(_) => NO_S3_OUTPUT_ACCESS_MESSAGE,
        None => NO_CLOUDWATCH_OUTPUT_ACCESS_MESSAGE,
    }
}

/// What a destination naming a KMS key this account and Region hold none of answers. The whole
/// sentence is fixed text, naming neither the key nor the bucket.
pub const KMS_KEY_NOT_FOUND_MESSAGE: &str = "The KMS key used in the S3 bucket can not be found";

/// What `CreateMetricAttribution` persists, and what `DescribeMetricAttribution` reconstructs
/// a [`MetricAttribution`] from.
///
/// `status` is NOT stored: like every other resource of this service it is a function of the
/// clock, derived from `active_at` on every read ([`crate::state::terminal_status`]).
#[derive(Debug, Clone)]
pub struct MetricAttributionRecord {
    pub name: String,
    pub metric_attribution_arn: String,
    pub dataset_group_arn: String,
    /// The metrics this attribution reports on, in the order the create listed them.
    pub metrics: Vec<MetricAttribute>,
    /// The destination and the role its reports are written under, exactly as the create
    /// supplied them.
    pub metrics_output_config: MetricAttributionOutput,
    pub creation_date_time: SystemTime,
    pub last_updated_date_time: SystemTime,
    /// The instant the clock owes this metric attribution its terminal status.
    pub active_at: SystemTime,
    /// Why the attribution's own work did not succeed, for the modelled `CREATE FAILED`
    /// status; `None` for one whose create carried its work out.
    pub failure_reason: Option<String>,
}

/// A metric attribution's ARN:
/// `arn:aws:personalize:<region>:<account>:metric-attribution/<name>`.
///
/// Derived from the name, as every other ARN this service mints is
/// ([`crate::state::schema_arn`]), so the value is reproducible rather than per-run and a
/// name in use collides on it.
pub fn metric_attribution_arn(region: &str, name: &str) -> String {
    ::emulator_server::emulator_arn(
        "personalize",
        region,
        &format!("metric-attribution/{name}"),
    )
}

/// The [`MetricAttribution`] a read of `record` reports, with the status the clock owes it.
pub fn metric_attribution_of(record: &MetricAttributionRecord) -> MetricAttribution {
    MetricAttribution {
        name: Some(record.name.clone()),
        metric_attribution_arn: Some(record.metric_attribution_arn.clone()),
        dataset_group_arn: Some(record.dataset_group_arn.clone()),
        metrics_output_config: Some(record.metrics_output_config.clone()),
        status: Some(
            crate::state::terminal_status(record.active_at, record.failure_reason.as_deref())
                .to_string(),
        ),
        creation_date_time: Some(crate::state::timestamp_of(record.creation_date_time)),
        last_updated_date_time: Some(crate::state::timestamp_of(record.last_updated_date_time)),
        failure_reason: record.failure_reason.clone(),
        // Whether the attribution's EVENTS are published to Amazon S3 — a different thing
        // from the REPORTS its `metricsOutputConfig` names a destination for. No member of
        // `CreateMetricAttribution` or `UpdateMetricAttribution` asks for that publishing
        // (`smithy_query(query="operation",
        // operation="CreateMetricAttribution,UpdateMetricAttribution")`), so no attribution
        // this service holds carries it and the switch reads at the default its declaration
        // gives it (`smithy-model/LOCAL-ADDITIONS.md`) — reported as the boolean it is on
        // every read rather than left out.
        publish_events_metric_to_s3: false,
    }
}

/// The metric attribution the dataset group `dataset_group_arn` already holds, or `None` when
/// it holds none.
///
/// A dataset group holds AT MOST ONE metric attribution, so this answers the one a create
/// naming that group would collide with: the store keys attributions by their own ARN, which
/// is minted from the attribution's NAME, so the group an attribution reports on is a property
/// of the record rather than of the key.
#[must_use]
pub fn attribution_of_dataset_group<'a>(
    store: &'a crate::state::ComAmazonawsPersonalizeAmazonpersonalizeState,
    dataset_group_arn: &str,
) -> Option<&'a MetricAttributionRecord> {
    store
        .metric_attributions
        .values()
        .find(|record| record.dataset_group_arn == dataset_group_arn)
}

/// What a `CreateMetricAttribution` naming a dataset group that already holds one answers: the
/// fixed text, with the dataset group the request named as its one variable part.
///
/// A dataset group's attribution is unique in the group rather than in the account, so the
/// sentence names the GROUP and not the attribution already there — which is how Amazon
/// Personalize words this class, and why it differs from the Arn-generic sentence a name
/// collision reads ([`crate::state::resource_already_exists_message`]).
#[must_use]
pub fn already_exists_for_dataset_group_message(dataset_group_arn: &str) -> String {
    format!("Metric Attribution already exists for dataset group: {dataset_group_arn}")
}

/// The [`MetricAttributionSummary`] a LISTING of `record` reports: the subset of
/// [`metric_attribution_of`]'s members the summary shape declares — "Provides a summary of the
/// properties of a metric attribution. For a complete listing, call the
/// `DescribeMetricAttribution`" (`smithy_query(query="shape",
/// shape="MetricAttributionSummary")`) — so a summary and a describe of one attribution never
/// disagree about its status or its timestamps.
pub fn metric_attribution_summary_of(
    record: &MetricAttributionRecord,
) -> MetricAttributionSummary {
    let described = metric_attribution_of(record);
    MetricAttributionSummary {
        name: described.name,
        metric_attribution_arn: described.metric_attribution_arn,
        status: described.status,
        creation_date_time: described.creation_date_time,
        last_updated_date_time: described.last_updated_date_time,
        failure_reason: described.failure_reason,
    }
}

// ---------------------------------------------------------------------------
// The metrics an attribution reports on
// ---------------------------------------------------------------------------

/// The functions a metric's expression may name: "Available functions are `SUM()` or
/// `SAMPLECOUNT()`" (`smithy_query(query="doc", shape="MetricAttribute",
/// member="expression")`).
pub const SUM_FUNCTION: &str = "SUM";
/// The second of the two functions (see [`SUM_FUNCTION`]).
pub const SAMPLECOUNT_FUNCTION: &str = "SAMPLECOUNT";

/// The dataset types a `SUM()` may name a column of: "For SUM() functions, provide the dataset
/// type (either Interactions or Items) and column to sum as a parameter. For example
/// SUM(Items.PRICE)" (the same member's documentation).
pub const SUMMABLE_DATASET_TYPES: &[&str] = &["Interactions", "Items"];

/// Why the expression `expression` is not one this service accepts, or `None` for one it does.
///
/// The rule, from `MetricAttribute$expression`'s own documentation: the expression is one of
/// the two available FUNCTIONS applied to the parameter that function takes — `SAMPLECOUNT()`
/// counts events and takes none, `SUM()` sums one COLUMN of one dataset type and takes
/// `<dataset type>.<column>`. A column Amazon Personalize fills from a record's own members
/// rather than from its metadata is not a column a report sums, so the names reserved for
/// those members are refused: the per-dataset-type fields a schema must declare
/// ([`crate::state::required_schema_fields`]) and the keys an event's `properties` map may not
/// use
/// ([`::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state::RESERVED_PROPERTY_KEYS`]),
/// read off the statements this workspace already holds of each rather than a second list
/// written here. A column is matched to a reserved name the way every column of this service
/// is matched to a field ([`crate::state::names_same_field`]: case and word separators
/// folded), so one spelling of a reserved name cannot be summable where another is not.
///
/// EMULATOR-AUTHORED wording: neither the model nor a recording carries Amazon Personalize's
/// own sentence for an expression it rejects, so each reason states the fault in the class the
/// model does declare for it (`InvalidInputException`, "provide a valid value for the field or
/// parameter") and names the value at fault. Replace it with the service's text once a
/// recording shows it.
pub fn metric_expression_refusal(expression: &str) -> Option<String> {
    let trimmed = expression.trim();
    let Some((function, argument)) = split_call(trimmed) else {
        return Some(format!(
            "The metric expression {trimmed} is not a function call; available functions are \
             {SUM_FUNCTION}() and {SAMPLECOUNT_FUNCTION}()."
        ));
    };
    let function = function.to_ascii_uppercase();
    if function == SAMPLECOUNT_FUNCTION {
        return (!argument.is_empty()).then(|| {
            format!("{SAMPLECOUNT_FUNCTION}() takes no parameter, so {trimmed} is not valid.")
        });
    }
    if function != SUM_FUNCTION {
        return Some(format!(
            "The metric expression {trimmed} names no available function; available functions \
             are {SUM_FUNCTION}() and {SAMPLECOUNT_FUNCTION}()."
        ));
    }
    let Some((dataset_type, column)) = argument.split_once('.') else {
        return Some(format!(
            "{SUM_FUNCTION}() takes the dataset type and the column to sum, so {trimmed} is \
             not valid."
        ));
    };
    let summable = crate::state::canonical_dataset_type(dataset_type)
        .filter(|canonical| SUMMABLE_DATASET_TYPES.contains(canonical));
    let Some(summable) = summable else {
        return Some(format!(
            "{dataset_type} is not a dataset type a metric expression sums; it must be one of \
             [{}].",
            SUMMABLE_DATASET_TYPES.join(", ")
        ));
    };
    if column.is_empty() {
        return Some(format!(
            "{SUM_FUNCTION}() takes the dataset type and the column to sum, so {trimmed} is \
             not valid."
        ));
    }
    reserved_column(summable, column)
        .map(|reserved| format!("{reserved} is a reserved field and cannot be summed."))
}

/// The function name and the argument text of `expression`, or `None` for a value that is no
/// function call at all.
fn split_call(expression: &str) -> Option<(&str, &str)> {
    let opened = expression.find('(')?;
    let argument = expression.get(opened + 1..)?.strip_suffix(')')?;
    let function = expression.get(..opened)?.trim();
    (!function.is_empty() && !argument.contains(')')).then_some((function, argument.trim()))
}

/// The reserved name `column` spells for a record of `dataset_type`, if any — the name as this
/// workspace states it, not as the expression spelled it, so the refusal reads the same
/// whichever spelling was submitted.
fn reserved_column(dataset_type: &str, column: &str) -> Option<&'static str> {
    crate::state::required_schema_fields(dataset_type)
        .unwrap_or_default()
        .iter()
        .copied()
        .chain(
            ::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state::RESERVED_PROPERTY_KEYS,
        )
        .find(|reserved| crate::state::names_same_field(column, reserved))
}

// ---------------------------------------------------------------------------
// The output configuration, resolved against the services that own what it names
// ---------------------------------------------------------------------------

/// Why the output configuration `output` cannot be written through, or `None` when nothing
/// established that it cannot (see the module docs).
///
/// The questions are asked in the order Amazon Personalize settles them: the ROLE it would act
/// as first (a role it cannot act as makes every report unwritable, whether the reports go to
/// Amazon CloudWatch or to Amazon S3), then the KEY the destination names, then the
/// DESTINATION itself and the permissions in force on it.
///
/// A configuration naming NO Amazon S3 destination has no destination to resolve: such an
/// attribution reports into Amazon CloudWatch, which this emulator holds no bucket for, so
/// only the role is asked about.
///
/// Call it with NO store guard held — it awaits.
pub async fn withheld_output_access(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    output: &MetricAttributionOutput,
) -> Option<String> {
    // The role Amazon Personalize writes the reports AS: a role whose trust policy withholds
    // the service principal is one it cannot act as at all, whatever the reports are written
    // into, so it is asked first and asked for every configuration.
    if ::service_common::iam_role::held_role_is_unassumable(
        ctx,
        region,
        &output.role_arn,
        SERVICE_PRINCIPAL,
    )
    .await
    {
        return Some(no_output_access_message(output).to_string());
    }

    let destination = output.s3_data_destination.as_ref()?;

    // "The Amazon Resource Name (ARN) of the Key Management Service (KMS) key that Amazon
    // Personalize uses to encrypt or decrypt the input and output files"
    // (`smithy_query(query="doc", shape="S3DataConfig", member="kmsKeyArn")`): a destination
    // naming a key KMS holds none of names an encryption that could never be performed, which
    // is settled before the place the encrypted objects would be stored.
    let key_arn = destination.kms_key_arn.as_deref().unwrap_or_default();
    if !key_arn.is_empty() && ::service_common::kms_key::key_is_absent(ctx, region, key_arn).await {
        return Some(KMS_KEY_NOT_FOUND_MESSAGE.to_string());
    }

    let location = super::import::parse_data_location(&destination.path)?;
    match bucket_answer(ctx, region, &location.bucket).await {
        // The object store answered that it holds no such bucket: the reports have nowhere to
        // go, and the fault is the BUCKET rather than the permissions on one.
        BucketAnswer::Absent => return Some(bucket_absent_message(&location.bucket)),
        // Nothing was established about the destination — no object store mounted to ask, or
        // an answer that says nothing about this bucket — so nothing about the permissions on
        // it is established either and the configuration stands.
        BucketAnswer::Unestablished => return None,
        BucketAnswer::Held => {}
    }

    // What the two documents in force TOGETHER say about the write. Within one account IAM
    // weighs the identity-based and the resource-based policy together — an explicit `Deny`
    // from either refuses, an `Allow` from either grants — which is the reading this workspace
    // states once ([`::service_common::s3_object_authorization::weighed_decision`]).
    //
    // A write neither document allows is withheld, and here that includes the case the shared
    // reading leaves open: the bucket is one the object store answered it HOLDS, so the policy
    // on it was READ rather than guessed, and a bucket that admits Amazon Personalize nothing
    // admits nothing however little IAM says about the role. The non-answers are the ones
    // above — an emulator with no object store to ask leaves before this point.
    let resource = output_objects_arn(&output.role_arn, &location.bucket, &location.key);
    let document = ::service_common::s3_object_authorization::bucket_policy_document(
        ctx.callback(),
        region,
        &location.bucket,
    )
    .await;
    let from_bucket = bucket_policy_admits(
        document.as_deref().unwrap_or_default(),
        &output.role_arn,
        &location.bucket,
        &resource,
    );
    let from_role = ::service_common::iam_role::role_action_decision_through(
        ctx.callback(),
        region,
        &output.role_arn,
        OUTPUT_WRITE_ACTION,
        &resource,
        // The write carries no condition context of its own: nothing is guessed for a key it
        // does not state, which is the fail-closed reading every clause this emulator cannot
        // decide is given.
        &[],
    )
    .await;
    if ::service_common::s3_object_authorization::weighed_decision(from_role, from_bucket)
        != Some(::service_common::iam_authorization::Decision::Allowed)
    {
        return Some(NO_S3_OUTPUT_ACCESS_MESSAGE.to_string());
    }
    None
}

/// Perform the write that establishes the destination `output` names can be stored into: one
/// zero-byte check object directly under the path it names, which is the write a dataset export
/// job already makes into the destination it was pointed at
/// ([`super::export::write_output_access_check`], over the workspace's one such write
/// [`::service_common::s3_access_check`]).
///
/// Amazon Personalize does not take a submission's word for a destination it will have to store
/// reports in: it performs the write, and the object it leaves behind is an ordinary object of
/// the bucket — enumerated by a listing of the destination and deleted like any other — which is
/// how an account sees that Amazon Personalize reached the location at all.
///
/// `None` for a configuration that names no Amazon S3 destination, and for one whose path names
/// no bucket this emulator serves; what the write established is REPORTED rather than acted on,
/// for the reason that module gives — whether the destination may be written is decided from the
/// documents in force ([`withheld_output_access`]), and this write is made with the emulator's
/// own credentials rather than as the configuration's role.
///
/// Call it with NO store guard held — it awaits.
pub async fn store_output_access_check(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    output: &MetricAttributionOutput,
) -> Option<::service_common::s3_access_check::CheckedLocation> {
    let destination = output.s3_data_destination.as_ref()?;
    let location = super::import::parse_data_location(&destination.path)?;
    Some(super::export::write_output_access_check(ctx, region, &location).await)
}

/// What the object store answered about the bucket a destination names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BucketAnswer {
    /// The store answered that it HOLDS the bucket.
    Held,
    /// The store answered that it holds no bucket under that name.
    Absent,
    /// Nothing was established: there is no object store mounted to ask, or the store
    /// answered something that says nothing about this bucket.
    Unestablished,
}

/// Ask the object store whether it holds `bucket`, over the in-process hop every Amazon S3
/// call of this crate takes.
///
/// Three-valued, because the two refusals this module words are grounded in DIFFERENT answers:
/// a store that says the bucket is not there refuses the destination, while a store that says
/// nothing establishes nothing — and only a store that answered the bucket IS there can be
/// asked what its policy admits. The reading of which refusal means "not there" is the
/// workspace's one reading of an Amazon S3 answer
/// ([`::service_common::s3_object_read::answered_refusal`]), the same one
/// [`::service_common::s3_client::bucket_is_absent`] takes of the identical question.
async fn bucket_answer(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
) -> BucketAnswer {
    let answer = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .head_bucket()
        .bucket(bucket)
        .send()
        .await;
    match answer {
        Ok(_held) => BucketAnswer::Held,
        Err(refusal) => match ::service_common::s3_object_read::answered_refusal(&refusal) {
            ::service_common::s3_object_read::ObjectRead::Absent => BucketAnswer::Absent,
            _ => BucketAnswer::Unestablished,
        },
    }
}

/// What a destination naming a bucket the object store does not hold answers: the fixed text
/// around the bucket name the request spelled.
///
/// A DIFFERENT class from [`NO_S3_OUTPUT_ACCESS_MESSAGE`], which words a destination whose
/// permissions withhold the write: a bucket that is not there is not a bucket whose policy
/// could admit anything, and the recordings of this operation separate the two.
///
/// EMULATOR-AUTHORED wording: the recording establishes that the two classes are distinct but
/// this crate holds no copy of Amazon Personalize's own sentence for the missing bucket, so
/// this states the fault in the class the model declares for it (`InvalidInputException`) and
/// names the value at fault. Replace it with the service's text once a recording shows it.
#[must_use]
pub fn bucket_absent_message(bucket: &str) -> String {
    format!("The Amazon S3 bucket {bucket} does not exist.")
}

/// What the bucket's OWN policy `document` says about storing reports in it as Amazon
/// Personalize.
///
/// A bucket is opened to Amazon Personalize by a statement naming its SERVICE principal — which
/// is what the service makes the write as, so a statement naming only the role it acts as, or
/// the account that role belongs to, is not a statement that opens the bucket to it — and the
/// grant such a statement carries is Amazon S3's write of the objects under the destination
/// TOGETHER WITH the listing of the bucket they are stored in
/// ([`OUTPUT_WRITE_ACTION`], [`BUCKET_LIST_ACTION`]): both are part of storing a report there,
/// so a policy that admits one and withholds the other admits no report. An explicit `Deny` of
/// either wins, as it does in every evaluation of a policy document.
///
/// Each half is decided by this workspace's ONE evaluation of a policy document
/// ([`::service_common::iam_authorization::resource_decision`]); what this service states is
/// WHICH calls a report's storage is made of.
fn bucket_policy_admits(
    document: &str,
    role_arn: &str,
    bucket: &str,
    objects: &str,
) -> ::service_common::iam_authorization::Decision {
    use ::service_common::iam_authorization::{resource_decision, Decision, Request};

    let principals = [SERVICE_PRINCIPAL.to_string()];
    let objects_said = resource_decision(
        document,
        &Request::new(OUTPUT_WRITE_ACTION, objects, &principals),
    );
    let bucket_said = resource_decision(
        document,
        &Request::new(BUCKET_LIST_ACTION, &bucket_arn(role_arn, bucket), &principals),
    );
    if objects_said == Decision::Denied || bucket_said == Decision::Denied {
        return Decision::Denied;
    }
    if objects_said == Decision::Allowed && bucket_said == Decision::Allowed {
        return Decision::Allowed;
    }
    Decision::NotStated
}

/// The ARN the BUCKET itself is named by in the statement [`BUCKET_LIST_ACTION`] is decided
/// against, in the partition the configuration's role ARN carries — the bucket, not its objects.
fn bucket_arn(role_arn: &str, bucket: &str) -> String {
    let partition =
        ::service_common::arn::parse(role_arn).map_or(DEFAULT_PARTITION, |parsed| parsed.partition);
    format!("arn:{partition}:s3:::{bucket}")
}

/// The ARN the objects of the destination are named by in the statement the write is decided
/// against: every object under the path the destination names, in the partition the
/// configuration's role ARN carries.
///
/// A destination is a PLACE rather than one object — each report writes its own keys under it
/// — so the resource the permission is read for is the path followed by Amazon S3's own
/// wildcard, and a destination naming a bucket alone is every object of that bucket. The
/// leading delimiter an `s3://` path may carry is trimmed the way every key this service
/// composes under such a path trims it.
fn output_objects_arn(role_arn: &str, bucket: &str, prefix: &str) -> String {
    let partition =
        ::service_common::arn::parse(role_arn).map_or(DEFAULT_PARTITION, |parsed| parsed.partition);
    format!(
        "arn:{partition}:s3:::{bucket}/{}*",
        prefix.trim_start_matches('/')
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an expression is one of the two available functions applied to the parameter that
    /// function takes, and a `SUM()` of a column reserved for a record's own members is
    /// refused.
    ///
    /// The rows span what the rule generalises over: both functions, the spellings of a
    /// function name and of a dataset type, both summable dataset types, surrounding
    /// whitespace, a missing parameter, a parameter where none is taken, a dataset type that
    /// is no dataset type and one that is not summable, and a reserved column in each of the
    /// spellings this service matches a column by. `EVENT_VALUE` is summable — it names
    /// neither a required schema field nor a reserved `properties` key — and a column the
    /// issue did not cite (`SUM(Items.PRICE)`, the model's own example) is among the accepted
    /// rows.
    #[test]
    fn an_expression_names_an_available_function_over_a_summable_column() {
        for (expression, accepted) in [
            ("SAMPLECOUNT()", true),
            ("samplecount()", true),
            ("  SAMPLECOUNT()  ", true),
            ("SUM(Items.PRICE)", true),
            ("SUM(items.price)", true),
            ("SUM(Interactions.EVENT_VALUE)", true),
            ("SUM(Items.NUMBER_OF_RATINGS)", true),
            ("SUM( Items.PRICE )", true),
            ("SUM(Interactions.TIMESTAMP)", false),
            ("SUM(Interactions.timestamp)", false),
            ("SUM(Interactions.USER_ID)", false),
            ("SUM(Interactions.userId)", false),
            ("SUM(Interactions.EVENT_TYPE)", false),
            ("SUM(Items.ITEM_ID)", false),
            ("SUM(Users.AGE)", false),
            ("SUM(Nonsense.PRICE)", false),
            ("SUM(PRICE)", false),
            ("SUM()", false),
            ("SAMPLECOUNT(Items.PRICE)", false),
            ("AVG(Items.PRICE)", false),
            ("Items.PRICE", false),
            ("", false),
        ] {
            let refusal = metric_expression_refusal(expression);
            assert_eq!(
                refusal.is_none(),
                accepted,
                "case {expression:?}: expected accepted={accepted}, got {refusal:?}"
            );
        }
    }

    /// RULE: the objects the write is decided for are those under the path the destination
    /// names, in the partition the role's own ARN carries.
    ///
    /// The rows span the forms a destination path takes (a prefix, a prefix written with a
    /// leading delimiter, a bucket root, a deep path) and the partitions a role ARN may name,
    /// including a value that is no ARN at all.
    #[test]
    fn the_decided_resource_is_every_object_under_the_destination() {
        for (role_arn, bucket, prefix, expected) in [
            (
                "arn:aws:iam::000000000000:role/MetricsRole",
                "reports",
                "metrics/",
                "arn:aws:s3:::reports/metrics/*",
            ),
            (
                "arn:aws:iam::000000000000:role/MetricsRole",
                "reports",
                "/metrics/",
                "arn:aws:s3:::reports/metrics/*",
            ),
            (
                "arn:aws:iam::000000000000:role/MetricsRole",
                "reports",
                "",
                "arn:aws:s3:::reports/*",
            ),
            (
                "arn:aws-us-gov:iam::210987654321:role/service-role/writer",
                "reports",
                "deep/path",
                "arn:aws-us-gov:s3:::reports/deep/path*",
            ),
            (
                "not-an-arn",
                "reports",
                "metrics/",
                "arn:aws:s3:::reports/metrics/*",
            ),
        ] {
            let built = output_objects_arn(role_arn, bucket, prefix);
            assert_eq!(
                built, expected,
                "case {role_arn:?}/{bucket:?}/{prefix:?}: expected {expected:?}, got {built:?}"
            );
        }
    }

    /// RULE: the ARN is minted from the name, in the Region the create was scoped to.
    #[test]
    fn the_arn_is_minted_from_the_name() {
        for (region, name, expected) in [
            (
                "us-east-1",
                "revenue",
                "arn:aws:personalize:us-east-1:000000000000:metric-attribution/revenue",
            ),
            (
                "eu-west-2",
                "Revenue_2",
                "arn:aws:personalize:eu-west-2:000000000000:metric-attribution/Revenue_2",
            ),
        ] {
            let built = metric_attribution_arn(region, name);
            assert_eq!(
                built, expected,
                "case {region:?}/{name:?}: expected {expected:?}, got {built:?}"
            );
        }
    }
}
