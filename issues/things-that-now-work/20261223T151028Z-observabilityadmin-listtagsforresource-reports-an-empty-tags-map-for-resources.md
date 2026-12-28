Issue-Source: trace-sweep-divergence
Issue-Trace: observabilityadmin-telemetry-pipeline-workflow
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: observabilityadmin-telemetry-pipeline-workflow observabilityadmin-telemetry-rule-lifecycle
Issue-Shape-Id: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Key: observabilityadmin|ListTagsForResource|2xx->2xx|$.Tags.aws:tag:domain
Issue-Key: observabilityadmin|ListTagsForResource|2xx->2xx|$.Tags.purpose
Issue-Key: observabilityadmin|ListTagsForResource|2xx->2xx|$.Tags.env
Issue-Key: observabilityadmin|ListTagsForResource|2xx->2xx|$.Tags.owner
Issue-Finder-Service: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Trace-Services: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Commit: c80d007e109d8e5ff6aae9d5550ee7a5d30915d6

# ListTagsForResource reports an empty Tags map for resources that carry tags

> _Note: this issue was identified against the code base at commit `c80d007e109d8e5ff6aae9d5550ee7a5d30915d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Four replayed ListTagsForResource reads of a telemetry pipeline and a telemetry rule answer HTTP 200 with an EMPTY `Tags` map, where the recording reports the tags the resource holds at that point in the sequence. The shared fault is that this service's tagging WRITE path never reaches the record ListTagsForResource reads: `TagResource` and `UntagResource` are still scaffold stubs that answer 501 (`services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/ops/tag_resource.rs:192`, `.../src/ops/untag_resource.rs:189`), so no tag a caller applies or removes after a create is ever stored, and every subsequent listing of that resource reports a resource with no tags. The read side itself is wired correctly (`.../src/ops/list_tags_for_resource.rs:168-173` -> `crate::state::tagging::resource_tags`, which answers `StoredTelemetryPipeline::tags` / `StoredTelemetryRule::tags`), and both creates DO persist their `Tags` input (`create_telemetry_pipeline.rs:275`, `create_telemetry_rule.rs:251`) — what is missing is the mutation of that same map by the tagging writes, so the listing has nothing to report. Fixing the two stubs to mutate the stored tag map (add/overwrite by key for TagResource, remove by key for UntagResource, both resolving the ARN through the one `crate::state::tagging` resolution the read already uses) is what makes these four reads answer. The 501 stubs have their own stub-owned issues; this issue is the READ divergence the replay reports, which those issues do not carry a replay key for.

Cause 1 of 4 — fixture `observabilityadmin-telemetry-pipeline-workflow`, step `task#7`: a tag listing of the created telemetry pipeline. AWS: ListTagsForResource returns the resource's current tag set; Smithy: ListTagsForResource.output `Tags` -> TagMapOutput is **required** ("The list of tags associated with the telemetry rule resource"), and TagResource's documented job is to attach the submitted `Tags` (TagMapInput, required, @length 1..50) to the resource `ResourceARN` names, so a listing after a successful tag write reports those keys. Emulator: 200 with `{}` — both expected keys (`aws:tag:domain`, `purpose` in the recording) are absent. Why: a client that tags a pipeline and then reads its tags back sees an untagged resource, so tag-driven inventory, cost allocation and conditional automation all conclude the tags were never applied. Fix: the tagging write handlers (`ops/tag_resource.rs`, `ops/untag_resource.rs`) and the tag map they must mutate in `state/tagging.rs`; the read handler needs no change.

Cause 2 of 4 — fixture `observabilityadmin-telemetry-pipeline-workflow`, step `task#10`: the same pipeline's tag listing LATER in the sequence, after a tag has been removed. AWS: the listing reports exactly the keys still attached (the recording expects the remaining key `aws:tag:domain` and no longer the removed one). Emulator: 200 with `{}` — the surviving key is missing. Why: an untag followed by a read cannot be distinguished from a resource that was never tagged, so a client cannot verify which tags it actually removed. Fix: same component — the removal must delete only the named keys from the stored map rather than leave the map untouched.

Cause 3 of 4 — fixture `observabilityadmin-telemetry-rule-lifecycle`, step `task#7`: a tag listing of the created telemetry rule. AWS: as above; CreateTelemetryRule's `Tags` and a later TagResource both contribute to the map a listing reports (the recording expects `env` and `owner`). Emulator: 200 with `{}` — both keys absent. Why: the same resource kind ListTagsForResource documents by name reports no tags at all, so a client treats every telemetry rule as untagged. Fix: same component; the rule record's `tags` map (`StoredTelemetryRule::tags`) is the state the write must land in.

Cause 4 of 4 — fixture `observabilityadmin-telemetry-rule-lifecycle`, step `task#11`: that rule's tag listing after a tag removal. AWS: reports the keys still attached (the recording expects the remaining `env`). Emulator: 200 with `{}` — the surviving key is missing. Why: same as Cause 2, for the rule resource kind. Fix: same component.

In all four the HTTP status (200) and the response shape are right; what diverges is the CONTENT of the required `Tags` member — it is empty where the resource holds tags. The keys and values quoted above are the recording's example values, not requirements: the requirement is that the map contains exactly the key/value pairs the resource's create and the service's tag writes left on it, for whatever keys and values the request supplied.

## Evidence
replay_wire_corpus, trace set simparity-wire-aws-v1, 4 clusters, all service=observabilityadmin, operation=ListTagsForResource, verdict=mismatch, expected_status=200, actual_status=200:

1. observabilityadmin-telemetry-pipeline-workflow#task#7 — detail: `$.Tags.aws:tag:domain: missing (expected 'prod', got None)` / `$.Tags.purpose: missing (expected 'probe', got None)`
2. observabilityadmin-telemetry-pipeline-workflow#task#10 — detail: `$.Tags.aws:tag:domain: missing (expected 'prod', got None)`
3. observabilityadmin-telemetry-rule-lifecycle#task#7 — detail: `$.Tags.env: missing (expected 'probe', got None)` / `$.Tags.owner: missing (expected 'observability-admin', got None)`
4. observabilityadmin-telemetry-rule-lifecycle#task#11 — detail: `$.Tags.env: missing (expected 'probe', got None)`

Expected (AWS, per Smithy ListTagsForResourceOutput.Tags: TagMapOutput, required): the resource's current tag map, i.e. every key/value its create carried plus every key a TagResource applied, minus every key an UntagResource removed.
Actual (emulator): HTTP 200 with `Tags` present but EMPTY for every one of the four reads.

Source evidence for the shared cause:
- services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/ops/tag_resource.rs:192 — `Err(crate::scaffolded::Scaffolded::not_implemented("TagResource"))`
- services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/ops/untag_resource.rs:189 — `Err(crate::scaffolded::Scaffolded::not_implemented("UntagResource"))`
- services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/ops/list_tags_for_resource.rs:168-173 — reads `store.resource_tags(&region, &input.resource_arn, now)`
- services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/state/tagging.rs:203-246 — `resource_tags` answers the record's own `tags` map (never written by any tagging write)
- services/service-com-amazonaws-observabilityadmin-observabilityadmin/src/ops/create_telemetry_pipeline.rs:275 and create_telemetry_rule.rs:251 — create-time `Tags` ARE persisted, so only the post-create write path is missing.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (`replay_wire_corpus`), trace set simparity-wire-aws-v1.
2. Observe the four ListTagsForResource clusters above answer 200 with an empty `Tags` map.
3. By hand, against the observabilityadmin endpoint in one region:
   a. POST /CreateTelemetryPipeline with a Name and Configuration (or POST /CreateTelemetryRule with a RuleName and Rule).
   b. POST /TagResource with the returned ARN as `ResourceARN` and `Tags` = {"env": "probe", "owner": "observability-admin"} — the emulator answers 501 instead of 200.
   c. POST /ListTagsForResource with that same ARN: the emulator answers 200 `{"Tags": {}}`; AWS answers 200 with both keys.
   d. POST /UntagResource for key `owner`, then repeat (c): the emulator still answers `{"Tags": {}}`; AWS answers 200 with only `env` remaining.
4. Re-replay fixtures observabilityadmin-telemetry-pipeline-workflow (steps task#7, task#10) and observabilityadmin-telemetry-rule-lifecycle (steps task#7, task#11) to confirm all four causes are closed.
