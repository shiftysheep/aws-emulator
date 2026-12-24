Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-endpoint-resource-policy-put-get-delete
Issue-Step: teardown#27
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-endpoint-resource-policy-put-get-delete
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|ListActions|2xx->2xx|$
Issue-Key: sagemaker|ListActions|2xx->2xx|$.ActionSummaries[*].ActionArn
Issue-Key: sagemaker|ListContexts|2xx->2xx|$
Issue-Key: sagemaker|ListContexts|2xx->2xx|$.ContextSummaries[*].ContextArn
Issue-Key: sagemaker|ListAssociations|2xx->2xx|$
Issue-Key: sagemaker|ListAssociations|2xx->2xx|$.AssociationSummaries
Issue-Key: sagemaker|ListArtifacts|2xx->2xx|$
Issue-Key: sagemaker|ListArtifacts|2xx->2xx|$.ArtifactSummaries[*].ArtifactArn
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: c5173d527472636fc7504a307ca78e10e7309c09

# SageMaker endpoint deployment creates no auto-tracked lineage entities, so ListActions/ListContexts/ListArtifacts/ListAssociations stay empty

> _Note: this issue was identified against the code base at commit `c5173d527472636fc7504a307ca78e10e7309c09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListActions

## Description
Four independent divergences, all on the SageMaker lineage-query surface and all rooted in the same gap: creating/deploying an endpoint produces NO auto-tracked lineage entities in the emulator, so every lineage list query answers an empty page forever. Each cause must be closed separately.

Cause 1 of 4: ListActions never reports the model-deployment action created by deploying an endpoint.
AWS: SageMaker auto-tracks the lineage of a model deployment. When a model is deployed to an endpoint, SageMaker creates a lineage Action for the deployment, and ListActions answers HTTP 200 with ActionSummaries containing at least one entry whose ActionArn matches ^arn:aws[a-z\-]*:sagemaker:<region>:<account>:action/<name>. Smithy: ListActions -> ListActionsResponse.ActionSummaries (list of ActionSummary); the only modeled error is ResourceNotFound; the operation is paginated on NextToken/ActionSummaries. The auto-creation itself is recorded behavior only (the model does not state which entities a deployment produces) — the recording shows ListActions returning a non-empty ActionSummaries after the endpoint is InService.
Emulator: ListActions answers HTTP 200 with {"ActionSummaries": []} and keeps answering that; the fixture's poll for $.ActionSummaries[0].ActionArn was still absent after 5 attempts and capped at the 60s poll ceiling.
Why: a client that enumerates the lineage of a deployment — to audit which model version is serving an endpoint, or to wait for the deployment action to appear before walking the graph — sees an empty graph and either concludes nothing was deployed or blocks until its own timeout.
Fix: the SageMaker endpoint-create/deploy path in the service's state (lineage entity registration), plus the ListActions handler's projection over that state (services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_actions.rs).
Traces: sagemaker-endpoint-resource-policy-put-get-delete#teardown#27.

Cause 2 of 4: ListContexts never reports the endpoint context created by deploying an endpoint.
AWS: the same auto-tracking creates a lineage Context representing the endpoint, and ListContexts answers HTTP 200 with ContextSummaries containing at least one entry whose ContextArn matches ^arn:aws[a-z\-]*:sagemaker:<region>:<account>:context/<name>. Smithy: ListContexts -> ListContextsResponse.ContextSummaries (list of ContextSummary), paginated on NextToken/ContextSummaries, only modeled error ResourceNotFound. Auto-creation is recorded behavior only.
Emulator: ListContexts answers HTTP 200 with {"ContextSummaries": []}; the poll for $.ContextSummaries[0].ContextArn was still absent after 5 attempts and capped at 60s.
Why: the endpoint has no lineage node at all, so a client cannot resolve 'which endpoint is this artifact serving' and any traversal that starts from the endpoint context finds nothing.
Fix: the endpoint-create/deploy path's lineage registration plus the ListContexts handler's projection (services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_contexts.rs).
Traces: sagemaker-endpoint-resource-policy-put-get-delete#teardown#28.

Cause 3 of 4: ListAssociations never reports the edges that join the deployment's lineage entities.
AWS: the auto-tracked entities are joined by lineage associations — the recording shows ListAssociations answering HTTP 200 with exactly two AssociationSummaries for this deployment (the artifact -> action edge and the action -> context edge). Smithy: ListAssociations -> ListAssociationsResponse.AssociationSummaries (list of AssociationSummary); SourceArn/DestinationArn are AssociationEntityArn, pattern ^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:(experiment|experiment-trial-component|artifact|action|context)/; only modeled error ResourceNotFound. The count and the direction of the edges are recorded behavior only.
Emulator: ListAssociations answers HTTP 200 with {"AssociationSummaries": []}; the poll expecting 2 items saw 0 after 5 attempts and capped at 60s.
Why: even if the nodes existed, there would be no edges, so lineage traversal (upstream model -> deployment -> endpoint) returns nothing and a client reads the deployment as unconnected.
Fix: the endpoint-create/deploy path must record the associations alongside the entities; the ListAssociations handler then projects them (services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_associations.rs). Note the already-open behavioral issue 20261216T194000Z-sagemaker-lineage-and-algorithm-lookups-mis-answer-createinferencerouter.md covers ListAssociations' ARN-filter resolution and DeleteAssociation, NOT the absence of auto-tracked edges reported here.
Traces: sagemaker-endpoint-resource-policy-put-get-delete#teardown#37 (cluster also covers teardown#38).

Cause 4 of 4: ListArtifacts never reports the model/image artifacts created by deploying an endpoint.
AWS: the auto-tracking creates lineage Artifacts for the deployed model artifact and the inference image, and ListArtifacts answers HTTP 200 with ArtifactSummaries containing at least one entry whose ArtifactArn matches ^arn:aws[a-z\-]*:sagemaker:<region>:<account>:artifact/<hash>. Smithy: ListArtifacts -> ListArtifactsResponse.ArtifactSummaries (list of ArtifactSummary), paginated on NextToken/ArtifactSummaries, only modeled error ResourceNotFound. Auto-creation is recorded behavior only.
Emulator: ListArtifacts answers HTTP 200 with {"ArtifactSummaries": []}; the poll for $.ArtifactSummaries[0].ArtifactArn was still absent after 5 attempts and capped at 60s.
Why: the upstream end of the lineage graph is missing, so a client cannot answer 'which model artifact and which image back this endpoint' — the central question SageMaker lineage exists to answer.
Fix: the endpoint-create/deploy path's lineage registration plus the ListArtifacts handler's projection (services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_artifacts.rs).
Traces: sagemaker-endpoint-resource-policy-put-get-delete#teardown#43.

All four lists answer HTTP 200 with a well-formed but empty page, so this is a state/side-effect gap rather than a serialization or status-code gap. The generated entity names, ARNs and digests in any one recording are per-run values and are not the requirement; the requirement is that a deployment produces the entities and the edges at all, and that the list operations project them.

## Evidence
Cause 1 — sagemaker-endpoint-resource-policy-put-get-delete#teardown#27, ListActions:
  expected: HTTP 200 with $.ActionSummaries[0].ActionArn present
  actual:   HTTP 200 {"ActionSummaries": []} — "poll: still absent after 5 attempt(s)", poll capped at 60s

Cause 2 — sagemaker-endpoint-resource-policy-put-get-delete#teardown#28, ListContexts:
  expected: HTTP 200 with $.ContextSummaries[0].ContextArn present
  actual:   HTTP 200 {"ContextSummaries": []} — "poll: still absent after 5 attempt(s)", poll capped at 60s

Cause 3 — sagemaker-endpoint-resource-policy-put-get-delete#teardown#37 (and #teardown#38), ListAssociations:
  expected: HTTP 200 with $.AssociationSummaries holding 2 items
  actual:   HTTP 200 {"AssociationSummaries": []} — "poll: 0 item(s), not 2 after 5 attempt(s)", poll capped at 60s

Cause 4 — sagemaker-endpoint-resource-policy-put-get-delete#teardown#43, ListArtifacts:
  expected: HTTP 200 with $.ArtifactSummaries[0].ArtifactArn present
  actual:   HTTP 200 {"ArtifactSummaries": []} — "poll: still absent after 5 attempt(s)", poll capped at 60s

In every case the HTTP status and the envelope are correct; only the content is missing, and it never appears however long the client polls.

## Steps to Reproduce
Replay fixture sagemaker-endpoint-resource-policy-put-get-delete against the emulator.

By hand: sagemaker:CreateModel with a container image, sagemaker:CreateEndpointConfig naming that model, sagemaker:CreateEndpoint, and wait for DescribeEndpoint to report EndpointStatus=InService. Then, against the same account/region:
  1. sagemaker:ListActions() — expect ActionSummaries to contain the deployment action; the emulator returns {"ActionSummaries": []} (teardown#27).
  2. sagemaker:ListContexts() — expect ContextSummaries to contain the endpoint context; the emulator returns {"ContextSummaries": []} (teardown#28).
  3. sagemaker:ListAssociations() — expect 2 AssociationSummaries joining artifact -> action -> context; the emulator returns {"AssociationSummaries": []} (teardown#37, teardown#38).
  4. sagemaker:ListArtifacts() — expect ArtifactSummaries to contain the model/image artifacts; the emulator returns {"ArtifactSummaries": []} (teardown#43).
Re-polling does not help: each list stays empty past the 60s poll ceiling.
