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
//!   holds, whose objects Amazon S3's write of is admitted by the role the reports are written
//!   AS — that role's own identity-based policies have to allow the write of the objects under
//!   the destination, since a statement in the BUCKET's policy admitting the service principal
//!   does not stand in for the permissions of the role the service acts as — with the bucket's
//!   own policy weighed beside them the way IAM weighs a resource policy, so an explicit `Deny`
//!   from either refuses a write the other allows
//!   ([`::service_common::s3_object_authorization`]).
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
/// own sentence for an expression whose FUNCTION or dataset type is not one it accepts, so each
/// of those reasons states the fault in the class the model does declare for it
/// (`InvalidInputException`, "provide a valid value for the field or parameter") and names the
/// value at fault. Replace it with the service's text once a recording shows it. A `SUM()` of a
/// RESERVED column is the one reason the service's own sentence is known for
/// ([`RESERVED_COLUMN_MESSAGE`]).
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
    reserved_column(summable, column).map(|_reserved| RESERVED_COLUMN_MESSAGE.to_string())
}

/// What a `SUM()` over a column reserved for a record's own members is refused with: the whole
/// sentence is fixed text, naming the fields Amazon Personalize names rather than the column the
/// expression spelled.
///
/// One sentence for the class, so every spelling of every reserved column reads the same.
pub const RESERVED_COLUMN_MESSAGE: &str =
    "The following fields cannot be used: ITEM_ID, USER_ID, TIMESTAMP, or EVENT_TYPE";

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
// The metric set an update leaves an attribution reporting on
// ---------------------------------------------------------------------------

/// The metric as Amazon Personalize PERSISTS it: everything the request supplied, with the
/// name and the event type upper-cased.
///
/// "The metric's name. The name helps you identify the metric in Amazon CloudWatch or Amazon
/// S3" (`smithy_query(query="doc", shape="MetricAttribute", member="metricName")`) — the
/// service identifies a metric by that name rather than by a key of its own, and reports both
/// it and the event type it reports on upper-cased, so every read of an attribution's metrics
/// reports ONE spelling whatever spelling the metric was created with.
#[must_use]
pub fn stored_metric(metric: &MetricAttribute) -> MetricAttribute {
    MetricAttribute {
        event_type: metric.event_type.to_uppercase(),
        metric_name: metric.metric_name.to_uppercase(),
        expression: metric.expression.clone(),
    }
}

/// Whether `name` and `other` name the SAME metric: the name is the metric's identity and the
/// service holds it in one spelling ([`stored_metric`]), so a request naming it in another
/// spelling names the same metric.
#[must_use]
pub fn names_same_metric(name: &str, other: &str) -> bool {
    name.to_uppercase() == other.to_uppercase()
}

/// The most metrics one metric attribution reports on.
///
/// `MetricAttributes` — the list a create supplies in ONE request and the list an update adds
/// through — is `@length(0..10)` (`smithy_query(query="shape", shape="MetricAttributes")`), so
/// ten is the most an attribution can be created holding, and an update that would leave it
/// holding a set no create could have supplied is refused instead.
pub const MAX_METRICS: usize = 10;

/// Why the metric changes an `UpdateMetricAttribution` asks for cannot be applied to the
/// attribution it names; each variant carries what its sentence names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetricChangeRefusal {
    /// `removeMetrics` names a metric the attribution does not report on, so there is nothing
    /// of that name to remove.
    NotHeld(String),
    /// `addMetrics` names a metric the attribution would then report on twice — one the same
    /// update does not also remove, or one the list already added.
    AlreadyHeld(String),
    /// The changes would leave the attribution reporting on more metrics than one holds
    /// ([`MAX_METRICS`]), carrying how many it would then report on.
    TooMany(usize),
}

impl MetricChangeRefusal {
    /// The sentence this refusal is answered with: the service's own wording for the class, with
    /// the metric the request named — or the count it asked for — as its one variable part.
    ///
    /// A metric the attribution does not report on reads the sentence Amazon Personalize answers
    /// a `removeMetrics` naming one with, whose fixed text is `Metric name ` and ` doesn't
    /// exist`. A name already in use reads the sentence this service words a taken name with
    /// ([`crate::state::pipeline::already_exists_message`]), so an update naming one reads like
    /// every other collision on a name.
    ///
    /// EMULATOR-AUTHORED wording for the set that is too large: no recording in this workspace
    /// carries Amazon Personalize's own sentence for one, so it states the fault in the class the
    /// model declares for it and names the count at fault. Replace it with the service's text
    /// once a recording shows it.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::NotHeld(name) => format!("Metric name {name} doesn't exist"),
            Self::AlreadyHeld(name) => super::pipeline::already_exists_message("metric", name),
            Self::TooMany(count) => format!(
                "A metric attribution reports on at most {MAX_METRICS} metrics; these changes \
                 would leave it reporting on {count}."
            ),
        }
    }
}

/// Why the metric changes `add` and `remove` cannot be applied to `record`, or `None` when every
/// one of them can.
///
/// The rule: an update removes the metrics it NAMES and adds the ones it carries, so every name
/// it removes has to be one the attribution reports on, every metric it adds has to carry a name
/// the attribution does not go on reporting on, and the set it leaves behind has to be one an
/// attribution can hold ([`MAX_METRICS`]). The removals are weighed first because they are what
/// the update applies first: a metric removed in the same call frees its name for the additions,
/// which is how one metric's expression is replaced in a single update.
///
/// A metric is matched by its name exactly as the request spells it: `MetricAttribute$metricName`
/// is the caller's own identifier for the metric ("the name helps you identify the metric in
/// Amazon CloudWatch or Amazon S3" — `smithy_query(query="doc", shape="MetricAttribute",
/// member="metricName")`), so two spellings are two metrics.
#[must_use]
pub fn metric_change_refusal(
    record: &MetricAttributionRecord,
    add: &[MetricAttribute],
    remove: &[String],
) -> Option<MetricChangeRefusal> {
    for name in remove {
        if !record
            .metrics
            .iter()
            .any(|metric| names_same_metric(&metric.metric_name, name))
        {
            return Some(MetricChangeRefusal::NotHeld(name.clone()));
        }
    }
    let mut held: Vec<String> = kept_metrics(record, remove)
        .map(|metric| metric.metric_name.to_uppercase())
        .collect();
    for metric in add {
        let name = metric.metric_name.to_uppercase();
        if held.contains(&name) {
            return Some(MetricChangeRefusal::AlreadyHeld(metric.metric_name.clone()));
        }
        held.push(name);
    }
    (held.len() > MAX_METRICS).then_some(MetricChangeRefusal::TooMany(held.len()))
}

/// The metrics `record` reports on once `add` and `remove` are applied: the ones it holds that
/// the update does not remove, in the order it holds them, followed by the ones the update adds
/// in the order the request listed them, each as the service persists it ([`stored_metric`]).
#[must_use]
pub fn metrics_after_change(
    record: &MetricAttributionRecord,
    add: &[MetricAttribute],
    remove: &[String],
) -> Vec<MetricAttribute> {
    kept_metrics(record, remove)
        .cloned()
        .chain(add.iter().map(stored_metric))
        .collect()
}

/// The metrics of `record` that `remove` does not name, in the order the attribution holds them.
fn kept_metrics<'a>(
    record: &'a MetricAttributionRecord,
    remove: &'a [String],
) -> impl Iterator<Item = &'a MetricAttribute> {
    record.metrics.iter().filter(move |metric| {
        !remove
            .iter()
            .any(|removed| names_same_metric(removed, &metric.metric_name))
    })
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

    // What the two documents in force say about the write. Amazon Personalize writes the
    // reports AS the role the configuration names — "the IAM service role that has permissions
    // to add data to your output Amazon S3 bucket" — so that role's OWN permissions have to
    // allow Amazon S3's write of the objects under the destination: a statement in the BUCKET's
    // policy admitting the service principal does not stand in for them, however broadly it is
    // written. Beside that, the bucket's own policy is weighed the way this workspace states
    // once ([`::service_common::s3_object_authorization::weighed_decision`]), so an explicit
    // `Deny` from either document refuses a write the other allows.
    //
    // Only what an owning service ANSWERED refuses: `None` from the role's side is nothing
    // established about the role at all — no IAM mounted, or a role this account's IAM holds
    // nothing under — which is not a role whose permissions were found wanting, so such a
    // configuration is left to what the bucket's own policy says. The non-answers about the
    // BUCKET are the ones above; an emulator with no object store to ask leaves before this
    // point.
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
    let role_withholds = matches!(from_role, Some(said) if said != ::service_common::iam_authorization::Decision::Allowed);
    if role_withholds
        || ::service_common::s3_object_authorization::weighed_decision(from_role, from_bucket)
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

    /// An attribution reporting on `names`, each metric counting the events of its own type.
    fn attribution_of(names: &[&str]) -> MetricAttributionRecord {
        let now = SystemTime::now();
        MetricAttributionRecord {
            name: "revenue".to_string(),
            metric_attribution_arn: metric_attribution_arn("us-east-1", "revenue"),
            dataset_group_arn: "arn:aws:personalize:us-east-1:000000000000:dataset-group/g"
                .to_string(),
            metrics: names
                .iter()
                .map(|name| {
                    stored_metric(&MetricAttribute {
                        event_type: "purchase".to_string(),
                        metric_name: (*name).to_string(),
                        expression: "SAMPLECOUNT()".to_string(),
                    })
                })
                .collect(),
            metrics_output_config: MetricAttributionOutput::default(),
            creation_date_time: now,
            last_updated_date_time: now,
            active_at: now,
            failure_reason: None,
        }
    }

    /// One metric an update adds, named `name`.
    fn added(name: &str) -> MetricAttribute {
        MetricAttribute {
            event_type: "purchase".to_string(),
            metric_name: name.to_string(),
            expression: "SAMPLECOUNT()".to_string(),
        }
    }

    /// RULE: the name is a metric's identity and the service holds it in one spelling, so a read
    /// of an attribution's metrics reports the name and the event type upper-cased whatever
    /// spelling the metric was created with, and the expression exactly as it was supplied.
    #[test]
    fn a_stored_metric_carries_the_name_and_event_type_upper_cased() {
        // The rows span the spellings a request writes a name in: mixed case, lower case, upper
        // case already, and one carrying the separators a name may contain.
        for (event_type, metric_name, expected_type, expected_name) in [
            ("purchase", "viewTally", "PURCHASE", "VIEWTALLY"),
            ("Purchase", "revenue", "PURCHASE", "REVENUE"),
            ("PURCHASE", "REVENUE", "PURCHASE", "REVENUE"),
            ("add_to_cart", "cart-tally_2", "ADD_TO_CART", "CART-TALLY_2"),
        ] {
            let stored = stored_metric(&MetricAttribute {
                event_type: event_type.to_string(),
                metric_name: metric_name.to_string(),
                expression: "SUM(Items.PRICE)".to_string(),
            });
            assert_eq!(
                (
                    stored.event_type.as_str(),
                    stored.metric_name.as_str(),
                    stored.expression.as_str()
                ),
                (expected_type, expected_name, "SUM(Items.PRICE)"),
                "case {event_type:?}/{metric_name:?}: expected \
                 {expected_type:?}/{expected_name:?} with the expression as supplied, got \
                 {stored:?}"
            );
        }
    }

    /// RULE: an update removes the metrics it names and adds the ones it carries, so every name
    /// it removes has to be one the attribution reports on, every metric it adds has to carry a
    /// name the attribution does not go on reporting on, and the set it leaves behind has to be
    /// one an attribution can hold.
    ///
    /// The rows span what the rule generalises over: how many metrics are removed and added, the
    /// spelling each is named by, a removal and an addition of ONE name in the same call, a name
    /// repeated inside one addition list, an attribution that reports on nothing, and the count
    /// the resulting set is bounded by — at the bound and one past it.
    #[test]
    fn a_change_applies_only_where_every_metric_it_names_can_take_it() {
        let held = attribution_of(&["viewTally", "rateTally"]);
        let empty = attribution_of(&[]);
        let full: Vec<String> = (0..MAX_METRICS).map(|index| format!("m{index}")).collect();
        let at_capacity = attribution_of(&full.iter().map(String::as_str).collect::<Vec<_>>());

        for (case, record, add, remove, expected) in [
            ("removing one it reports on", &held, vec![], vec!["viewTally"], None),
            (
                "removing one in another spelling",
                &held,
                vec![],
                vec!["VIEWTALLY"],
                None,
            ),
            (
                "removing one it does not report on",
                &held,
                vec![],
                vec!["skipTally"],
                Some(MetricChangeRefusal::NotHeld("skipTally".to_string())),
            ),
            (
                "removing an unheld one beside a held one",
                &held,
                vec![],
                vec!["viewTally", "skipTally"],
                Some(MetricChangeRefusal::NotHeld("skipTally".to_string())),
            ),
            (
                "removing anything at all from one reporting on nothing",
                &empty,
                vec![],
                vec!["viewTally"],
                Some(MetricChangeRefusal::NotHeld("viewTally".to_string())),
            ),
            ("adding a name it does not report on", &held, vec![added("clickTally")], vec![], None),
            (
                "adding a name it already reports on",
                &held,
                vec![added("viewTally")],
                vec![],
                Some(MetricChangeRefusal::AlreadyHeld("viewTally".to_string())),
            ),
            (
                "adding that name in another spelling",
                &held,
                vec![added("VIEWTALLY")],
                vec![],
                Some(MetricChangeRefusal::AlreadyHeld("VIEWTALLY".to_string())),
            ),
            (
                "adding one name twice in the same list",
                &held,
                vec![added("clickTally"), added("clicktally")],
                vec![],
                Some(MetricChangeRefusal::AlreadyHeld("clicktally".to_string())),
            ),
            (
                "replacing one metric under its own name",
                &held,
                vec![added("viewTally")],
                vec!["viewTally"],
                None,
            ),
            (
                "filling the last place the bound leaves",
                &at_capacity,
                vec![added("one-more")],
                vec!["m0"],
                None,
            ),
            (
                "asking for one more than the bound admits",
                &at_capacity,
                vec![added("one-more")],
                vec![],
                Some(MetricChangeRefusal::TooMany(MAX_METRICS + 1)),
            ),
        ] {
            let removals: Vec<String> = remove.iter().map(|name| (*name).to_string()).collect();
            let refusal = metric_change_refusal(record, &add, &removals);
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// RULE: the metrics an update leaves behind are the ones the attribution holds that it does
    /// not remove, in the order it holds them, followed by the ones it adds in the order the
    /// request listed them — each as the service holds it.
    #[test]
    fn the_metrics_left_behind_are_the_kept_ones_then_the_added_ones() {
        let held = attribution_of(&["viewTally", "rateTally", "priceTally"]);
        for (case, add, remove, expected) in [
            ("no change at all", vec![], vec![], vec!["VIEWTALLY", "RATETALLY", "PRICETALLY"]),
            (
                "one removed from the middle",
                vec![],
                vec!["rateTally"],
                vec!["VIEWTALLY", "PRICETALLY"],
            ),
            (
                "one added after the ones that stay",
                vec![added("clickTally")],
                vec![],
                vec!["VIEWTALLY", "RATETALLY", "PRICETALLY", "CLICKTALLY"],
            ),
            (
                "one replaced under its own name",
                vec![added("rateTally")],
                vec!["RATETALLY"],
                vec!["VIEWTALLY", "PRICETALLY", "RATETALLY"],
            ),
            (
                "every one removed",
                vec![],
                vec!["viewTally", "rateTally", "priceTally"],
                vec![],
            ),
        ] {
            let removals: Vec<String> = remove.iter().map(|name| (*name).to_string()).collect();
            let left: Vec<String> = metrics_after_change(&held, &add, &removals)
                .into_iter()
                .map(|metric| metric.metric_name)
                .collect();
            assert_eq!(
                left, expected,
                "case {case:?}: expected {expected:?}, got {left:?}"
            );
        }
    }
}
