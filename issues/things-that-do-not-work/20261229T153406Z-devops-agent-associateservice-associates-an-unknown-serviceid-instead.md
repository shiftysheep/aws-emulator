Issue-Source: trace-sweep-divergence
Issue-Trace: devops-agent-associate-grafana-tool-classification-enum
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: devops-agent-associate-grafana-tool-classification-enum
Issue-Shape-Id: com.amazonaws.devopsagent#DevOpsAgent
Issue-Key: devops-agent|AssociateService|4xx->2xx|$.message
Issue-Key: devops-agent|AssociateService|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: devops-agent|AssociateService|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.devopsagent#DevOpsAgent
Issue-Trace-Services: com.amazonaws.devopsagent#DevOpsAgent
Issue-Commit: 3b52455b95d8a9ae826e8b01bb3d0809c0f6aeba

# devops-agent AssociateService associates an unknown serviceId instead of returning ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `3b52455b95d8a9ae826e8b01bb3d0809c0f6aeba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateService

## Description
Cause 1 of 1: AssociateService does not check that the referenced service exists before creating the association.
AWS: Smithy: AssociateService, POST /v1/agentspaces/{agentSpaceId}/associations, success code 201; input member `serviceId` is required (@length 1..255, pattern ^[a-zA-Z0-9_-]+$) and the input carries @references to ServiceResource and AgentSpaceResource; modeled error ResourceNotFoundException, errorKind client, httpError 404, with a required `message` member documented as "Detailed error message describing which resource was not found". The recording shows that when `serviceId` names no registered service, AWS answers HTTP 404 with the x-amzn-errortype header set to the error shape and $.message of the form "Unable to find Service with `serviceId` <serviceId>" — fixed text "Unable to find Service with `serviceId` " followed by the serviceId value taken verbatim from the request.
Emulator: answers HTTP 201 Created and returns an association for the non-existent service; the response carries no $.message and no x-amzn-errortype header at all. The emulator creates state referencing a service that was never registered.
Why: a client relying on AWS's behavior treats 201 as proof the service resource exists and the association is live, so a typo'd or deleted serviceId silently produces a dangling association instead of a 404 the caller can handle or retry after registering the service. Error-path tests for AssociateService cannot run against the emulator at all, and subsequent steps operate on association state AWS would never have created.
Fix: the AssociateService handler's pre-condition check against service state — resolve the requested serviceId in the service registry before mutating association state and raise ResourceNotFoundException (404, x-amzn-errortype naming the shape) with AWS's message wording when it does not resolve.
Traces: devops-agent-associate-grafana-tool-classification-enum#task#2.

Note: the other open devops-agent issues (GetAssetFile mimeType, ListRecommendations stub, and the cloudformation__devops-agent association rollback issue) do not cover this; none of them touches AssociateService's existence check.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture devops-agent-associate-grafana-tool-classification-enum step task#2, operation AssociateService:
  status: expected 404, got 201
  $.message: missing (expected 'Unable to find Service with `serviceId` sim2real-probe-missing-service-58321f72', got None) — the id in that recorded string is the request's serviceId value, not part of the required text
  $headers.x-amzn-errortype: missing (expected an error type naming the modeled exception, got None)

Model evidence (services/service-com-amazonaws-devopsagent-devopsagent/smithy-model/com-amazonaws-devopsagent-devopsagent.json): AssociateService http {method POST, uri /v1/agentspaces/{agentSpaceId}/associations, code 201}; errors include ResourceNotFoundException (client, httpError 404, required message); input references ServiceResource and AgentSpaceResource.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Replay fixture devops-agent-associate-grafana-tool-classification-enum step task#2: POST /v1/agentspaces/{agentSpaceId}/associations with a serviceId that was never registered.
4. Observe HTTP 201 with an association body instead of HTTP 404 ResourceNotFoundException with x-amzn-errortype and the "Unable to find Service with `serviceId` <serviceId>" message.
