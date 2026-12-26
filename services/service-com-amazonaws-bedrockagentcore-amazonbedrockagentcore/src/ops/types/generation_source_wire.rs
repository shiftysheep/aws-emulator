// SPDX-License-Identifier: CC0-1.0

//! The schema, the serializer and the deserializer of the DATASET GENERATION shapes whose
//! timestamp members carry a format the vendored derive cannot attach.
//!
//! WHY THIS MODULE EXISTS — the same gap and the same compensation as [`super::date_time_wire`]
//! and [`super::recommendation_wire`], for the dataset-generation family.
//! `CloudWatchLogsSourceConfig$startTime` / `$endTime`,
//! `OnlineEvaluationSourceConfig$startTime` / `$endTime`,
//! `StartDatasetGenerationResponse$createdAt`, `GetDatasetGenerationResponse$createdAt` /
//! `$updatedAt` / `$completedAt` and `DatasetGenerationSummary$createdAt` / `$completedAt` each
//! carry `@timestampFormat("date-time")` on the MEMBER
//! (`smithy_query(query="closure",operation="StartDatasetGeneration",model_path="services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json")`),
//! so on this service's restJson1 wire each of those members is an RFC 3339 / ISO-8601 STRING.
//! `vendor/smithy-macros` never emits `.with_timestamp_format(..)` onto a member schema, so a
//! member the derive built expects — and writes — a bare epoch NUMBER instead.
//!
//! The two SOURCE CONFIGS are read off a request, where the dropped format is what makes the
//! codec refuse the instant the model declares: a window stated as the modelled string is
//! reported as a timestamp the service cannot parse, so the window rule behind it
//! ([`crate::state::generation_window`]) is never reached at all. They are therefore declared
//! here with the one chain call the codegen omits, and with the constraint traits the request
//! walk enforces on them, member for member as the model declares them.
//!
//! WHAT IS DELIBERATELY ABSENT, for the reasons the sibling modules state: `with_list_member(..)`
//! (read only by the XML codecs; this service's sole protocol is restJson1) and
//! `@jsonName`/`@xmlName` (no member below declares either, so each one's wire name IS its
//! Smithy member name). A `DeserializableStruct` impl is present for the two source configs,
//! which are read off a request, and absent for the two responses — an operation's `Output`
//! only has to be serializable and nothing in this emulator reads a response back.
//!
//! Each member list below is the model's, member for member: same shape ids, same wire
//! names, same order (the member index is that position), same shape types.

use ::aws_smithy_schema::serde::{
    SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer,
};
use ::aws_smithy_schema::traits::TimestampFormat;
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType, TraitMap};
use ::aws_smithy_schema_server::constraints::{
    ElementConstraintsTrait, EnumTrait, LengthTrait, PatternTrait,
};
use ::aws_smithy_schema_server::{missing_member, DeserializableStruct};
use ::std::sync::LazyLock;

use super::{
    CloudWatchLogsSourceConfig, DatasetGenerationSummary, GenerationErrorDetail,
    GetDatasetGenerationOutput, OnlineEvaluationSourceConfig, StartDatasetGenerationOutput,
};

/// The namespace every shape of this service lives in.
const NS: &str = "com.amazonaws.bedrockagentcore";

/// One member schema of a shape declared here.
const fn member(
    shape_id: &'static str,
    wire_name: &'static str,
    shape_type: ShapeType,
    index: usize,
) -> Schema {
    Schema::new_member(
        ShapeId::from_static(shape_id, NS, wire_name),
        shape_type,
        wire_name,
        index,
    )
}

/// `CloudWatchLogsSourceConfig$logGroupNames`: the list's own `@length(1..5)` and, on each
/// element, `LogGroupName`'s `@pattern` — the element constraints the walk runs at each
/// element's own path.
#[allow(non_upper_case_globals)]
static CLOUD_WATCH_LOGS_M_LOG_GROUP_NAMES_ELEM_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut m = TraitMap::new();
    m.insert(Box::new(PatternTrait::new("^[.\\-_/#A-Za-z0-9]+$")));
    m
});

/// See [`CLOUD_WATCH_LOGS_M_LOG_GROUP_NAMES_ELEM_TRAITS`].
#[allow(non_upper_case_globals)]
static CLOUD_WATCH_LOGS_M_LOG_GROUP_NAMES_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut m = TraitMap::new();
    m.insert(Box::new(LengthTrait::new(Some(1), Some(5))));
    m.insert(Box::new(ElementConstraintsTrait::new(
        &CLOUD_WATCH_LOGS_M_LOG_GROUP_NAMES_ELEM_TRAITS,
    )));
    m
});

/// `CloudWatchLogsSourceConfig$logGroupNamePrefixes`: the list's `@length(1..5)` and, on each
/// element, `LogGroupNamePrefix`'s `@length(1..512)` and `@pattern`.
#[allow(non_upper_case_globals)]
static CLOUD_WATCH_LOGS_M_LOG_GROUP_NAME_PREFIXES_ELEM_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| {
        let mut m = TraitMap::new();
        m.insert(Box::new(LengthTrait::new(Some(1), Some(512))));
        m.insert(Box::new(PatternTrait::new("^[.\\-_/#A-Za-z0-9]+$")));
        m
    });

/// See [`CLOUD_WATCH_LOGS_M_LOG_GROUP_NAME_PREFIXES_ELEM_TRAITS`].
#[allow(non_upper_case_globals)]
static CLOUD_WATCH_LOGS_M_LOG_GROUP_NAME_PREFIXES_TRAITS: LazyLock<TraitMap> =
    LazyLock::new(|| {
        let mut m = TraitMap::new();
        m.insert(Box::new(LengthTrait::new(Some(1), Some(5))));
        m.insert(Box::new(ElementConstraintsTrait::new(
            &CLOUD_WATCH_LOGS_M_LOG_GROUP_NAME_PREFIXES_ELEM_TRAITS,
        )));
        m
    });

/// `CloudWatchLogsSourceConfig$serviceNames`: the list's `@length(1..1)` and, on each element,
/// `ServiceName`'s `@length(1..256)` and `@pattern`.
#[allow(non_upper_case_globals)]
static CLOUD_WATCH_LOGS_M_SERVICE_NAMES_ELEM_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut m = TraitMap::new();
    m.insert(Box::new(LengthTrait::new(Some(1), Some(256))));
    m.insert(Box::new(PatternTrait::new("^[a-zA-Z0-9._-]+$")));
    m
});

/// See [`CLOUD_WATCH_LOGS_M_SERVICE_NAMES_ELEM_TRAITS`].
#[allow(non_upper_case_globals)]
static CLOUD_WATCH_LOGS_M_SERVICE_NAMES_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut m = TraitMap::new();
    m.insert(Box::new(LengthTrait::new(Some(1), Some(1))));
    m.insert(Box::new(ElementConstraintsTrait::new(
        &CLOUD_WATCH_LOGS_M_SERVICE_NAMES_ELEM_TRAITS,
    )));
    m
});

/// `OnlineEvaluationSourceConfig$onlineEvaluationConfigArn`: `OnlineEvaluationConfigArn`'s
/// `@pattern`.
#[allow(non_upper_case_globals)]
static ONLINE_EVALUATION_M_CONFIG_ARN_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut m = TraitMap::new();
    m.insert(Box::new(PatternTrait::new(
        "^arn:aws[a-zA-Z-]*:bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:online-evaluation-config\\/[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$",
    )));
    m
});

impl CloudWatchLogsSourceConfig {
    pub const M_LOG_GROUP_NAMES: Schema = member(
        "com.amazonaws.bedrockagentcore#CloudWatchLogsSourceConfig$logGroupNames",
        "logGroupNames",
        ShapeType::List,
        0,
    )
    .with_traits(&CLOUD_WATCH_LOGS_M_LOG_GROUP_NAMES_TRAITS);

    pub const M_LOG_GROUP_NAME_PREFIXES: Schema = member(
        "com.amazonaws.bedrockagentcore#CloudWatchLogsSourceConfig$logGroupNamePrefixes",
        "logGroupNamePrefixes",
        ShapeType::List,
        1,
    )
    .with_traits(&CLOUD_WATCH_LOGS_M_LOG_GROUP_NAME_PREFIXES_TRAITS);

    pub const M_SERVICE_NAMES: Schema = member(
        "com.amazonaws.bedrockagentcore#CloudWatchLogsSourceConfig$serviceNames",
        "serviceNames",
        ShapeType::List,
        2,
    )
    .with_traits(&CLOUD_WATCH_LOGS_M_SERVICE_NAMES_TRAITS);

    /// Carries `@timestampFormat("date-time")`, hence the format the derive cannot attach —
    /// which on this INPUT shape is what lets the codec READ the instant the model declares.
    pub const M_START_TIME: Schema = member(
        "com.amazonaws.bedrockagentcore#CloudWatchLogsSourceConfig$startTime",
        "startTime",
        ShapeType::Timestamp,
        3,
    )
    .with_timestamp_format(TimestampFormat::DateTime);

    /// See [`Self::M_START_TIME`].
    pub const M_END_TIME: Schema = member(
        "com.amazonaws.bedrockagentcore#CloudWatchLogsSourceConfig$endTime",
        "endTime",
        ShapeType::Timestamp,
        4,
    )
    .with_timestamp_format(TimestampFormat::DateTime);

    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.bedrockagentcore#CloudWatchLogsSourceConfig",
            NS,
            "CloudWatchLogsSourceConfig",
        ),
        ShapeType::Structure,
        &[
            &Self::M_LOG_GROUP_NAMES,
            &Self::M_LOG_GROUP_NAME_PREFIXES,
            &Self::M_SERVICE_NAMES,
            &Self::M_START_TIME,
            &Self::M_END_TIME,
        ],
    );
}

pub static CLOUD_WATCH_LOGS_SOURCE_CONFIG_SCHEMA: &Schema = &CloudWatchLogsSourceConfig::SCHEMA;

impl SerializableStruct for CloudWatchLogsSourceConfig {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        if let Some(log_group_names) = self.log_group_names.as_ref() {
            s.write_list(&Self::M_LOG_GROUP_NAMES, &|entries| {
                for entry in log_group_names {
                    entries.write_string(&Self::M_LOG_GROUP_NAMES, entry.as_str())?;
                }
                Ok(())
            })?;
        }
        if let Some(prefixes) = self.log_group_name_prefixes.as_ref() {
            s.write_list(&Self::M_LOG_GROUP_NAME_PREFIXES, &|entries| {
                for entry in prefixes {
                    entries.write_string(&Self::M_LOG_GROUP_NAME_PREFIXES, entry.as_str())?;
                }
                Ok(())
            })?;
        }
        s.write_list(&Self::M_SERVICE_NAMES, &|entries| {
            for entry in &self.service_names {
                entries.write_string(&Self::M_SERVICE_NAMES, entry.as_str())?;
            }
            Ok(())
        })?;
        if let Some(start_time) = self.start_time.as_ref() {
            s.write_timestamp(&Self::M_START_TIME, start_time)?;
        }
        if let Some(end_time) = self.end_time.as_ref() {
            s.write_timestamp(&Self::M_END_TIME, end_time)?;
        }
        Ok(())
    }
}

impl DeserializableStruct for CloudWatchLogsSourceConfig {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        let mut log_group_names = None;
        let mut log_group_name_prefixes = None;
        let mut service_names = None;
        let mut start_time = None;
        let mut end_time = None;
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => {
                    let mut entries: Vec<String> = Vec::new();
                    d.read_list(member, &mut |entry| {
                        entries.push(entry.read_string(member)?);
                        Ok(())
                    })?;
                    log_group_names = Some(entries);
                }
                Some(1) => {
                    let mut entries: Vec<String> = Vec::new();
                    d.read_list(member, &mut |entry| {
                        entries.push(entry.read_string(member)?);
                        Ok(())
                    })?;
                    log_group_name_prefixes = Some(entries);
                }
                Some(2) => {
                    let mut entries: Vec<String> = Vec::new();
                    d.read_list(member, &mut |entry| {
                        entries.push(entry.read_string(member)?);
                        Ok(())
                    })?;
                    service_names = Some(entries);
                }
                Some(3) => start_time = Some(d.read_timestamp(member)?),
                Some(4) => end_time = Some(d.read_timestamp(member)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(Self {
            log_group_names,
            log_group_name_prefixes,
            service_names: service_names.ok_or_else(|| missing_member("serviceNames"))?,
            start_time,
            end_time,
        })
    }
}

impl OnlineEvaluationSourceConfig {
    pub const M_ONLINE_EVALUATION_CONFIG_ARN: Schema = member(
        "com.amazonaws.bedrockagentcore#OnlineEvaluationSourceConfig$onlineEvaluationConfigArn",
        "onlineEvaluationConfigArn",
        ShapeType::String,
        0,
    )
    .with_traits(&ONLINE_EVALUATION_M_CONFIG_ARN_TRAITS);

    /// Carries `@timestampFormat("date-time")`, hence the format the derive cannot attach.
    pub const M_START_TIME: Schema = member(
        "com.amazonaws.bedrockagentcore#OnlineEvaluationSourceConfig$startTime",
        "startTime",
        ShapeType::Timestamp,
        1,
    )
    .with_timestamp_format(TimestampFormat::DateTime);

    /// See [`Self::M_START_TIME`].
    pub const M_END_TIME: Schema = member(
        "com.amazonaws.bedrockagentcore#OnlineEvaluationSourceConfig$endTime",
        "endTime",
        ShapeType::Timestamp,
        2,
    )
    .with_timestamp_format(TimestampFormat::DateTime);

    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.bedrockagentcore#OnlineEvaluationSourceConfig",
            NS,
            "OnlineEvaluationSourceConfig",
        ),
        ShapeType::Structure,
        &[
            &Self::M_ONLINE_EVALUATION_CONFIG_ARN,
            &Self::M_START_TIME,
            &Self::M_END_TIME,
        ],
    );
}

pub static ONLINE_EVALUATION_SOURCE_CONFIG_SCHEMA: &Schema =
    &OnlineEvaluationSourceConfig::SCHEMA;

impl SerializableStruct for OnlineEvaluationSourceConfig {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(
            &Self::M_ONLINE_EVALUATION_CONFIG_ARN,
            self.online_evaluation_config_arn.as_str(),
        )?;
        if let Some(start_time) = self.start_time.as_ref() {
            s.write_timestamp(&Self::M_START_TIME, start_time)?;
        }
        if let Some(end_time) = self.end_time.as_ref() {
            s.write_timestamp(&Self::M_END_TIME, end_time)?;
        }
        Ok(())
    }
}

impl DeserializableStruct for OnlineEvaluationSourceConfig {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        let mut online_evaluation_config_arn = None;
        let mut start_time = None;
        let mut end_time = None;
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => {
                    online_evaluation_config_arn =
                        Some(d.read_string(&Self::M_ONLINE_EVALUATION_CONFIG_ARN)?);
                }
                Some(1) => start_time = Some(d.read_timestamp(member)?),
                Some(2) => end_time = Some(d.read_timestamp(member)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(Self {
            online_evaluation_config_arn: online_evaluation_config_arn
                .ok_or_else(|| missing_member("onlineEvaluationConfigArn"))?,
            start_time,
            end_time,
        })
    }
}

impl StartDatasetGenerationOutput {
    pub const M_GENERATION_ID: Schema = member(
        "com.amazonaws.bedrockagentcore#StartDatasetGenerationResponse$generationId",
        "generationId",
        ShapeType::String,
        0,
    );

    pub const M_NAME: Schema = member(
        "com.amazonaws.bedrockagentcore#StartDatasetGenerationResponse$name",
        "name",
        ShapeType::String,
        1,
    );

    pub const M_DATASET_ID: Schema = member(
        "com.amazonaws.bedrockagentcore#StartDatasetGenerationResponse$datasetId",
        "datasetId",
        ShapeType::String,
        2,
    );

    pub const M_STATUS: Schema = member(
        "com.amazonaws.bedrockagentcore#StartDatasetGenerationResponse$status",
        "status",
        ShapeType::String,
        3,
    );

    /// Carries `@timestampFormat("date-time")`, hence the format the derive cannot attach.
    pub const M_CREATED_AT: Schema = member(
        "com.amazonaws.bedrockagentcore#StartDatasetGenerationResponse$createdAt",
        "createdAt",
        ShapeType::Timestamp,
        4,
    )
    .with_timestamp_format(TimestampFormat::DateTime);

    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.bedrockagentcore#StartDatasetGenerationResponse",
            NS,
            "StartDatasetGenerationResponse",
        ),
        ShapeType::Structure,
        &[
            &Self::M_GENERATION_ID,
            &Self::M_NAME,
            &Self::M_DATASET_ID,
            &Self::M_STATUS,
            &Self::M_CREATED_AT,
        ],
    );
}

pub static START_DATASET_GENERATION_OUTPUT_SCHEMA: &Schema = &StartDatasetGenerationOutput::SCHEMA;

impl SerializableStruct for StartDatasetGenerationOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&Self::M_GENERATION_ID, self.generation_id.as_str())?;
        s.write_string(&Self::M_NAME, self.name.as_str())?;
        s.write_string(&Self::M_DATASET_ID, self.dataset_id.as_str())?;
        s.write_string(&Self::M_STATUS, self.status.as_str())?;
        s.write_timestamp(&Self::M_CREATED_AT, &self.created_at)?;
        Ok(())
    }
}

/// `GetDatasetGenerationResponse$errorDetails`: the list's own `@length(max 10)`.
#[allow(non_upper_case_globals)]
static GET_DATASET_GENERATION_M_ERROR_DETAILS_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut m = TraitMap::new();
    m.insert(Box::new(LengthTrait::new(None, Some(10))));
    m
});

/// `GetDatasetGenerationResponse$scenarioType`: `ScenarioType`'s value set.
#[allow(non_upper_case_globals)]
static GET_DATASET_GENERATION_M_SCENARIO_TYPE_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut m = TraitMap::new();
    m.insert(Box::new(EnumTrait::new(&["FIXED", "DYNAMIC"])));
    m
});

impl GetDatasetGenerationOutput {
    pub const M_GENERATION_ID: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$generationId",
        "generationId",
        ShapeType::String,
        0,
    );

    pub const M_NAME: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$name",
        "name",
        ShapeType::String,
        1,
    );

    pub const M_DESCRIPTION: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$description",
        "description",
        ShapeType::String,
        2,
    );

    pub const M_DATASET_ID: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$datasetId",
        "datasetId",
        ShapeType::String,
        3,
    );

    pub const M_SCENARIO_TYPE: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$scenarioType",
        "scenarioType",
        ShapeType::String,
        4,
    )
    .with_traits(&GET_DATASET_GENERATION_M_SCENARIO_TYPE_TRAITS);

    pub const M_STATUS: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$status",
        "status",
        ShapeType::String,
        5,
    );

    pub const M_FAILURE_REASON: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$failureReason",
        "failureReason",
        ShapeType::String,
        6,
    );

    /// Carries `@timestampFormat("date-time")`, hence the format the derive cannot attach.
    pub const M_CREATED_AT: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$createdAt",
        "createdAt",
        ShapeType::Timestamp,
        7,
    )
    .with_timestamp_format(TimestampFormat::DateTime);

    /// See [`Self::M_CREATED_AT`].
    pub const M_UPDATED_AT: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$updatedAt",
        "updatedAt",
        ShapeType::Timestamp,
        8,
    )
    .with_timestamp_format(TimestampFormat::DateTime);

    /// See [`Self::M_CREATED_AT`].
    pub const M_COMPLETED_AT: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$completedAt",
        "completedAt",
        ShapeType::Timestamp,
        9,
    )
    .with_timestamp_format(TimestampFormat::DateTime);

    pub const M_SOURCE: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$source",
        "source",
        ShapeType::Union,
        10,
    );

    pub const M_GENERATION_RESULTS: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$generationResults",
        "generationResults",
        ShapeType::Structure,
        11,
    );

    pub const M_REDACTION_SUMMARY: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$redactionSummary",
        "redactionSummary",
        ShapeType::Structure,
        12,
    );

    pub const M_ERROR_DETAILS: Schema = member(
        "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse$errorDetails",
        "errorDetails",
        ShapeType::List,
        13,
    )
    .with_traits(&GET_DATASET_GENERATION_M_ERROR_DETAILS_TRAITS);

    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.bedrockagentcore#GetDatasetGenerationResponse",
            NS,
            "GetDatasetGenerationResponse",
        ),
        ShapeType::Structure,
        &[
            &Self::M_GENERATION_ID,
            &Self::M_NAME,
            &Self::M_DESCRIPTION,
            &Self::M_DATASET_ID,
            &Self::M_SCENARIO_TYPE,
            &Self::M_STATUS,
            &Self::M_FAILURE_REASON,
            &Self::M_CREATED_AT,
            &Self::M_UPDATED_AT,
            &Self::M_COMPLETED_AT,
            &Self::M_SOURCE,
            &Self::M_GENERATION_RESULTS,
            &Self::M_REDACTION_SUMMARY,
            &Self::M_ERROR_DETAILS,
        ],
    );
}

pub static GET_DATASET_GENERATION_OUTPUT_SCHEMA: &Schema = &GetDatasetGenerationOutput::SCHEMA;

impl SerializableStruct for GetDatasetGenerationOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&Self::M_GENERATION_ID, self.generation_id.as_str())?;
        s.write_string(&Self::M_NAME, self.name.as_str())?;
        if let Some(description) = self.description.as_ref() {
            s.write_string(&Self::M_DESCRIPTION, description.as_str())?;
        }
        s.write_string(&Self::M_DATASET_ID, self.dataset_id.as_str())?;
        s.write_string(&Self::M_SCENARIO_TYPE, self.scenario_type.as_str())?;
        s.write_string(&Self::M_STATUS, self.status.as_str())?;
        if let Some(failure_reason) = self.failure_reason.as_ref() {
            s.write_string(&Self::M_FAILURE_REASON, failure_reason.as_str())?;
        }
        s.write_timestamp(&Self::M_CREATED_AT, &self.created_at)?;
        if let Some(updated_at) = self.updated_at.as_ref() {
            s.write_timestamp(&Self::M_UPDATED_AT, updated_at)?;
        }
        if let Some(completed_at) = self.completed_at.as_ref() {
            s.write_timestamp(&Self::M_COMPLETED_AT, completed_at)?;
        }
        if let Some(source) = self.source.as_ref() {
            s.write_struct(&Self::M_SOURCE, source)?;
        }
        if let Some(generation_results) = self.generation_results.as_ref() {
            s.write_struct(&Self::M_GENERATION_RESULTS, generation_results)?;
        }
        if let Some(redaction_summary) = self.redaction_summary.as_ref() {
            s.write_struct(&Self::M_REDACTION_SUMMARY, redaction_summary)?;
        }
        if let Some(error_details) = self.error_details.as_ref() {
            s.write_list(&Self::M_ERROR_DETAILS, &|entries| {
                for entry in error_details {
                    entries.write_struct(&GenerationErrorDetail::SCHEMA, entry)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

/// `DatasetGenerationSummary$scenarioType`: `ScenarioType`'s value set, as the sibling response
/// declares it.
#[allow(non_upper_case_globals)]
static DATASET_GENERATION_SUMMARY_M_SCENARIO_TYPE_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut m = TraitMap::new();
    m.insert(Box::new(EnumTrait::new(&["FIXED", "DYNAMIC"])));
    m
});

impl DatasetGenerationSummary {
    pub const M_GENERATION_ID: Schema = member(
        "com.amazonaws.bedrockagentcore#DatasetGenerationSummary$generationId",
        "generationId",
        ShapeType::String,
        0,
    );

    pub const M_DATASET_ID: Schema = member(
        "com.amazonaws.bedrockagentcore#DatasetGenerationSummary$datasetId",
        "datasetId",
        ShapeType::String,
        1,
    );

    pub const M_NAME: Schema = member(
        "com.amazonaws.bedrockagentcore#DatasetGenerationSummary$name",
        "name",
        ShapeType::String,
        2,
    );

    pub const M_DESCRIPTION: Schema = member(
        "com.amazonaws.bedrockagentcore#DatasetGenerationSummary$description",
        "description",
        ShapeType::String,
        3,
    );

    pub const M_SCENARIO_TYPE: Schema = member(
        "com.amazonaws.bedrockagentcore#DatasetGenerationSummary$scenarioType",
        "scenarioType",
        ShapeType::String,
        4,
    )
    .with_traits(&DATASET_GENERATION_SUMMARY_M_SCENARIO_TYPE_TRAITS);

    pub const M_STATUS: Schema = member(
        "com.amazonaws.bedrockagentcore#DatasetGenerationSummary$status",
        "status",
        ShapeType::String,
        5,
    );

    /// Carries `@timestampFormat("date-time")`, hence the format the derive cannot attach.
    pub const M_CREATED_AT: Schema = member(
        "com.amazonaws.bedrockagentcore#DatasetGenerationSummary$createdAt",
        "createdAt",
        ShapeType::Timestamp,
        6,
    )
    .with_timestamp_format(TimestampFormat::DateTime);

    /// See [`Self::M_CREATED_AT`].
    pub const M_COMPLETED_AT: Schema = member(
        "com.amazonaws.bedrockagentcore#DatasetGenerationSummary$completedAt",
        "completedAt",
        ShapeType::Timestamp,
        7,
    )
    .with_timestamp_format(TimestampFormat::DateTime);

    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.bedrockagentcore#DatasetGenerationSummary",
            NS,
            "DatasetGenerationSummary",
        ),
        ShapeType::Structure,
        &[
            &Self::M_GENERATION_ID,
            &Self::M_DATASET_ID,
            &Self::M_NAME,
            &Self::M_DESCRIPTION,
            &Self::M_SCENARIO_TYPE,
            &Self::M_STATUS,
            &Self::M_CREATED_AT,
            &Self::M_COMPLETED_AT,
        ],
    );
}

pub static DATASET_GENERATION_SUMMARY_SCHEMA: &Schema = &DatasetGenerationSummary::SCHEMA;

impl SerializableStruct for DatasetGenerationSummary {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&Self::M_GENERATION_ID, self.generation_id.as_str())?;
        s.write_string(&Self::M_DATASET_ID, self.dataset_id.as_str())?;
        s.write_string(&Self::M_NAME, self.name.as_str())?;
        if let Some(description) = self.description.as_ref() {
            s.write_string(&Self::M_DESCRIPTION, description.as_str())?;
        }
        s.write_string(&Self::M_SCENARIO_TYPE, self.scenario_type.as_str())?;
        s.write_string(&Self::M_STATUS, self.status.as_str())?;
        s.write_timestamp(&Self::M_CREATED_AT, &self.created_at)?;
        if let Some(completed_at) = self.completed_at.as_ref() {
            s.write_timestamp(&Self::M_COMPLETED_AT, completed_at)?;
        }
        Ok(())
    }
}

/// Present because the listing's response holds a LIST of this shape, and the derive the
/// response itself keeps requires every element type to be readable as well as writable; nothing
/// in this emulator reads a response back.
impl DeserializableStruct for DatasetGenerationSummary {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        let mut generation_id = None;
        let mut dataset_id = None;
        let mut name = None;
        let mut description = None;
        let mut scenario_type = None;
        let mut status = None;
        let mut created_at = None;
        let mut completed_at = None;
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => generation_id = Some(d.read_string(&Self::M_GENERATION_ID)?),
                Some(1) => dataset_id = Some(d.read_string(&Self::M_DATASET_ID)?),
                Some(2) => name = Some(d.read_string(&Self::M_NAME)?),
                Some(3) => description = Some(d.read_string(&Self::M_DESCRIPTION)?),
                Some(4) => scenario_type = Some(d.read_string(&Self::M_SCENARIO_TYPE)?),
                Some(5) => status = Some(d.read_string(&Self::M_STATUS)?),
                Some(6) => created_at = Some(d.read_timestamp(&Self::M_CREATED_AT)?),
                Some(7) => completed_at = Some(d.read_timestamp(&Self::M_COMPLETED_AT)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(Self {
            generation_id: generation_id.ok_or_else(|| missing_member("generationId"))?,
            dataset_id: dataset_id.ok_or_else(|| missing_member("datasetId"))?,
            name: name.ok_or_else(|| missing_member("name"))?,
            description,
            scenario_type: scenario_type.ok_or_else(|| missing_member("scenarioType"))?,
            status: status.ok_or_else(|| missing_member("status"))?,
            created_at: created_at.ok_or_else(|| missing_member("createdAt"))?,
            completed_at,
        })
    }
}
