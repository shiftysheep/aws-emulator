// SPDX-License-Identifier: CC0-1.0

//! The schemas and serializers of the shapes reached by more than one operation whose
//! timestamps are `date-time`.
//!
//! WHY THIS MODULE EXISTS. Every one of the shapes below carries at least one member
//! targeting `com.amazonaws.bedrockagentcorecontrol#DateTimestamp`, which the model marks
//! `@timestampFormat("date-time")`
//! (`smithy_query(query="shape",shape="AgentRuntime,GatewayRateLimitDetail,HarnessEndpoint",model_path="services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json")`),
//! so on this service's restJson1 wire each of them is an RFC 3339 string rather than the
//! protocol's default epoch number. `#[smithy_macros::smithy(shape = ...)]` emits no
//! `with_timestamp_format` call, so a shape that keeps the derive puts those members on the
//! wire as bare numbers; `types/date_time_wire.rs` explains that gap and carries the macros
//! that close it.
//!
//! The shapes' STRUCTURES stay declared where the generator renders them,
//! `types/shared_types.rs`, because every rendered `types/<operation>_types.rs` that holds
//! one resolves it from there — only the derive is left off them. Their schemas and codecs
//! live HERE, in a module the generator does not write, so a model refresh rewriting
//! `types/shared_types.rs` cannot take them with it.
//!
//! Both halves of the codec, from one member list: each of these shapes is a MEMBER of an
//! operation output the derive renders, and the derive emits that output's deserializer
//! unconditionally, so the member's own deserializer has to exist for the output to compile.
//! One member list produces both directions, so the two cannot disagree about a shape's
//! wire layout.
//!
//! AFTER A MODEL REFRESH. The refresh rewrites `types/shared_types.rs` from the model, which
//! puts `#[smithy_macros::smithy(shape = ...)]` back on each shape below — and the crate stops
//! building, because the derive then emits a second schema and codec for a shape this module
//! already carries one for. The repair is to take that attribute off each of these shapes
//! again (leaving the structure itself where the refresh rendered it) and to bring the member
//! lists here into agreement with the refreshed member list, member for member and in the
//! model's order. `tests/all/hand_declared_shape_members_follow_the_model.rs` reads that
//! member list off the model file, so it is what fails if a list here falls behind it.

use crate::ops::types::{AgentRuntime, GatewayRateLimitDetail, HarnessEndpoint, LimitEntry};

agentcore_schema_and_codec!(
    AgentRuntime,
    AGENT_RUNTIME_SCHEMA,
    "com.amazonaws.bedrockagentcorecontrol#AgentRuntime",
    "com.amazonaws.bedrockagentcorecontrol",
    "AgentRuntime",
    (
        M_AGENT_RUNTIME_ARN,
        agent_runtime_arn,
        "agentRuntimeArn",
        0,
        req,
        string
    ),
    (
        M_AGENT_RUNTIME_ID,
        agent_runtime_id,
        "agentRuntimeId",
        1,
        req,
        string
    ),
    (
        M_AGENT_RUNTIME_VERSION,
        agent_runtime_version,
        "agentRuntimeVersion",
        2,
        req,
        string
    ),
    (
        M_AGENT_RUNTIME_NAME,
        agent_runtime_name,
        "agentRuntimeName",
        3,
        req,
        string
    ),
    (M_DESCRIPTION, description, "description", 4, req, string),
    (
        M_LAST_UPDATED_AT,
        last_updated_at,
        "lastUpdatedAt",
        5,
        req,
        date_time
    ),
    (M_STATUS, status, "status", 6, req, string),
);

agentcore_schema_and_codec!(
    GatewayRateLimitDetail,
    GATEWAY_RATE_LIMIT_DETAIL_SCHEMA,
    "com.amazonaws.bedrockagentcorecontrol#GatewayRateLimitDetail",
    "com.amazonaws.bedrockagentcorecontrol",
    "GatewayRateLimitDetail",
    (M_RATE_LIMIT_ID, rate_limit_id, "rateLimitId", 0, req, string),
    (
        M_GATEWAY_IDENTIFIER,
        gateway_identifier,
        "gatewayIdentifier",
        1,
        req,
        string
    ),
    (M_DESCRIPTION, description, "description", 2, opt, string),
    (
        M_DIMENSION_KEYS,
        dimension_keys,
        "dimensionKeys",
        3,
        req,
        list_of_string
    ),
    (
        M_ENTRIES,
        entries,
        "entries",
        4,
        req,
        list_of_struct(LimitEntry)
    ),
    (M_STATUS, status, "status", 5, req, string),
    (M_CREATED_AT, created_at, "createdAt", 6, req, date_time),
    (M_UPDATED_AT, updated_at, "updatedAt", 7, req, date_time),
);

agentcore_schema_and_codec!(
    HarnessEndpoint,
    HARNESS_ENDPOINT_SCHEMA,
    "com.amazonaws.bedrockagentcorecontrol#HarnessEndpoint",
    "com.amazonaws.bedrockagentcorecontrol",
    "HarnessEndpoint",
    (M_HARNESS_ID, harness_id, "harnessId", 0, req, string),
    (M_HARNESS_NAME, harness_name, "harnessName", 1, req, string),
    (
        M_ENDPOINT_NAME,
        endpoint_name,
        "endpointName",
        2,
        req,
        string
    ),
    (M_ARN, arn, "arn", 3, req, string),
    (M_STATUS, status, "status", 4, req, string),
    (M_CREATED_AT, created_at, "createdAt", 5, req, date_time),
    (M_UPDATED_AT, updated_at, "updatedAt", 6, req, date_time),
    (M_LIVE_VERSION, live_version, "liveVersion", 7, opt, string),
    (
        M_TARGET_VERSION,
        target_version,
        "targetVersion",
        8,
        opt,
        string
    ),
    (M_DESCRIPTION, description, "description", 9, opt, string),
    (
        M_FAILURE_REASON,
        failure_reason,
        "failureReason",
        10,
        opt,
        string
    ),
);
