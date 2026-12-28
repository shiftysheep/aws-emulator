Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.attach-cluster-node-volume-cluster-not-found sagemaker.attach-cluster-node-volume-missing-node-not-found sagemaker.list-pipeline-executions-unissued-next-token-rejected sagemaker.list-pipeline-parameters-unissued-next-token-rejected
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.attach-cluster-node-volume-cluster-not-found|run#12|AssertionError|assert msg == expected, f"expected message {expected!r}, got {msg!r}"
Issue-Key: sagemaker.attach-cluster-node-volume-missing-node-not-found|run#12|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: sagemaker.list-pipeline-executions-unissued-next-token-rejected|run#17|AssertionError|assert (code, message) == ("ValidationException", "Invalid or expired next token"), (
Issue-Key: sagemaker.list-pipeline-parameters-unissued-next-token-rejected|run#20|AssertionError|assert refused == ("ValidationException", "Invalid or expired next token"), (
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 9d21ae87e98273dea022668630508e4fcc5451df

# sagemaker: 2 net-new causes — one shared refusal sentence is emitted for operations AWS words differently (cluster-not-found, invalid pagination token)

> _Note: this issue was identified against the code base at commit `9d21ae87e98273dea022668630508e4fcc5451df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachClusterNodeVolume

## Description
2 net-new causes that share one fault: the crate states a refusal sentence ONCE, in a shared helper, and emits that single wording from every operation that refuses for that reason — but AWS does NOT word these refusals uniformly across the operations. In both causes the HTTP status and the error code are correct; only the message diverges, and it diverges in whichever direction the shared constant was last pinned to. Fixing one operation by editing the shared constant breaks the other, so each cause must be resolved by making the wording OPERATION-SCOPED, not by flipping the shared string again.

Cause 1 of 2: the cluster-not-found refusal of AttachClusterNodeVolume and DescribeCluster is missing AWS's leading exception-class token. Failing checks: sagemaker.attach-cluster-node-volume-cluster-not-found, sagemaker.attach-cluster-node-volume-missing-node-not-found.
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): AttachClusterNodeVolume declares exactly one error, ResourceNotFound (client, HTTP 400, "Resource being access is not found."); its ClusterArn targets ClusterArn (@length 0..256, @pattern ^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:cluster/[a-z0-9]{12}$). DescribeCluster declares the same single error and takes ClusterName as ClusterNameOrArn. The model does not state the message text, so for the wording this is recorded behavior only: a well-formed ClusterArn/ClusterNameOrArn that names no cluster of the account is refused by BOTH AttachClusterNodeVolume and DescribeCluster with code ResourceNotFound and the message `ClusterNotExistsException: Specified cluster not found`. That whole string is fixed text — it has NO variable part: it echoes neither the ARN, nor the cluster name, nor the node id, and carries no trailing period. The node-level refusal under the same code is the DIFFERENT fixed sentence `Specified cluster node not found` (no class token), which is how a caller tells an unknown cluster from an unknown node; the emulator words that one correctly today and it must stay distinct.
Emulator: status 400 and code ResourceNotFound are right, but the message is `Specified cluster not found` — AWS's sentence with the leading `ClusterNotExistsException: ` dropped.
Why: the error code is identical for "unknown cluster" and "unknown node", so the MESSAGE is the only discriminator AWS gives a client. A client that matches AWS's sentence (equality, or a startswith test on the class token, which is what these recorded flows do) stops recognising the unknown-cluster case against the emulator, and retry/branching logic keyed on it falls through to a generic 400.
Fix: the cluster-identifier not-found message must stop being one crate-wide string and become per-operation. Make the AttachClusterNodeVolume and DescribeCluster refusals emit the class-prefixed sentence while the operations AWS words bare (ListClusterNodes — see Note below) keep the bare one; the natural seam is the shared helper plus the ResourceNotFound construction in each cluster-resolving handler. Note: open issue 20261226T195829Z-sagemaker-the-shared-cluster-not-found-sentence-is.md and Cause 2 of open issue 20261227T075814Z-sagemaker-4-net-new-causes-describe-payloads-and.md both ask for the OPPOSITE wording of the SAME shared helper, grounded in ListClusterNodes and in sagemaker.attach-cluster-node-volume-unknown-node-not-found. Neither owns the two checks here (the report marks them neither ALREADY FILED nor OWNED). Taken together the three findings show the requirement is not "prefix" or "no prefix" but "per-operation wording"; a fixer must satisfy all of them at once and not re-flip the constant.

Cause 2 of 2: the unusable-NextToken refusal of ListPipelineExecutions and ListPipelineParametersForExecution uses the other operations' pagination sentence. Failing checks: sagemaker.list-pipeline-executions-unissued-next-token-rejected, sagemaker.list-pipeline-parameters-unissued-next-token-rejected.
AWS: Smithy: both operations are @paginated (inputToken/outputToken NextToken, pageSize MaxResults) and NextToken targets NextToken (@length 0..8192, @pattern .*), so a forged token is INSIDE the modelled constraints and the refusal is the handler's, not the framework's. The model does not state the message, so for the wording this is recorded behavior only: a well-formed NextToken these two operations never issued is refused with HTTP 400, code ValidationException and the message `Invalid or expired next token` — fixed text in full, with no variable part (it echoes neither the token, nor the member name, nor the pipeline or execution it was asked about) and no trailing period.
Emulator: status 400 and code ValidationException are right, but the message is `Invalid pagination token because "{0}".` — the sentence the crate uses for every paginated listing, including its literal unsubstituted `{0}` placeholder and trailing period.
Why: a client or test harness that branches on AWS's pagination sentence does not match, so an invalid/expired-token condition is surfaced as a generic 400; a paginating client that distinguishes "token expired, restart the walk" from other validation failures cannot, and anything that logs the message shows users an unfilled `{0}` template AWS does not emit for these operations.
Fix: the pagination-token refusal must become operation-scoped rather than one crate constant. ListPipelineExecutions' and ListPipelineParametersForExecution's token-decode failure paths must emit AWS's own sentence, while the listings AWS really answers the templated sentence for keep theirs. Note: Cause 3 of open issue 20261227T075814Z-sagemaker-4-net-new-causes-describe-payloads-and.md records ListTransformJobs answering the `{0}` template — that is the SAME shared constant and is why the pipeline listings now diverge; it does not own these two checks, and a fixer must satisfy both wordings instead of flipping the constant back.

Traces: the four failing behavioral checks listed in trace_ids.
Citations: services/service-com-amazonaws-sagemaker-sagemaker/src/state/resource_lookups.rs lines 52-61 (the one shared cluster_not_found wording, documented there as the single way every cluster-resolving operation states this fact); services/service-com-amazonaws-sagemaker-sagemaker/src/state/pagination.rs line 44 (const STALE_PAGE_TOKEN, documented as "every paginated listing of this service refuses alike"); services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_pipeline_executions.rs lines 301-317 (the token-decode refusal) and services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_pipeline_parameters_for_execution.rs lines 178-192 (the same refusal).

## Evidence
Cause 1 — check sagemaker.attach-cluster-node-volume-cluster-not-found: AttachClusterNodeVolume with a well-formed ClusterArn naming no cluster (arn:aws:sagemaker:<region>:<account>:cluster/<12 hex>), a NodeId matching ^i-[a-f0-9]{8}(?:[a-f0-9]{9})?$ and a VolumeId EC2 really holds:
  expected: Code=ResourceNotFound, Message='ClusterNotExistsException: Specified cluster not found'
  actual:   Code=ResourceNotFound, Message='Specified cluster not found'
  AssertionError (check_sagemaker_attach_cluster_node_volume_cluster_not_found.py line 41): "expected message 'ClusterNotExistsException: Specified cluster not found', got 'Specified cluster not found'". The same check asserts the identical message for DescribeCluster(ClusterName=<that ARN>).
Check sagemaker.attach-cluster-node-volume-missing-node-not-found fails on the same assertion at line 50 with the same expected/actual pair; its later assertion that DescribeClusterNode answers 'Specified cluster node not found' is the distinct node sentence and is not in question.
Fixed text in Cause 1: the entire string 'ClusterNotExistsException: Specified cluster not found'; nothing in it comes from the request or from state. The divergence is the dropped leading 'ClusterNotExistsException: '.

Cause 2 — check sagemaker.list-pipeline-executions-unissued-next-token-rejected: ListPipelineExecutions(PipelineName=<a pipeline with 2 Succeeded executions>, MaxResults=1, NextToken=<a well-formed token the service never issued>):
  expected: ('ValidationException', 'Invalid or expired next token')
  actual:   ('ValidationException', 'Invalid pagination token because "{0}".')
  AssertionError (check_sagemaker_list_pipeline_executions_unissued_next_token_rejected.py line 137). The surrounding assertions passed: MaxResults=1 returned one summary and a NextToken, and that issued token's second page completed the walk — only the refusal wording diverges.
Check sagemaker.list-pipeline-parameters-unissued-next-token-rejected fails identically at line 171: "a NextToken the operation never issued must be refused; got ('ValidationException', 'Invalid pagination token because \"{0}\".')".
Fixed text in Cause 2: the whole sentence 'Invalid or expired next token'; the emulator's string is a different fixed sentence, carrying an unsubstituted '{0}' placeholder and a trailing period.

## Steps to Reproduce
Cause 1:
1. Call AttachClusterNodeVolume with ClusterArn = a syntactically valid cluster ARN for the account/region naming no existing cluster (arn:aws:sagemaker:<region>:<account>:cluster/<12 random lowercase hex>), NodeId = a value matching ^i-[a-f0-9]{8}(?:[a-f0-9]{9})?$ (e.g. i-0123456789abcdef0) and VolumeId = an EBS volume the account really holds.
2. Read the ClientError: code is ResourceNotFound (correct) but Message is 'Specified cluster not found' instead of AWS's 'ClusterNotExistsException: Specified cluster not found'.
3. Call DescribeCluster(ClusterName=<that same ARN>) and read the refusal: same code, same missing class token.
4. Confirm the node sentence is unaffected: DescribeClusterNode(ClusterName=<that ARN>, NodeId=<the same node id>) correctly returns 'Specified cluster node not found'.

Cause 2:
1. Create an IAM role SageMaker may assume and a pipeline whose definition is a single branchless Condition step; start two executions and wait for both to reach Succeeded.
2. Call ListPipelineExecutions(PipelineName=<that pipeline>, MaxResults=1) and keep the NextToken it issues (the walk itself works).
3. Call ListPipelineExecutions(PipelineName=<that pipeline>, MaxResults=1, NextToken='c2ltMnJlYWwtZm9yZ2VkLXRva2Vu') — a well-formed token within NextToken's 0..8192 length bound that the service never issued.
4. Read the 400 body: code is ValidationException (correct) but Message is 'Invalid pagination token because "{0}".' instead of 'Invalid or expired next token'.
5. Repeat against ListPipelineParametersForExecution(PipelineExecutionArn=<one of the executions>, MaxResults=1, NextToken='c2ltMnJlYWwtcGFyYW1zLW5ldmVyLWlzc3VlZA==') for the same divergence.
