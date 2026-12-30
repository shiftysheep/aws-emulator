// SPDX-License-Identifier: CC0-1.0

//! The question a resource type's schema makes decidable about a NUMBER a property carries:
//! the closed range of values it admits.
//!
//! A resource type whose schema the registry holds is validated AGAINST that schema before its
//! handler is invoked, and a property the schema states a `minimum` or a `maximum` for admits
//! the numbers inside that bound and no other — so a declaration carrying one outside it is one
//! no handler of the type could ever be given. The pre-deployment stage reports it, quoting the
//! rejected number and the bound it broke at that property's own path, and the operation
//! deploys nothing: no resource of the stack is created, so a bound the OWNING service would
//! have enforced on the one call that carries the property is not reached by a create at all,
//! and a bound only the type's SCHEMA states (one the owning API types as a plain number) is
//! enforced where CloudFormation states it.
//!
//! The sentence is the SCHEMA VALIDATOR's own ([`maximum_failure_reason`],
//! [`minimum_failure_reason`]), as it is for a value outside the set its schema states
//! ([`super::enum_properties`]): it names the judged member as a pointer into the resource's
//! property document, the number the declaration carried and the bound that number is held to,
//! which together are what a template author has to act on.
//!
//! Where the schema states the bound on a member NESTED inside a structured property, that
//! member is what is judged — a schema's `minimum`/`maximum` belongs to the property it is
//! declared on wherever that property sits in the declaration — so a row names the CHAIN of
//! members from the resource's property document down to the judged value
//! ([`RangedProperty::property`]) rather than one property name, which is the same reading the
//! value-set and spelling questions of this stage are in.
//!
//! What counts as a NUMBER here is what counts as one for the type question beside it
//! ([`super::typed_properties`]): a number written as one, and the TEXT of a number, which is
//! how a value that travelled through a template parameter reaches such a property. A value
//! that is neither — a structure, a list, an expression this service left unevaluated, a
//! dynamic reference nothing has resolved yet — is admitted, because it is no number this
//! stage can hold to a bound either way.
//!
//! The catalogue is the same kind as the rest of that stage's: one row per (resource type,
//! property) whose schema-stated bound this emulator knows, so a property no row covers is
//! left to the service that owns the resource rather than guessed at.

use ::serde_json::Value;

use super::{member_path, PropertyFailure, StoredResource};

/// The bounds the `AWS::Kinesis::Stream` schema admits its `RetentionPeriodHours` in, and the
/// floor it admits its `ShardCount` in.
///
/// Source: the `Minimum`/`Maximum` that type's entry in the "AWS resource and property types
/// reference" publishes for each property, which the type's registry schema carries as their
/// `minimum`/`maximum`. Amazon Kinesis Data Streams types both members the properties are passed
/// to as plain integers with no range at all (`RetentionPeriodHours` and `PositiveIntegerObject`
/// in `smithy_query(query="shape", shape="RetentionPeriodHours")` of the
/// `com-amazonaws-kinesis-kinesis-20131202` model), so these bounds are CloudFormation's to
/// enforce: a declaration outside one never reaches that service, and nothing there would refuse
/// it. The retention window's own floor is the default window a created stream carries —
/// "The default value is 24" (`CreateStream`) — and its ceiling the longest window that service
/// publishes for a stream.
pub const KINESIS_STREAM_MIN_RETENTION_HOURS: i64 = 24;
/// See [`KINESIS_STREAM_MIN_RETENTION_HOURS`].
pub const KINESIS_STREAM_MAX_RETENTION_HOURS: i64 = 8_760;
/// See [`KINESIS_STREAM_MIN_RETENTION_HOURS`]: a stream is provisioned with at least one shard,
/// so no smaller count describes a stream that service could open.
pub const KINESIS_STREAM_MIN_SHARD_COUNT: i64 = 1;

/// The bounds the `AWS::InternetMonitor::Monitor` schema admits its `MaxCityNetworksToMonitor` and
/// its `TrafficPercentageToMonitor` in.
///
/// Source: the `Minimum`/`Maximum` that type's entry in the "AWS resource and property types
/// reference" publishes for each property, which its registry schema carries as their
/// `minimum`/`maximum` — the same bounds Amazon CloudWatch Internet Monitor publishes for the
/// members the properties are passed to (`CreateMonitor$MaxCityNetworksToMonitor`,
/// `@range(min: 1, max: 500000)`, and that call's `TrafficPercentageToMonitor`,
/// `@range(min: 1, max: 100)`, from `smithy_query(query="operation", operation="CreateMonitor")`
/// of the `com-amazonaws-internetmonitor-internetmonitor20210603` model).
pub const INTERNETMONITOR_MIN_CITY_NETWORKS: i64 = 1;
/// See [`INTERNETMONITOR_MIN_CITY_NETWORKS`].
pub const INTERNETMONITOR_MAX_CITY_NETWORKS: i64 = 500_000;
/// See [`INTERNETMONITOR_MIN_CITY_NETWORKS`]: a monitor observes at least one percent of the
/// application's internet-facing traffic and at most all of it.
pub const INTERNETMONITOR_MIN_TRAFFIC_PERCENTAGE: i64 = 1;
/// See [`INTERNETMONITOR_MIN_CITY_NETWORKS`].
pub const INTERNETMONITOR_MAX_TRAFFIC_PERCENTAGE: i64 = 100;

/// How a resource type's schema SPELLS the bounds of one property, which is how a failure of
/// one quotes the bound it broke.
///
/// A schema states a bound in the NUMBER TYPE of the property it belongs to: the bound of a
/// property the schema types as an `integer` is a whole number, and the bound of one it types
/// as a `number` carries the fractional part a decimal has — a floor of one is `1.0` there.
/// The schema validator quotes the bound as the schema wrote it, so which of the two a row is
/// in decides the sentence a declaration outside it reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundSpelling {
    /// The bounds of a property the schema types as an `integer`.
    Whole,
    /// The bounds of a property the schema types as a `number`.
    Decimal,
}

impl BoundSpelling {
    /// `bound` as the schema writes it.
    fn spell(self, bound: i64) -> String {
        match self {
            Self::Whole => bound.to_string(),
            // A `number`-typed bound is written as a decimal, which for a whole value is that
            // value and a zero fraction. Every such bound this stage knows is a whole number
            // (`@range(min: 1.0, max: 1000.0)` and its kind), so one decimal place is the
            // whole of it.
            Self::Decimal => format!("{:.1}", bound as f64),
        }
    }
}

/// One property whose admitted numbers its type's schema states as a closed range.
#[derive(Debug, Clone, Copy)]
pub struct RangedProperty {
    /// The resource type the property belongs to, as a template declares it.
    pub resource_type: &'static str,
    /// The chain of members leading from the resource's property document down to the property
    /// the schema states the bound on, each spelled as a template spells it: one name for a
    /// property of the resource itself, and the members stepped through for one nested inside a
    /// structured or list-valued property.
    pub property: &'static [&'static str],
    /// The smallest number the schema admits, where it states one.
    pub minimum: Option<i64>,
    /// The largest number the schema admits, where it states one.
    pub maximum: Option<i64>,
    /// How the schema SPELLS those bounds ([`BoundSpelling`]), which is how a failure of one
    /// quotes it.
    pub spelling: BoundSpelling,
}

impl RangedProperty {
    /// Why this row refuses `judged`, or `None` for a number inside the bound.
    ///
    /// `at` is where the judged number SITS in the resource's property document — the row's own
    /// member chain, with the index of each element the chain stepped through — which is what
    /// the sentence points at.
    ///
    /// The MAXIMUM is asked first and the two are exclusive: a closed range is broken at one
    /// end, and the sentence names the end it was broken at.
    fn broken_bound(
        &self,
        resource_type: &str,
        at: &[&str],
        rejected: &str,
        judged: f64,
    ) -> Option<String> {
        let reported = super::reported_value(resource_type, rejected);
        if let Some(maximum) = self.maximum {
            if judged > maximum as f64 {
                return Some(maximum_failure_reason(
                    at,
                    reported,
                    self.spelling.spell(maximum),
                ));
            }
        }
        if let Some(minimum) = self.minimum {
            if judged < minimum as f64 {
                return Some(minimum_failure_reason(
                    at,
                    reported,
                    self.spelling.spell(minimum),
                ));
            }
        }
        None
    }
}

/// The largest `Priority` the `AWS::Batch::JobQueue` schema admits.
///
/// Source: the `Maximum` that type's entry in the "AWS resource and property types reference"
/// of the CloudFormation User Guide publishes for `Priority`, which is the `maximum` the type's
/// registry schema states. AWS Batch's own API types the member it is passed to
/// (`CreateJobQueue$priority`, `JobQueueDetail$priority`) as a plain required `Integer` with no
/// range at all, so this ceiling is CloudFormation's to enforce: a declaration past it never
/// reaches that service, and nothing there would refuse it.
pub const BATCH_JOB_QUEUE_MAX_PRIORITY: i64 = 1_000;

/// The bounds the `AWS::Batch::SchedulingPolicy` schema admits a `FairsharePolicy`'s
/// `ComputeReservation` in.
///
/// Source: the same property reference, whose bound is the one AWS Batch publishes for the
/// member the property is passed to — `FairsharePolicy$computeReservation`, "a value used to
/// reserve some of the available maximum vCPU for share identifiers that aren't already used":
/// "The minimum value is 0 and the maximum value is 99"
/// (`smithy_query(query="doc", shape="FairsharePolicy", member="computeReservation")` of the
/// `batch` model, which that service holds itself to in
/// `::service_com_amazonaws_batch_awsbatchv20160810::state::MIN_COMPUTE_RESERVATION`).
pub const BATCH_MIN_COMPUTE_RESERVATION: i64 = 0;
/// See [`BATCH_MIN_COMPUTE_RESERVATION`].
pub const BATCH_MAX_COMPUTE_RESERVATION: i64 = 99;

/// The bounds the same schema admits that policy's `ShareDecaySeconds` in.
///
/// Source: as above, for `FairsharePolicy$shareDecaySeconds`, "the amount of time (in seconds)
/// to use to calculate a fair-share percentage for each share identifier in use": "A value of
/// zero (0) indicates the default minimum time window (600 seconds). The maximum supported
/// value is 604800 (1 week)."
pub const BATCH_MIN_SHARE_DECAY_SECONDS: i64 = 0;
/// See [`BATCH_MIN_SHARE_DECAY_SECONDS`].
pub const BATCH_MAX_SHARE_DECAY_SECONDS: i64 = 604_800;

/// The floor the `AWS::ApiGateway::UsagePlan` schema admits a `QuotaSettings`' `Limit` and
/// `Offset` in.
///
/// Source: the bound API Gateway publishes for the members the properties are passed to —
/// `QuotaSettings$limit`, "the target maximum number of requests that can be made in a given
/// time period", and `QuotaSettings$offset`, "the number of requests subtracted from the given
/// limit in the initial time period" — which that type's entry in the "AWS resource and property
/// types reference" publishes as the `Minimum` of each, and which the type's registry schema
/// carries as their `minimum`. Neither member carries a ceiling: the apigateway model types both
/// as a plain `Integer` with no range
/// (`smithy_query(query="shape", shape="QuotaSettings")`), and the reference publishes no
/// `Maximum` for either.
pub const APIGATEWAY_MIN_QUOTA_REQUESTS: i64 = 0;

/// The bounds the `AWS::IVS::EncoderConfiguration` schema admits the four members of its
/// `Video` property in.
///
/// Source: the `Minimum`/`Maximum` that type's entry in the "AWS resource and property types
/// reference" publishes for each member of `Video`, which are the bounds the owning service
/// states on the members they are passed to — `Video$bitrate` ("Bitrate for generated output,
/// in bps", `@range 1..8500000`), `Video$framerate` ("Video frame rate, in fps", `@range
/// 1..60`) and `Video$width`/`Video$height` (`@range 2..1920`), from
/// `smithy_query(query="shape", shape="Video")` of the ivsrealtime model — and which that
/// type's registry schema carries as its `minimum`/`maximum`.
pub const IVS_MIN_VIDEO_BITRATE: i64 = 1;
/// See [`IVS_MIN_VIDEO_BITRATE`].
pub const IVS_MAX_VIDEO_BITRATE: i64 = 8_500_000;
/// See [`IVS_MIN_VIDEO_BITRATE`].
pub const IVS_MIN_VIDEO_FRAMERATE: i64 = 1;
/// See [`IVS_MIN_VIDEO_BITRATE`].
pub const IVS_MAX_VIDEO_FRAMERATE: i64 = 60;
/// See [`IVS_MIN_VIDEO_BITRATE`].
pub const IVS_MIN_VIDEO_RESOLUTION: i64 = 2;
/// See [`IVS_MIN_VIDEO_BITRATE`].
pub const IVS_MAX_VIDEO_RESOLUTION: i64 = 1_920;

/// The bounds the `AWS::IVSChat::Room` schema admits its two message limits in.
///
/// Source: the `Minimum`/`Maximum` that type's entry in the "AWS resource and property types
/// reference" publishes for each property, which are the bounds the owning service states on
/// the members they are passed to — `CreateRoom$maximumMessageLength` ("Maximum number of
/// characters in a single message", `@range 1..500`) and
/// `CreateRoom$maximumMessageRatePerSecond` ("Maximum number of messages per second that can
/// be sent to the room (by all clients)", `@range 1..100`), from
/// `smithy_query(query="operation", operation="CreateRoom")` of the ivschat model — and which
/// that type's registry schema carries as its `minimum`/`maximum`.
pub const IVSCHAT_ROOM_MIN_MESSAGE_LENGTH: i64 = 1;
/// See [`IVSCHAT_ROOM_MIN_MESSAGE_LENGTH`].
pub const IVSCHAT_ROOM_MAX_MESSAGE_LENGTH: i64 = 500;
/// See [`IVSCHAT_ROOM_MIN_MESSAGE_LENGTH`].
pub const IVSCHAT_ROOM_MIN_MESSAGE_RATE_PER_SECOND: i64 = 1;
/// See [`IVSCHAT_ROOM_MIN_MESSAGE_LENGTH`].
pub const IVSCHAT_ROOM_MAX_MESSAGE_RATE_PER_SECOND: i64 = 100;

/// The bounds the `AWS::SNS::Topic` schema admits its `MaximumMessageSize` in.
///
/// Source: the `Minimum`/`Maximum` that type's entry in the "AWS resource and property types
/// reference" publishes for `MaximumMessageSize`, which the type's registry schema carries as
/// its `minimum`/`maximum`, and which is the window Amazon SNS itself publishes for the
/// attribute the property is carried onto ("Valid values: 1024 to 1048576 bytes", the
/// `MaximumMessageSize` row of `SetTopicAttributesInput$AttributeName`, which that service holds
/// itself to in
/// `::service_com_amazonaws_sns_amazonsimplenotificationservice::state::MIN_MAXIMUM_MESSAGE_SIZE`
/// and its `MAX_MAXIMUM_MESSAGE_SIZE`). The attribute travels to SNS as TEXT, so the bound is
/// one only the type's SCHEMA states as a range: a declaration outside it is refused here, and
/// no topic is created for the stack at all.
pub const SNS_TOPIC_MIN_MAXIMUM_MESSAGE_SIZE: i64 = 1_024;
/// See [`SNS_TOPIC_MIN_MAXIMUM_MESSAGE_SIZE`].
pub const SNS_TOPIC_MAX_MAXIMUM_MESSAGE_SIZE: i64 = 1_048_576;

/// The bounds the `AWS::S3Tables::Table` schema admits a `Compaction`'s `TargetFileSizeMB` in.
///
/// Source: the `Minimum`/`Maximum` that type's entry in the "AWS resource and property types
/// reference" publishes for the member, which the type's registry schema carries as its
/// `minimum`/`maximum`, and which is the window Amazon S3 Tables itself publishes for a
/// compaction target file size ("minimum value: 64 MB, maximum value: 512 MB"). That service's
/// own API types the member the property is passed to as a plain positive integer
/// (`IcebergCompactionSettings$targetFileSizeMB`, `@range(1..2147483647)` in
/// `smithy_query(query="shape", shape="IcebergCompactionSettings")` of the
/// `com-amazonaws-s3tables-s3tablebuckets` model), so a declaration outside the window is one
/// the schema refuses before any create or maintenance put is made for the table.
pub const S3TABLES_MIN_TARGET_FILE_SIZE_MB: i64 = 64;
/// See [`S3TABLES_MIN_TARGET_FILE_SIZE_MB`].
pub const S3TABLES_MAX_TARGET_FILE_SIZE_MB: i64 = 512;

/// The floor the `AWS::DynamoDB::Table` schema admits each figure of a `ProvisionedThroughput`
/// in, and the window it admits a `PointInTimeRecoverySpecification`'s recovery period in.
///
/// Source: the `Minimum`/`Maximum` that type's entry in the "AWS resource and property types
/// reference" publishes for each member, which are the bounds Amazon DynamoDB states on the
/// members they are passed to — `ProvisionedThroughput$ReadCapacityUnits` and its
/// `WriteCapacityUnits` ("the maximum number of strongly consistent reads consumed per second",
/// both `@range min 1`) and `PointInTimeRecoverySpecification$RecoveryPeriodInDays` ("the number
/// of preceding days for which continuous backups are taken and maintained", `@range 1..35`),
/// from `smithy_query(query="shape",
/// shape="ProvisionedThroughput,PointInTimeRecoverySpecification")` of the
/// `com-amazonaws-dynamodb-dynamodb-20120810` model — and which that type's registry schema
/// carries as its `minimum`/`maximum`. A capacity figure is what a provisioned table is charged
/// for per second, so no table is provisioned below one unit of it; the recovery window's own
/// ceiling is the longest window that service keeps continuous backups for.
pub const DYNAMODB_MIN_CAPACITY_UNITS: i64 = 1;
/// See [`DYNAMODB_MIN_CAPACITY_UNITS`].
pub const DYNAMODB_MIN_RECOVERY_PERIOD_IN_DAYS: i64 = 1;
/// See [`DYNAMODB_MIN_CAPACITY_UNITS`].
pub const DYNAMODB_MAX_RECOVERY_PERIOD_IN_DAYS: i64 = 35;

/// The floor the same schema admits each figure of a `WarmThroughput` in.
///
/// Source: the `Minimum` that type's entry in the "AWS resource and property types reference"
/// publishes for each member of `WarmThroughput`, which that type's registry schema carries as
/// their `minimum`. Amazon DynamoDB types the members the properties are passed to as plain
/// longs with no range at all (`WarmThroughput$ReadUnitsPerSecond` and its
/// `WriteUnitsPerSecond`, "represents the number of read operations your base table can
/// instantaneously support", in `smithy_query(query="shape", shape="WarmThroughput")` of that
/// model), so this bound is CloudFormation's to enforce: a figure is the operations per second
/// the table is prewarmed for, and no table is prewarmed for less than one of them.
pub const DYNAMODB_MIN_WARM_UNITS_PER_SECOND: i64 = 1;

/// The floor the same schema admits each ceiling of an `OnDemandThroughput` in.
///
/// Source: the `Minimum` that type's entry in the "AWS resource and property types reference"
/// publishes for each member of `OnDemandThroughput`, which that type's registry schema carries
/// as their `minimum`, and which is the floor Amazon DynamoDB itself publishes for them: "to
/// specify a maximum OnDemandThroughput on your table, set the value of MaxReadRequestUnits as
/// greater than or equal to 1" (`smithy_query(query="shape", shape="OnDemandThroughput")` of the
/// `com-amazonaws-dynamodb-dynamodb-20120810` model, which types both members as plain longs
/// with no range at all) — so this bound is CloudFormation's to enforce: a ceiling below one
/// request unit is no ceiling an on-demand table could be given.
pub const DYNAMODB_MIN_ON_DEMAND_REQUEST_UNITS: i64 = 1;

/// The bounds the `AWS::ResilienceHubV2::Policy` schema admits its `AvailabilitySlo.Target` in.
///
/// Source: the bound the owning API's own member carries, which the type's registry schema
/// carries as that property's `minimum`/`maximum` — `AvailabilitySlo$target` is "the target
/// availability percentage, expressed as a value between 0 and 100", a `Double` with
/// `@range(min: 0, max: 100)` (`smithy_query(query="shape", shape="AvailabilitySlo",
/// model_path="services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/smithy-model/\
/// com-amazonaws-resiliencehubv2-ngrhservicecore.json")`). A declaration outside it is one
/// CloudFormation refuses before any resource of the stack is touched.
pub const RESILIENCEHUBV2_MIN_AVAILABILITY_SLO_TARGET: i64 = 0;
/// See [`RESILIENCEHUBV2_MIN_AVAILABILITY_SLO_TARGET`].
pub const RESILIENCEHUBV2_MAX_AVAILABILITY_SLO_TARGET: i64 = 100;

/// The bounds the same schema admits each RECOVERY target of that type in: a recovery time or
/// recovery point objective is a count of minutes, and the data recovery target the minutes
/// between backups — each an `Integer` with `@range(min: 0)` in that service's own model
/// (`smithy_query(query="shape", shape="MultiAzTargets,MultiRegionTargets,\
/// DataRecoveryTargets")`), which states a floor and no ceiling.
pub const RESILIENCEHUBV2_MIN_RECOVERY_MINUTES: i64 = 0;

/// The bounds the `AWS::SecurityHub::AutomationRuleV2` schema admits its `RuleOrder` in.
///
/// Source: the bound the owning API's own member carries, which the type's registry schema
/// carries as that property's `minimum`/`maximum` — `RuleOrder` is "The value for the rule
/// priority", a `RuleOrderValueV2` with `@range(min: 1.0, max: 1000.0)`
/// (`smithy_query(query="operation", operation="CreateAutomationRuleV2",
/// model_path="services/service-com-amazonaws-securityhub-securityhubapiservice/smithy-model/\
/// com-amazonaws-securityhub-securityhubapiservice.json")`). The member is typed as a NUMBER
/// rather than an integer, so the schema states the bounds as decimals and a failure of one
/// quotes them that way ([`BoundSpelling::Decimal`]).
pub const SECURITYHUB_MIN_RULE_ORDER: i64 = 1;
/// See [`SECURITYHUB_MIN_RULE_ORDER`].
pub const SECURITYHUB_MAX_RULE_ORDER: i64 = 1_000;

/// The bounds the `AWS::Lambda::Function` schema admits the two numeric members of its
/// `DurableConfig` in: the span one durable execution may run for, and how long its history is
/// kept after it ends.
///
/// Source: the `Minimum`/`Maximum` that type's entry in the "AWS resource and property types
/// reference" publishes for each member of `DurableConfig`, which the type's registry schema
/// carries as their `minimum`/`maximum`, and which are the bounds AWS Lambda states on the
/// members they are passed to — `DurableConfig$ExecutionTimeout`, "the maximum time (in seconds)
/// that a durable execution can run before timing out", `@range(min: 1, max: 31622400)`, and
/// `DurableConfig$RetentionPeriodInDays`, "the number of days to retain execution history after a
/// durable execution completes", `@range(min: 1, max: 90)`, from
/// `smithy_query(query="shape", shape="DurableConfig",
/// model_path="services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/\
/// com-amazonaws-lambda-awsgirapiservice.json")`.
///
/// The type's own `MemorySize` and `Timeout` are deliberately NOT rows of this catalogue: this
/// emulator knows no schema-stated bound for either, so a declaration outside their published
/// range is left to AWS Lambda, which refuses it against its own `@range` on the create that
/// carries it (`tests/all/lambda_declared_numeric_properties.rs` pins that reading).
pub const LAMBDA_FUNCTION_MIN_EXECUTION_TIMEOUT_SECONDS: i64 = 1;
/// See [`LAMBDA_FUNCTION_MIN_EXECUTION_TIMEOUT_SECONDS`].
pub const LAMBDA_FUNCTION_MAX_EXECUTION_TIMEOUT_SECONDS: i64 = 31_622_400;
/// See [`LAMBDA_FUNCTION_MIN_EXECUTION_TIMEOUT_SECONDS`].
pub const LAMBDA_FUNCTION_MIN_RETENTION_PERIOD_IN_DAYS: i64 = 1;
/// See [`LAMBDA_FUNCTION_MIN_EXECUTION_TIMEOUT_SECONDS`].
pub const LAMBDA_FUNCTION_MAX_RETENTION_PERIOD_IN_DAYS: i64 = 90;

/// The bounds the `AWS::Lambda::EventInvokeConfig` schema admits its `MaximumRetryAttempts` in:
/// how many times AWS Lambda retries an asynchronous invocation of the qualifier the
/// configuration is held against.
///
/// Source: the bound the owning API's own member carries, which the type's registry schema
/// carries as that property's `minimum`/`maximum` — `PutFunctionEventInvokeConfig$MaximumRetryAttempts`
/// targets `MaximumRetryAttempts`, an `Integer` with `@range(min: 0, max: 2)`
/// (`smithy_query(query="shape", shape="MaximumRetryAttempts",
/// model_path="services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/\
/// com-amazonaws-lambda-awsgirapiservice.json")`). A declaration outside it is one
/// CloudFormation refuses before any resource of the stack is touched.
pub const LAMBDA_MIN_MAXIMUM_RETRY_ATTEMPTS: i64 = 0;
/// See [`LAMBDA_MIN_MAXIMUM_RETRY_ATTEMPTS`].
pub const LAMBDA_MAX_MAXIMUM_RETRY_ATTEMPTS: i64 = 2;

/// The properties this stage knows a schema-stated numeric bound of.
///
/// Source for each row: the bound the resource type's REGISTRY SCHEMA states for the property,
/// as its entry in the "AWS resource and property types reference" publishes it. That is the
/// bound the schema validation holds a declaration to — a number outside it never reaches the
/// owning service at all — and it is stated by the TYPE even where the owning API types the
/// member as a plain number, which is why this question cannot be left to the service that
/// creates the resource.
pub const RANGED_PROPERTIES: &[RangedProperty] = &[
    // The two capped properties of an `AWS::InternetMonitor::Monitor`, each an integer the schema
    // bounds at both ends ([`INTERNETMONITOR_MIN_CITY_NETWORKS`]).
    RangedProperty {
        resource_type: crate::state::provisioner::internetmonitor_monitors::INTERNETMONITOR_MONITOR,
        property: &["MaxCityNetworksToMonitor"],
        minimum: Some(INTERNETMONITOR_MIN_CITY_NETWORKS),
        maximum: Some(INTERNETMONITOR_MAX_CITY_NETWORKS),
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::provisioner::internetmonitor_monitors::INTERNETMONITOR_MONITOR,
        property: &["TrafficPercentageToMonitor"],
        minimum: Some(INTERNETMONITOR_MIN_TRAFFIC_PERCENTAGE),
        maximum: Some(INTERNETMONITOR_MAX_TRAFFIC_PERCENTAGE),
        spelling: BoundSpelling::Whole,
    },
    // The `RuleOrder` of an `AWS::SecurityHub::AutomationRuleV2`, the priority a rule is
    // evaluated at, which the schema bounds at both ends as DECIMALS — the member being typed
    // as a number ([`SECURITYHUB_MIN_RULE_ORDER`]).
    RangedProperty {
        resource_type: crate::state::provisioner::securityhub_v2::SECURITYHUB_AUTOMATION_RULE_V2,
        property: &["RuleOrder"],
        minimum: Some(SECURITYHUB_MIN_RULE_ORDER),
        maximum: Some(SECURITYHUB_MAX_RULE_ORDER),
        spelling: BoundSpelling::Decimal,
    },
    // The `AvailabilitySlo.Target` of an `AWS::ResilienceHubV2::Policy`, a percentage the
    // schema bounds at both ends ([`RESILIENCEHUBV2_MAX_AVAILABILITY_SLO_TARGET`]), and the
    // four recovery targets of the same type, each a count of minutes the schema states a floor
    // for and no ceiling — every one of them nested one level down inside a structured
    // property.
    RangedProperty {
        resource_type: crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_POLICY,
        property: &["AvailabilitySlo", "Target"],
        minimum: Some(RESILIENCEHUBV2_MIN_AVAILABILITY_SLO_TARGET),
        maximum: Some(RESILIENCEHUBV2_MAX_AVAILABILITY_SLO_TARGET),
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_POLICY,
        property: &["MultiAz", "RtoInMinutes"],
        minimum: Some(RESILIENCEHUBV2_MIN_RECOVERY_MINUTES),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_POLICY,
        property: &["MultiAz", "RpoInMinutes"],
        minimum: Some(RESILIENCEHUBV2_MIN_RECOVERY_MINUTES),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_POLICY,
        property: &["MultiRegion", "RtoInMinutes"],
        minimum: Some(RESILIENCEHUBV2_MIN_RECOVERY_MINUTES),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_POLICY,
        property: &["MultiRegion", "RpoInMinutes"],
        minimum: Some(RESILIENCEHUBV2_MIN_RECOVERY_MINUTES),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::provisioner::resiliencehubv2::RESILIENCEHUBV2_POLICY,
        property: &["DataRecovery", "TimeBetweenBackupsInMinutes"],
        minimum: Some(RESILIENCEHUBV2_MIN_RECOVERY_MINUTES),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    // The `Priority` of an `AWS::Batch::JobQueue`, "the priority of the job queue … a higher
    // value for priority indicates a higher priority": the schema states the ceiling
    // ([`BATCH_JOB_QUEUE_MAX_PRIORITY`]) and no floor.
    RangedProperty {
        resource_type: crate::state::template::BATCH_JOB_QUEUE,
        property: &["Priority"],
        minimum: None,
        maximum: Some(BATCH_JOB_QUEUE_MAX_PRIORITY),
        spelling: BoundSpelling::Whole,
    },
    // The two bounded members of an `AWS::Batch::SchedulingPolicy`'s `FairsharePolicy`, each
    // nested one level down inside that structured property.
    RangedProperty {
        resource_type: crate::state::template::BATCH_SCHEDULING_POLICY,
        property: &["FairsharePolicy", "ComputeReservation"],
        minimum: Some(BATCH_MIN_COMPUTE_RESERVATION),
        maximum: Some(BATCH_MAX_COMPUTE_RESERVATION),
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::template::BATCH_SCHEDULING_POLICY,
        property: &["FairsharePolicy", "ShareDecaySeconds"],
        minimum: Some(BATCH_MIN_SHARE_DECAY_SECONDS),
        maximum: Some(BATCH_MAX_SHARE_DECAY_SECONDS),
        spelling: BoundSpelling::Whole,
    },
    // The two bounded members of an `AWS::ApiGateway::UsagePlan`'s `Quota`, each nested one
    // level down inside that structured property: a request count is a count, so neither the
    // limit a quota allows nor the offset subtracted from it can be negative
    // ([`APIGATEWAY_MIN_QUOTA_REQUESTS`]), and a declaration past that floor names no quota API
    // Gateway could meter a plan with.
    RangedProperty {
        resource_type: crate::state::template::APIGATEWAY_USAGE_PLAN,
        property: &["Quota", "Limit"],
        minimum: Some(APIGATEWAY_MIN_QUOTA_REQUESTS),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::template::APIGATEWAY_USAGE_PLAN,
        property: &["Quota", "Offset"],
        minimum: Some(APIGATEWAY_MIN_QUOTA_REQUESTS),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    // The four bounded members of an `AWS::IVS::EncoderConfiguration`'s `Video`, each nested
    // one level down inside that structured property: the bitrate the transcoded output is
    // generated at, the frame rate it is generated at, and the resolution it is generated in.
    RangedProperty {
        resource_type: crate::state::template::IVS_ENCODER_CONFIGURATION,
        property: &["Video", "Bitrate"],
        minimum: Some(IVS_MIN_VIDEO_BITRATE),
        maximum: Some(IVS_MAX_VIDEO_BITRATE),
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::template::IVS_ENCODER_CONFIGURATION,
        property: &["Video", "Framerate"],
        minimum: Some(IVS_MIN_VIDEO_FRAMERATE),
        maximum: Some(IVS_MAX_VIDEO_FRAMERATE),
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::template::IVS_ENCODER_CONFIGURATION,
        property: &["Video", "Height"],
        minimum: Some(IVS_MIN_VIDEO_RESOLUTION),
        maximum: Some(IVS_MAX_VIDEO_RESOLUTION),
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::template::IVS_ENCODER_CONFIGURATION,
        property: &["Video", "Width"],
        minimum: Some(IVS_MIN_VIDEO_RESOLUTION),
        maximum: Some(IVS_MAX_VIDEO_RESOLUTION),
        spelling: BoundSpelling::Whole,
    },
    // The two bounded properties of an `AWS::IVSChat::Room`: how long one message may be, and
    // how many messages a second every client of the room may send between them.
    RangedProperty {
        resource_type: crate::state::template::IVSCHAT_ROOM,
        property: &["MaximumMessageLength"],
        minimum: Some(IVSCHAT_ROOM_MIN_MESSAGE_LENGTH),
        maximum: Some(IVSCHAT_ROOM_MAX_MESSAGE_LENGTH),
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::template::IVSCHAT_ROOM,
        property: &["MaximumMessageRatePerSecond"],
        minimum: Some(IVSCHAT_ROOM_MIN_MESSAGE_RATE_PER_SECOND),
        maximum: Some(IVSCHAT_ROOM_MAX_MESSAGE_RATE_PER_SECOND),
        spelling: BoundSpelling::Whole,
    },
    // The two bounded properties of an `AWS::Kinesis::Stream`: the window its records stay
    // readable for, and how many shards the stream is opened with.
    RangedProperty {
        resource_type: crate::state::template::KINESIS_STREAM,
        property: &["RetentionPeriodHours"],
        minimum: Some(KINESIS_STREAM_MIN_RETENTION_HOURS),
        maximum: Some(KINESIS_STREAM_MAX_RETENTION_HOURS),
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::template::KINESIS_STREAM,
        property: &["ShardCount"],
        minimum: Some(KINESIS_STREAM_MIN_SHARD_COUNT),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    // The largest message an `AWS::SNS::Topic` publishes, which the topic's own schema bounds
    // at both ends.
    RangedProperty {
        resource_type: crate::state::template::SNS_TOPIC,
        property: &["MaximumMessageSize"],
        minimum: Some(SNS_TOPIC_MIN_MAXIMUM_MESSAGE_SIZE),
        maximum: Some(SNS_TOPIC_MAX_MAXIMUM_MESSAGE_SIZE),
        spelling: BoundSpelling::Whole,
    },
    // The file size an `AWS::S3Tables::Table`'s `Compaction` compacts the table towards,
    // nested one level down inside that structured property.
    RangedProperty {
        resource_type: crate::state::template::S3TABLES_TABLE,
        property: &["Compaction", "TargetFileSizeMB"],
        minimum: Some(S3TABLES_MIN_TARGET_FILE_SIZE_MB),
        maximum: Some(S3TABLES_MAX_TARGET_FILE_SIZE_MB),
        spelling: BoundSpelling::Whole,
    },
    // The two capacity figures an `AWS::DynamoDB::Table`'s `ProvisionedThroughput` states, each
    // nested one level down inside that structured property and each held to its own floor — so
    // a declaration whose two figures are both under it is refused with the two errors those two
    // bounds are.
    RangedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["ProvisionedThroughput", "ReadCapacityUnits"],
        minimum: Some(DYNAMODB_MIN_CAPACITY_UNITS),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["ProvisionedThroughput", "WriteCapacityUnits"],
        minimum: Some(DYNAMODB_MIN_CAPACITY_UNITS),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    // ...and the window that type's `PointInTimeRecoverySpecification` keeps continuous backups
    // over, nested one level down inside that structured property.
    RangedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["PointInTimeRecoverySpecification", "RecoveryPeriodInDays"],
        minimum: Some(DYNAMODB_MIN_RECOVERY_PERIOD_IN_DAYS),
        maximum: Some(DYNAMODB_MAX_RECOVERY_PERIOD_IN_DAYS),
        spelling: BoundSpelling::Whole,
    },
    // ...and the two figures its `WarmThroughput` prewarms the table for, each held to the same
    // floor a capacity figure is: an operation per second is what the table is prewarmed for, so
    // no table is prewarmed below one of them.
    RangedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["WarmThroughput", "ReadUnitsPerSecond"],
        minimum: Some(DYNAMODB_MIN_WARM_UNITS_PER_SECOND),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["WarmThroughput", "WriteUnitsPerSecond"],
        minimum: Some(DYNAMODB_MIN_WARM_UNITS_PER_SECOND),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    // ...and the two ceilings its `OnDemandThroughput` sets, each held to its own floor, on the
    // table itself and on every secondary index that states one of its own — an index's
    // throughput is the same property of the same type, so the chain steps through the list it
    // sits in and each index declared is held to the bound at its own element.
    RangedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["OnDemandThroughput", "MaxReadRequestUnits"],
        minimum: Some(DYNAMODB_MIN_ON_DEMAND_REQUEST_UNITS),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["OnDemandThroughput", "MaxWriteRequestUnits"],
        minimum: Some(DYNAMODB_MIN_ON_DEMAND_REQUEST_UNITS),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["GlobalSecondaryIndexes", "OnDemandThroughput", "MaxReadRequestUnits"],
        minimum: Some(DYNAMODB_MIN_ON_DEMAND_REQUEST_UNITS),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["GlobalSecondaryIndexes", "OnDemandThroughput", "MaxWriteRequestUnits"],
        minimum: Some(DYNAMODB_MIN_ON_DEMAND_REQUEST_UNITS),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    // ...and the provisioned pair of every secondary index that states one, held to the floor
    // the table's own pair is.
    RangedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["GlobalSecondaryIndexes", "ProvisionedThroughput", "ReadCapacityUnits"],
        minimum: Some(DYNAMODB_MIN_CAPACITY_UNITS),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: crate::state::provisioning::dynamodb_table::DYNAMODB_TABLE,
        property: &["GlobalSecondaryIndexes", "ProvisionedThroughput", "WriteCapacityUnits"],
        minimum: Some(DYNAMODB_MIN_CAPACITY_UNITS),
        maximum: None,
        spelling: BoundSpelling::Whole,
    },
    // The two numeric members of an `AWS::Lambda::Function`'s `DurableConfig`, each nested one
    // level down inside that structured property and each bounded at both ends: how long one
    // durable execution may run, and how long its history is kept afterwards
    // ([`LAMBDA_FUNCTION_MIN_EXECUTION_TIMEOUT_SECONDS`]).
    RangedProperty {
        resource_type: "AWS::Lambda::Function",
        property: &["DurableConfig", "ExecutionTimeout"],
        minimum: Some(LAMBDA_FUNCTION_MIN_EXECUTION_TIMEOUT_SECONDS),
        maximum: Some(LAMBDA_FUNCTION_MAX_EXECUTION_TIMEOUT_SECONDS),
        spelling: BoundSpelling::Whole,
    },
    RangedProperty {
        resource_type: "AWS::Lambda::Function",
        property: &["DurableConfig", "RetentionPeriodInDays"],
        minimum: Some(LAMBDA_FUNCTION_MIN_RETENTION_PERIOD_IN_DAYS),
        maximum: Some(LAMBDA_FUNCTION_MAX_RETENTION_PERIOD_IN_DAYS),
        spelling: BoundSpelling::Whole,
    },
    // How many times AWS Lambda retries an asynchronous invocation under an
    // `AWS::Lambda::EventInvokeConfig`, a property of the resource itself that the schema bounds
    // at both ends ([`LAMBDA_MIN_MAXIMUM_RETRY_ATTEMPTS`]).
    RangedProperty {
        resource_type: "AWS::Lambda::EventInvokeConfig",
        property: &["MaximumRetryAttempts"],
        minimum: Some(LAMBDA_MIN_MAXIMUM_RETRY_ATTEMPTS),
        maximum: Some(LAMBDA_MAX_MAXIMUM_RETRY_ATTEMPTS),
        spelling: BoundSpelling::Whole,
    },
];

/// Every failure a resource's numbers earn against the bounds its type's schema states
/// ([`RANGED_PROPERTIES`]): one per ROW the declaration breaks, in the order the catalogue
/// states them, and within a row the first number it REFUSES — a number the bound admits is
/// passed over, so a later one outside it is still judged; empty for a type with no row, for
/// a property the declaration does not carry, for a value that is no number, and for every
/// number the bound admits.
///
/// Each row is a condition of the schema in its own right, so a document breaking two of them is
/// refused with the two errors they are ([`super::resource_failures`] says why), which is what a
/// schema validator reports.
///
/// A row's chain of members is walked by the ONE walk of this stage that steps a property
/// document down a chain of members over every element of every list it passes through
/// ([`super::judged_at`]), so a number the schema states the bound on is judged wherever the
/// declaration states it — in a member of the elements of a list of structures as well as on the
/// document itself — and the path reported is that number's own pointer, element indices
/// included. A chain that runs into a value no member can be read off judges nothing, and so
/// does a value that is no number: neither is a number held to the bound.
pub(super) fn values_outside_their_ranges(resource: &StoredResource) -> Vec<PropertyFailure> {
    RANGED_PROPERTIES
        .iter()
        .filter(|row| row.resource_type == resource.resource_type)
        .filter_map(|row| {
            // The first number of the walk the bound REFUSES, which is the same reading the
            // length and the spelling questions of this stage take of their own rows
            // ([`super::bounded_properties`], [`super::patterned_properties`]): a value the
            // condition admits is no failure, so the walk goes on to the next one.
            let (at, reason) = super::judged_at(&resource.properties, row.property)
                .into_iter()
                .find_map(|(at, declared)| {
                    let (rejected, judged) = judged_number(declared)?;
                    let places: Vec<&str> = at.iter().map(String::as_str).collect();
                    let reason =
                        row.broken_bound(&resource.resource_type, &places, &rejected, judged)?;
                    Some((at, reason))
                })?;
            let at: Vec<&str> = at.iter().map(String::as_str).collect();
            Some(PropertyFailure {
                logical_id: resource.logical_id.clone(),
                resource_type: resource.resource_type.clone(),
                reason,
                path: member_path(&resource.logical_id, &at),
            })
        })
        .collect()
}

/// The number one declared member carries, with the text a refusal of it quotes: the value
/// itself where the declaration states a number, and the number its TEXT spells where the
/// declaration states text — the coercion a template's text form is carried through
/// ([`super::typed_properties`] is where that reading is spelled for the type question).
///
/// `None` for everything that is no number: a structure or a list (an expression this service
/// left unevaluated among them), text that spells no number, a text still carrying a DYNAMIC
/// REFERENCE — which this stage runs before the deployment resolves, so the value it stands for
/// is not known here — and a spelling that is no finite number at all.
fn judged_number(declared: &Value) -> Option<(String, f64)> {
    match declared {
        Value::Number(number) => Some((number.to_string(), number.as_f64()?)),
        Value::String(text) => {
            if crate::state::dynamic_references::carries_a_reference(text) {
                return None;
            }
            let text = text.trim();
            let judged: f64 = text.parse().ok()?;
            judged.is_finite().then(|| (text.to_string(), judged))
        }
        _ => None,
    }
}

/// How the schema validator reports a number above the `maximum` its property's schema states:
/// fixed text around the member that was judged, the number the declaration carried and the
/// ceiling it is held to.
///
/// Every variable part comes from what was judged — the member as a pointer into the resource's
/// property document ([`pointer`]), the bound the one its property is held to
/// ([`RANGED_PROPERTIES`]) and the number the declaration's own, as far as a failure of this
/// stage may say it ([`super::reported_value`]) — and the number is named, as it is for a value
/// outside its set or its pattern, because a rejected number is only actionable beside the
/// bound it had to be inside.
pub fn maximum_failure_reason(
    property: &[&str],
    value: &str,
    maximum: impl ::std::fmt::Display,
) -> String {
    format!(
        "{}: {value} is not less or equal to {maximum}",
        pointer(property)
    )
}

/// How the same validator reports a number below the `minimum` its property's schema states,
/// which is that sentence for the other end of the range.
pub fn minimum_failure_reason(
    property: &[&str],
    value: &str,
    minimum: impl ::std::fmt::Display,
) -> String {
    format!(
        "{}: {value} is not greater or equal to {minimum}",
        pointer(property)
    )
}

/// The judged member as the schema validator names it: the JSON pointer of the member inside
/// the RESOURCE's property document, which is the document that validator was handed.
///
/// That is the same chain of members the validation's own path names, under the template's
/// `/Resources/<LogicalId>/Properties` ([`member_path`]) — the sentence names where in the
/// document the number sits, the path where in the template.
fn pointer(property: &[&str]) -> String {
    format!("#/{}", property.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::json;
    use ::std::collections::BTreeMap;

    /// One declared resource of `resource_type` carrying `properties`.
    fn declared(logical_id: &str, resource_type: &str, properties: Value) -> StoredResource {
        StoredResource {
            logical_id: logical_id.to_string(),
            resource_type: resource_type.to_string(),
            physical_resource_id: format!("{logical_id}-physical"),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// The two types whose rows the table below is about.
    const JOB_QUEUE: &str = crate::state::template::BATCH_JOB_QUEUE;
    const SCHEDULING_POLICY: &str = crate::state::template::BATCH_SCHEDULING_POLICY;

    /// Which end of a row's range a declaration broke, for the row that expects a refusal.
    #[derive(Debug, Clone, Copy)]
    enum Broke {
        Maximum,
        Minimum,
    }

    /// One row of the table: the case, the type declared, its property document, and the
    /// `(member chain, end of the range, number)` the stage must report — or `None` where
    /// every judged number is one the schema admits.
    type RangeRow<'a> = (
        &'a str,
        &'a str,
        Value,
        Option<(&'a [&'a str], Broke, &'a str)>,
    );

    /// RULE: a number outside the closed range its type's schema states for the property fails
    /// the validation, quoting that number and the bound it broke at the path of the member
    /// that carries it, and a number the range admits — each published bound included — does
    /// not.
    ///
    /// The rows span what the rule generalises over: which end of the range is broken, which
    /// property and which resource type states it (properties the report that led here did not
    /// cite among them), how deep in the declaration the member sits, the form the number takes
    /// (a number, the text of one, a fraction), by how much the bound is broken (one past it
    /// and far past it), the bounds themselves, and the values this stage judges no number of
    /// at all.
    #[test]
    fn a_number_outside_its_schemas_range_fails_the_validation() {
        let rows: &[RangeRow] = &[
            (
                "a queue whose priority is one past the ceiling the schema states",
                JOB_QUEUE,
                json!({"Priority": 1001, "ComputeEnvironmentOrder": []}),
                Some((&["Priority"], Broke::Maximum, "1001")),
            ),
            (
                "a queue whose priority is far past that ceiling",
                JOB_QUEUE,
                json!({"Priority": 1_000_000}),
                Some((&["Priority"], Broke::Maximum, "1000000")),
            ),
            (
                "a queue whose priority is the TEXT of a number past that ceiling",
                JOB_QUEUE,
                json!({"Priority": "1001"}),
                Some((&["Priority"], Broke::Maximum, "1001")),
            ),
            (
                "a queue whose priority IS the ceiling",
                JOB_QUEUE,
                json!({"Priority": 1000}),
                None,
            ),
            (
                "a queue whose priority is well inside the range",
                JOB_QUEUE,
                json!({"Priority": 7}),
                None,
            ),
            (
                // The schema states no floor for this property, so a number below zero is
                // left to the service that owns the queue.
                "a queue whose priority is negative, which the schema states no floor for",
                JOB_QUEUE,
                json!({"Priority": -5}),
                None,
            ),
            (
                "a queue whose priority is an expression this service left unevaluated",
                JOB_QUEUE,
                json!({"Priority": {"Ref": "Priority"}}),
                None,
            ),
            (
                "a queue whose priority is a dynamic reference nothing has resolved yet",
                JOB_QUEUE,
                json!({"Priority": "{{resolve:ssm:/batch/priority}}"}),
                None,
            ),
            (
                "a queue whose priority is text that spells no number",
                JOB_QUEUE,
                json!({"Priority": "the highest"}),
                None,
            ),
            (
                "a queue declaring no priority at all",
                JOB_QUEUE,
                json!({"ComputeEnvironmentOrder": []}),
                None,
            ),
            (
                "a policy reserving more compute than the schema admits",
                SCHEDULING_POLICY,
                json!({"FairsharePolicy": {"ComputeReservation": 150}}),
                Some((
                    &["FairsharePolicy", "ComputeReservation"],
                    Broke::Maximum,
                    "150",
                )),
            ),
            (
                "a policy reserving one past that ceiling",
                SCHEDULING_POLICY,
                json!({"FairsharePolicy": {"ComputeReservation": 100}}),
                Some((
                    &["FairsharePolicy", "ComputeReservation"],
                    Broke::Maximum,
                    "100",
                )),
            ),
            (
                "a policy reserving exactly that ceiling",
                SCHEDULING_POLICY,
                json!({"FairsharePolicy": {"ComputeReservation": 99}}),
                None,
            ),
            (
                "a policy reserving one below the floor the schema states",
                SCHEDULING_POLICY,
                json!({"FairsharePolicy": {"ComputeReservation": -1}}),
                Some((
                    &["FairsharePolicy", "ComputeReservation"],
                    Broke::Minimum,
                    "-1",
                )),
            ),
            (
                "a policy reserving exactly that floor",
                SCHEDULING_POLICY,
                json!({"FairsharePolicy": {"ComputeReservation": 0}}),
                None,
            ),
            (
                "a policy reserving a fraction below that floor",
                SCHEDULING_POLICY,
                json!({"FairsharePolicy": {"ComputeReservation": -0.5}}),
                Some((
                    &["FairsharePolicy", "ComputeReservation"],
                    Broke::Minimum,
                    "-0.5",
                )),
            ),
            (
                // The other bounded member of the same structure, which the report that led
                // here did not cite: one past its own ceiling.
                "a policy decaying its shares over longer than the schema admits",
                SCHEDULING_POLICY,
                json!({"FairsharePolicy": {"ShareDecaySeconds": 604_801}}),
                Some((
                    &["FairsharePolicy", "ShareDecaySeconds"],
                    Broke::Maximum,
                    "604801",
                )),
            ),
            (
                "a policy decaying its shares over exactly that ceiling",
                SCHEDULING_POLICY,
                json!({"FairsharePolicy": {"ShareDecaySeconds": 604_800}}),
                None,
            ),
            (
                "a policy decaying its shares over less than the floor",
                SCHEDULING_POLICY,
                json!({"FairsharePolicy": {"ShareDecaySeconds": -60}}),
                Some((
                    &["FairsharePolicy", "ShareDecaySeconds"],
                    Broke::Minimum,
                    "-60",
                )),
            ),
            (
                // The catalogue's order decides which failure is reported when a document
                // breaks two bounds: the reservation's row comes first.
                "a policy breaking both bounds of its fair-share policy",
                SCHEDULING_POLICY,
                json!({"FairsharePolicy": {"ComputeReservation": 150,
                                           "ShareDecaySeconds": 604_801}}),
                Some((
                    &["FairsharePolicy", "ComputeReservation"],
                    Broke::Maximum,
                    "150",
                )),
            ),
            (
                "a policy whose fair-share members are all inside their ranges",
                SCHEDULING_POLICY,
                json!({"FairsharePolicy": {"ComputeReservation": 50,
                                           "ShareDecaySeconds": 60,
                                           "ShareDistribution": [
                                               {"ShareIdentifier": "A*", "WeightFactor": 1.0}
                                           ]}}),
                None,
            ),
            (
                "a policy declaring no fair-share policy at all",
                SCHEDULING_POLICY,
                json!({"QuotaSharePolicy": {"IdleResourceAssignmentStrategy": "PROPORTIONAL"}}),
                None,
            ),
            (
                "a policy whose fair-share policy is an unevaluated expression",
                SCHEDULING_POLICY,
                json!({"FairsharePolicy": {"Fn::ImportValue": "Policy"}}),
                None,
            ),
            (
                "a type this stage knows no numeric bound of",
                crate::state::template::BATCH_COMPUTE_ENVIRONMENT,
                json!({"Type": "UNMANAGED", "UnmanagedvCpus": 1_000_000}),
                None,
            ),
        ];
        for (case, resource_type, properties, reported) in rows {
            let resources = vec![declared("R", resource_type, properties.clone())];
            let failed = super::super::failure(&resources);
            let expected = reported.map(|(property, broke, value)| {
                let row = RANGED_PROPERTIES
                    .iter()
                    .find(|row| row.resource_type == *resource_type && row.property == property)
                    .expect("the table names a property the catalogue holds a row for");
                let reason = match broke {
                    Broke::Maximum => maximum_failure_reason(
                        property,
                        value,
                        row.maximum.expect("the row states a ceiling"),
                    ),
                    Broke::Minimum => minimum_failure_reason(
                        property,
                        value,
                        row.minimum.expect("the row states a floor"),
                    ),
                };
                (
                    reason,
                    format!("/Resources/R/Properties/{}", property.join("/")),
                )
            });
            assert_eq!(
                failed
                    .as_ref()
                    .map(|failure| (failure.reason.clone(), failure.path.clone())),
                expected,
                "case {case:?}: expected the failure {expected:?}, got {failed:?}"
            );
        }
    }
}
