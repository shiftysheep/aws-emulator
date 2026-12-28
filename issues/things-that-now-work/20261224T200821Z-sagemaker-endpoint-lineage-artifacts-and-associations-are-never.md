Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-endpoint-resource-policy-put-get-delete
Issue-Step: teardown#37
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-endpoint-resource-policy-put-get-delete
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|ListAssociations|2xx->2xx|$
Issue-Key: sagemaker|ListAssociations|2xx->2xx|$.AssociationSummaries
Issue-Key: sagemaker|ListArtifacts|2xx->2xx|$
Issue-Key: sagemaker|ListArtifacts|2xx->2xx|$.ArtifactSummaries[*].ArtifactArn
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 621213a79b94dcf00d433df92297da3bca31286c

# sagemaker: endpoint lineage artifacts and associations are never created

> _Note: this issue was identified against the code base at commit `621213a79b94dcf00d433df92297da3bca31286c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAssociations

## Description
The emulator tracks no SageMaker lineage entities for the resources an endpoint deployment creates, so the two lineage listings answer 200 with permanently empty collections and a client that waits for lineage to appear waits forever. 2 causes.

Cause 1 of 2 — ListAssociations reports no associations for a deployed endpoint (fixture sagemaker-endpoint-resource-policy-put-get-delete, step teardown#37; same cluster also teardown#38).
AWS: recorded behavior only. The Smithy model (sagemaker ListAssociations -> ListAssociationsResponse.AssociationSummaries: AssociationSummaries, paginated with NextToken/MaxResults; input filters SourceArn/DestinationArn constrained to arn:aws*:sagemaker:*:<acct>:(experiment|experiment-trial-component|artifact|action|context)/) says nothing about which associations a deployment produces; the recording shows that after a model/endpoint-config/endpoint is created, AWS has auto-created the lineage graph edges for it, and a query for that entity's associations returns 2 AssociationSummaries with status 200.
Emulator: answers 200 with {"AssociationSummaries": []}, and keeps answering that: the step polled 5 attempts and capped at 60s with 0 items instead of 2.
Why: a client that reads an endpoint's lineage — to walk from an endpoint back to the model artifact, or to assert a deployment was recorded in the lineage graph — gets an empty graph and either loops to its own timeout or concludes the deployment produced nothing. The emptiness is indistinguishable from "this endpoint has no lineage", so the error surfaces as a hang or a wrong traversal, never as a failure.
Fix: the lineage state for the endpoint/model deployment path — the create handlers for model, endpoint-config and endpoint must register the lineage entities and the association edges between them in state, and ListAssociations must read them (and page them) rather than returning an empty list.
Traces: sagemaker-endpoint-resource-policy-put-get-delete#teardown#37, sagemaker-endpoint-resource-policy-put-get-delete#teardown#38.

Cause 2 of 2 — ListArtifacts reports no artifact for the deployed model artifact (fixture sagemaker-endpoint-resource-policy-put-get-delete, step teardown#43).
AWS: recorded behavior only. Smithy: sagemaker ListArtifacts -> ListArtifactsResponse.ArtifactSummaries: ArtifactSummaries, paginated; input SourceUri (@length 1..2048). The model does not state which artifacts a deployment creates; the recording shows AWS has an auto-created Artifact lineage entity for the deployment's artifact, so the listing returns at least one ArtifactSummary carrying an ArtifactArn, status 200.
Emulator: answers 200 with {"ArtifactSummaries": []}; $.ArtifactSummaries[0].ArtifactArn is still absent after 5 attempts and the poll caps at 60s.
Why: same class of failure on the artifact side — a client resolving a model/endpoint back to its lineage Artifact (to tag it, associate it, or delete it during teardown) finds nothing to resolve, so cleanup and lineage-traversal code silently no-ops or times out.
Fix: the lineage state plus the ListArtifacts handler — auto-create the Artifact entity when the deployment writes its artifact, and have ListArtifacts read the artifact entities from state (honouring the SourceUri/ArtifactType filters and NextToken paging).
Traces: sagemaker-endpoint-resource-policy-put-get-delete#teardown#43.

Related but not covering this: open issue 20261109T123745Z-sagemaker-lineage-entity-describes-report-a-wrong-default.md concerns the lineage-group ARN reported by lineage-entity describes, not the absence of the entities themselves.

## Evidence
Cause 1 — ListAssociations, expected 200 / got 200, body diverges: "$: poll capped at 60s (expected None, got {'AssociationSummaries': []})" and "$.AssociationSummaries: poll: 0 item(s), not 2 after 5 attempt(s) (expected None, got [])". Expected: 2 AssociationSummaries for the endpoint's lineage entity. Actual: an empty list on every poll.
Cause 2 — ListArtifacts, expected 200 / got 200: "$: poll capped at 60s (expected None, got {'ArtifactSummaries': []})" and "$.ArtifactSummaries[0].ArtifactArn: poll: still absent after 5 attempt(s)". Expected: at least one ArtifactSummary with an ArtifactArn. Actual: an empty list, ArtifactArn never present.
Both statuses match (200); only the collections are empty, so the divergence is missing state, not a serialization error.

## Steps to Reproduce
1. Replay fixture sagemaker-endpoint-resource-policy-put-get-delete against the emulator.
2. At step teardown#37 (and teardown#38) the fixture calls sagemaker ListAssociations for the deployed endpoint's lineage entity and polls for 2 AssociationSummaries; the emulator returns {"AssociationSummaries": []} on every attempt until the 60s cap.
3. At step teardown#43 the fixture calls sagemaker ListArtifacts and polls for ArtifactSummaries[0].ArtifactArn; the emulator returns {"ArtifactSummaries": []} on every attempt until the 60s cap.
4. Re-replay both steps after the fix to confirm the lineage entities and association edges are created and listed.
