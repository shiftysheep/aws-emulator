# Local additions to the Smithy model snapshot

`com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json` in this directory
is a snapshot of the published Amazon Bedrock control-plane model and is kept
EXACTLY as shipped: it is a third-party artefact consumed at build time by
`#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of
the crate's source and lost on the next refresh.

One member of the service is enforced more narrowly in the snapshot than the
service enforces it. It is declared in this crate's own source instead, from the
small overlay model `local-additions.json` beside the snapshot, so the
declaration is generated the same way every modelled shape is — one member list,
one set of constraint traits, no hand-written schema or serializer. The same
mechanism is used by
`services/service-com-amazonaws-xray-awsxray` (`smithy-model/local-additions.json`
+ `src/ops/types/update_trace_segment_destination_types.rs`), by
`services/service-com-amazonaws-ecrpublic-spencerfrontendservice` and by
`services/service-com-amazonaws-connectcampaigns-amazonconnectcampaignservice`,
whose overlay restates an operation input whose enforced constraint is not the
published one.

## `EvaluationDatasetMetricConfig$taskType`

- **What AWS does**: the member is validated against `EvaluationTaskType`'s value
  set for a MODEL evaluation job only. The member itself says so — "this applies
  only to model evaluation jobs and is ignored for knowledge base evaluation
  jobs" — and a knowledge-base (RAG) evaluation job naming a task type outside
  that set is admitted past shape validation and decided on the rest of the
  request.
- **What the snapshot declares**: `com.amazonaws.bedrock#EvaluationTaskType` as a
  string carrying `@enum`, so the boundary walk refuses EVERY value outside the
  set — whatever the job is evaluating — and no knowledge-base evaluation job
  carrying another task type can be created at all.
- **Where it is declared**: `src/ops/types/evaluation_task_type.rs`, which
  declares `EvaluationDatasetMetricConfig` from the overlay so the member schema
  the boundary walk reads carries the shape's `@length` and `@pattern` and no
  value set. WHERE the set is then enforced is
  `src/state/evaluation_job_input.rs`, beside the rest of the input rules
  `CreateEvaluationJob` enforces itself: a model evaluation's task type is held
  to it and a knowledge-base evaluation's is not.
- **What else is in the overlay**: only the shapes that structure's own members
  target, and only as much of each as codegen reads — the constrained string the
  task type is, the metric-name list with its element string, and the nested
  dataset structure's KIND, whose own members codegen does not read here because
  the Rust type's declaration (generated from the snapshot) carries them.

`tests/all/evaluation_job_customer_key.rs` pins the behaviour on the wire: a
knowledge-base job carries a task type outside the set and is served, a model
evaluation naming the same one is refused stating that set, and the task type an
accepted job carried is the one its own read reports. Where the set is enforced
is pinned beside it by the unit tests of `src/state/evaluation_job_input.rs`. If
the snapshot is ever refreshed with a model that validates the member per
application type, the local declaration should give way to the modelled shape.
