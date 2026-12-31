// SPDX-License-Identifier: CC0-1.0

//! The extraction health a memory and each of its strategies report, and the schemas and
//! codecs the two memory shapes need because of it.
//!
//! WHY THIS MODULE EXISTS. Every recorded answer that carries a `Memory` carries
//! `extractionHealth` on the memory and on each element of `strategies`: a structure whose
//! `failedMemoryExtractionJobCount` is how many of that memory's — or that strategy's —
//! extraction jobs have failed, `0` while none has. The on-disk model declares no such
//! member on `Memory` or on `MemoryStrategy`
//! (`smithy_query(query="shape",shape="Memory,MemoryStrategy",model_path="services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json")`),
//! and `#[smithy_macros::smithy(shape = ...)]` refuses a field that corresponds to no member
//! of the shape it names — so neither shape can keep the derive once it reports the member,
//! and the structure the member targets is declared nowhere the model is read from.
//!
//! Both memory shapes therefore take their schema and codec from
//! [`agentcore_schema_and_codec!`] here, with the member list the model declares, member for
//! member, plus the recorded one LAST under the `recorded(…)` member kind
//! `types/date_time_wire.rs` provides: its shape id — and the shape id of
//! [`ExtractionHealth`] itself — sits in a namespace of its own
//! (`com.amazonaws.bedrockagentcorecontrol.recorded`), where it can neither claim to be
//! modelled nor collide with a member the model may declare later. The two structures
//! themselves stay declared exactly once, in `types/shared_types.rs` beside the modelled
//! shapes they reach.
//!
//! The count is not a rendering: it is read off the memory record the store holds
//! (`crate::state::MemoryRecord`), so every operation that reports a `Memory` reports the
//! same failures, and a strategy reports its own.
//!
//! AFTER A MODEL REFRESH. The refresh rewrites `types/shared_types.rs` from the model, so
//! both structures come back with the derive on them and WITHOUT the `extraction_health`
//! field the model declares no member for. The repair is to take that attribute off both
//! shapes again and to restore that field on each, last, beside the modelled ones.
//! `tests/all/hand_declared_shape_members_follow_the_model.rs` reads the model's member list
//! off the model file and asserts the member reported beyond it is exactly this one — and
//! fails naming the repair if the model ever declares it itself, which is when these
//! declarations should give way to the derive again.

use crate::ops::types::{
    IndexedKey, Memory, MemoryRecordSchema, MemoryStrategy, NamespaceKeyEntry,
    StrategyConfiguration, StreamDeliveryResources,
};

/// How healthy the extraction behind a memory — or behind one of its strategies — is: the
/// number of extraction jobs that failed, which is `0` for a memory nothing has failed for.
///
/// A structure the model does not declare at all (see this module's note), so its wire form
/// is this module's: one member, `failedMemoryExtractionJobCount`, always reported, because
/// a client reading extraction health has to be able to tell "healthy, zero failures" from
/// "the service reported no health at all".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtractionHealth {
    pub failed_memory_extraction_job_count: i32,
}

agentcore_schema_and_codec!(
    ExtractionHealth,
    EXTRACTION_HEALTH_SCHEMA,
    "com.amazonaws.bedrockagentcorecontrol.recorded#ExtractionHealth",
    "com.amazonaws.bedrockagentcorecontrol.recorded",
    "ExtractionHealth",
    (
        M_FAILED_MEMORY_EXTRACTION_JOB_COUNT,
        failed_memory_extraction_job_count,
        "failedMemoryExtractionJobCount",
        0,
        req,
        integer
    ),
);

agentcore_schema_and_codec!(
    Memory,
    MEMORY_SCHEMA,
    "com.amazonaws.bedrockagentcorecontrol#Memory",
    "com.amazonaws.bedrockagentcorecontrol",
    "Memory",
    (M_ARN, arn, "arn", 0, req, string),
    (M_ID, id, "id", 1, req, string),
    (M_NAME, name, "name", 2, req, string),
    (M_DESCRIPTION, description, "description", 3, opt, string),
    (
        M_ENCRYPTION_KEY_ARN,
        encryption_key_arn,
        "encryptionKeyArn",
        4,
        opt,
        string
    ),
    (
        M_MEMORY_EXECUTION_ROLE_ARN,
        memory_execution_role_arn,
        "memoryExecutionRoleArn",
        5,
        opt,
        string
    ),
    (
        M_EVENT_EXPIRY_DURATION,
        event_expiry_duration,
        "eventExpiryDuration",
        6,
        req,
        integer
    ),
    (M_STATUS, status, "status", 7, req, string),
    (
        M_FAILURE_REASON,
        failure_reason,
        "failureReason",
        8,
        opt,
        string
    ),
    (M_CREATED_AT, created_at, "createdAt", 9, req, timestamp),
    (M_UPDATED_AT, updated_at, "updatedAt", 10, req, timestamp),
    (
        M_STRATEGIES,
        strategies,
        "strategies",
        11,
        opt,
        list_of_struct(MemoryStrategy)
    ),
    (
        M_INDEXED_KEYS,
        indexed_keys,
        "indexedKeys",
        12,
        opt,
        list_of_struct(IndexedKey)
    ),
    (
        M_NAMESPACE_KEYS,
        namespace_keys,
        "namespaceKeys",
        13,
        opt,
        list_of_struct(NamespaceKeyEntry)
    ),
    (
        M_STREAM_DELIVERY_RESOURCES,
        stream_delivery_resources,
        "streamDeliveryResources",
        14,
        opt,
        struct_of(StreamDeliveryResources)
    ),
    (
        M_MANAGED_BY_RESOURCE_ARN,
        managed_by_resource_arn,
        "managedByResourceArn",
        15,
        opt,
        string
    ),
    (
        M_EXTRACTION_HEALTH,
        extraction_health,
        "extractionHealth",
        16,
        opt,
        recorded(
            "com.amazonaws.bedrockagentcorecontrol.recorded",
            struct_of(ExtractionHealth)
        )
    ),
);

agentcore_schema_and_codec!(
    MemoryStrategy,
    MEMORY_STRATEGY_SCHEMA,
    "com.amazonaws.bedrockagentcorecontrol#MemoryStrategy",
    "com.amazonaws.bedrockagentcorecontrol",
    "MemoryStrategy",
    (M_STRATEGY_ID, strategy_id, "strategyId", 0, req, string),
    (M_NAME, name, "name", 1, req, string),
    (M_DESCRIPTION, description, "description", 2, opt, string),
    (
        M_CONFIGURATION,
        configuration,
        "configuration",
        3,
        opt,
        struct_of(StrategyConfiguration)
    ),
    (M_TYPE, r#type, "type", 4, req, string),
    (
        M_NAMESPACES,
        namespaces,
        "namespaces",
        5,
        req,
        list_of_string
    ),
    (
        M_NAMESPACE_TEMPLATES,
        namespace_templates,
        "namespaceTemplates",
        6,
        req,
        list_of_string
    ),
    (M_CREATED_AT, created_at, "createdAt", 7, opt, timestamp),
    (M_UPDATED_AT, updated_at, "updatedAt", 8, opt, timestamp),
    (M_STATUS, status, "status", 9, opt, string),
    (
        M_MEMORY_RECORD_SCHEMA,
        memory_record_schema,
        "memoryRecordSchema",
        10,
        opt,
        struct_of(MemoryRecordSchema)
    ),
    (
        M_RECORD_EXPIRY_DURATION_DAYS,
        record_expiry_duration_days,
        "recordExpiryDurationDays",
        11,
        opt,
        integer
    ),
    (
        M_EXTRACTION_HEALTH,
        extraction_health,
        "extractionHealth",
        12,
        opt,
        recorded(
            "com.amazonaws.bedrockagentcorecontrol.recorded",
            struct_of(ExtractionHealth)
        )
    ),
);
