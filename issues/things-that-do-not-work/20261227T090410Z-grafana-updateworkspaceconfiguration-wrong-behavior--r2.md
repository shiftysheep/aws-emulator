Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: 8e1857bdef9abb0ff995bc6026db5f5b04d3aa10

# The no-content framing seam's census names two members-less output structures while this model has three

_Filed: 2026-12-27T09:04:10Z_
_Operation: UpdateWorkspaceConfiguration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8e1857bdef9abb0ff995bc6026db5f5b04d3aa10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/no_content_framing.rs` is the one seam every modelled success of this service passes through, and its module documentation states, as the reason the seam exists, that `TagResourceResponse` and `UntagResourceResponse` are "this model's two members-less output structures". The model has THREE: `UpdateWorkspaceConfigurationResponse` is also `{"type":"structure","members":{}}`, and its handler returns exactly the same empty output struct through exactly the same `serialize_output` path, where — by the module's own next sentence — "the protocol's serializer renders a members-less output structure as the empty JSON object".

So the census the seam is justified by is wrong about its own crate: the third members-less output is served by this seam too (at the 202 its model declares), and a reader of this module is told no such operation exists. The parenthetical the comment cites as its source (`smithy_query(query="shape",shape="TagResourceResponse,UntagResourceResponse")`) asks only about the two shapes it already names, so it can never surface the third.

## Evidence

The census, in the module that owns the framing rule — `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/service/no_content_framing.rs:6-11`:
```
//! `TagResource` and `UntagResource` are this model's two members-less output structures
//! (`smithy_query(query="shape",shape="TagResourceResponse,UntagResourceResponse")`), and
//! a successful tag mutation leaves its caller nothing to parse, so it answers `204 No
//! Content`. The STATUS is stated on the operation (`Operation::SUCCESS_STATUS`); the BODY
//! cannot be, because the protocol's serializer renders a members-less output structure as
//! the empty JSON object
```
The third such shape, from the model — `smithy_query(query="shape", shape="UpdateWorkspaceConfigurationResponse")`:
```
"UpdateWorkspaceConfigurationResponse": {"type": "structure", "members": {}}
```
and the crate's own generated denormalisation, `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/OPERATIONS.md:92-96`:
```
## UpdateWorkspaceConfiguration
- **Route:** `PUT /workspaces/{workspaceId}/configuration -> 202`
...
- **Output:** (no members)
```
The handler that produces it, through the same seam — `src/ops/update_workspace_configuration.rs:149` and `:260`:
```
    const SUCCESS_STATUS: u16 = 202u16;
...
        Ok(UpdateWorkspaceConfigurationOutput {})
```
Every success of it passes through `NoContentRestJson::serialize_output` (`src/service/no_content_framing.rs:82-93`), which the service installs for all operations (`src/service.rs:297-304`).

Test coverage: the 204 framing of the two tag mutations is pinned by `tests/all/resource_tags.rs` and `tests/all/untag_resource.rs`; no test asserts anything about a members-less 202, which is what the missing census entry leaves unexamined.

## Steps to Reproduce

1. Read `src/service/no_content_framing.rs:6-11` and note the claim that `TagResource` and `UntagResource` are "this model's two members-less output structures".
2. Run `smithy_query(query="shape", shape="UpdateWorkspaceConfigurationResponse")` (or read `OPERATIONS.md:96`) and see a third structure with no members.
3. Read `src/ops/update_workspace_configuration.rs:260` — `Ok(UpdateWorkspaceConfigurationOutput {})` — the same empty output struct, rendered by the same `serialize_output` the module documents.
