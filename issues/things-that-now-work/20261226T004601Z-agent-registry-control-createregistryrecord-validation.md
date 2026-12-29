Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: 1b5f66ab2375778cfec5b2e5d8d7f8927f5992e1

# CreateRegistryRecord stores caller-supplied provenance that the model says must be rejected (UpdateRegistryRecord rejects it)

_Filed: 2026-12-26T00:46:01Z_
_Operation: CreateRegistryRecord | Class: validation_

> _Note: this issue was identified against the code base at commit `1b5f66ab2375778cfec5b2e5d8d7f8927f5992e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`provenance` is documented as reserved for the AWS Agent Registry auto-detection service principal, with requests from other callers rejected. CreateRegistryRecord accepts the member from any caller and persists it verbatim, so a later GetRegistryRecord/ListRegistryRecords reports a lineage (`provenance` / `provenanceSummaryList`) that the caller asserted for itself, on a record the same handler stamps `createdByAutoDetection: false`. The sibling handler for the same member on the same resource, UpdateRegistryRecord, refuses it with AccessDeniedException, so the one service answers 403 for an edit that asserts provenance and 202-plus-stored-lineage for a create that asserts exactly the same thing.

## Evidence

Smithy, CreateRegistryRecordRequest$provenance (smithy_query query=doc shape=com.amazonaws.agentregistrycontrol#CreateRegistryRecordRequest member=provenance): "The provenance lineage entries for the registry record. This field is reserved for the Amazon Web Services Agent Registry auto-detection service principal. Requests that include this field from other callers are rejected." — the same sentence is in the handler's own generated header, services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/src/ops/create_registry_record.rs:72-74.

The handler stores it instead of rejecting it — create_registry_record.rs:467:
```
            provenance: input.provenance.unwrap_or_default(),
```
The sibling handler rejects it — src/ops/update_registry_record.rs:232-249:
```
        // `provenance` "is reserved for the Amazon Web Services Agent Registry
        // auto-detection service principal. Requests that include this field from other
        // callers are rejected." ...
        if input.provenance.is_some() {
            return Err(UpdateRegistryRecordErrorModeled::AccessDeniedException(
                AccessDeniedException {
                    message: Some(
                        "provenance is reserved for the Agent Registry auto-detection service \
                         principal and cannot be asserted by this caller"
                            .to_string(),
                    ),
                },
            )
            .into());
        }
```
Test coverage: the edit side is pinned by tests/all/record_patch_semantics.rs:1094-1112 ("`provenance` is reserved for the service principal that auto-detects records", expecting the modelled 403); the create side is pinned the opposite way by tests/all/registry_lifecycle.rs:637-648 + 730-752 (case "SKILL with provenance"), a blanket "persists every member" table that states no reason for admitting this reserved member. Fixing the create requires dropping that row.

## Steps to Reproduce

1. POST /registries with {"name":"prov"} and wait for READY.
2. POST /registries/{registryId}/records with {"name":"summarise.skill","recordType":"SKILL","descriptors":{...},"provenance":[{"relation":"DETECTED_FROM","sourceId":"arn:aws:bedrock-agentcore:us-west-2:000000000000:runtime/abc","sourceType":"AWS::BedrockAgentCore::Runtime"}]} as an ordinary account principal.
3. Observe 202 instead of the documented rejection, then GET /registries/{registryId}/records/{recordId} and see the caller-asserted `provenance` reported back beside `createdByAutoDetection: false`.
4. Send the same `provenance` on PATCH /registries/{registryId}/records/{recordId} and observe 403 AccessDeniedException — the two write paths disagree.
