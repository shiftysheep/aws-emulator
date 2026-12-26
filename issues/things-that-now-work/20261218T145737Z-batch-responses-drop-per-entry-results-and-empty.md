Issue-Source: trace-sweep-divergence
Issue-Trace: batch-cancel-jobs-repeated-and-irregular-entries
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: batch-cancel-jobs-repeated-and-irregular-entries submit-job-init-container-limit-value-length
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch|CancelJobs|2xx->2xx|$.errors[*]
Issue-Key: batch|CancelJobs|2xx->2xx|$.successful[*]
Issue-Key: batch|DescribeJobDefinitions|2xx->2xx|$.jobDefinitions[*].eksProperties.podProperties.containers[*].args
Issue-Key: batch|DescribeJobDefinitions|2xx->2xx|$.jobDefinitions[*].eksProperties.podProperties.containers[*].env
Issue-Key: batch|DescribeJobDefinitions|2xx->2xx|$.jobDefinitions[*].eksProperties.podProperties.containers[*].volumeMounts
Issue-Key: batch|DescribeJobDefinitions|2xx->2xx|$.jobDefinitions[*].eksProperties.podProperties.imagePullSecrets
Issue-Key: batch|DescribeJobDefinitions|2xx->2xx|$.jobDefinitions[*].eksProperties.podProperties.initContainers[*].args
Issue-Key: batch|DescribeJobDefinitions|2xx->2xx|$.jobDefinitions[*].eksProperties.podProperties.initContainers[*].env
Issue-Key: batch|DescribeJobDefinitions|2xx->2xx|$.jobDefinitions[*].eksProperties.podProperties.initContainers[*].volumeMounts
Issue-Key: batch|DescribeJobDefinitions|2xx->2xx|$.jobDefinitions[*].eksProperties.podProperties.volumes
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 2e74de7a113cc6a3d61a5efdbeed29ff7d0456e5

# batch responses drop per-entry results and empty collections (2 causes)

> _Note: this issue was identified against the code base at commit `2e74de7a113cc6a3d61a5efdbeed29ff7d0456e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelJobs

## Description
Two net-new causes where the emulator answers 200 but serializes a smaller response document than Batch does: a batch operation drops result entries, and a read-back omits empty lists entirely.

Cause 1 of 2 — CancelJobs collapses repeated job entries instead of returning one result per request element.
AWS: Smithy: CancelJobs input jobs -> StringList (required) and reason (required); output successful -> StringList (required) and errors -> CancelJobsErrorDetailList (required), whose CancelJobsErrorDetail carries required job/code/message, with code documented as one of ValidationException, ClientException, ThrottlingException, ServerException, AccessDenied. The recording shows the response positionally mirrors the request: each element of jobs yields exactly one entry — a repeated job id appears in successful once per occurrence, and a repeated malformed identifier appears in errors once per occurrence, each with code ValidationException and the message "Provided name <value> is not supported pattern[a-zA-Z_0-9-]{1,128}" (fixed text "Provided name " + the offending identifier from the request + " is not supported pattern[a-zA-Z_0-9-]{1,128}").
Emulator: answers 200 but returns only the first occurrence of each distinct identifier — $.successful[1] and $.errors[1] are absent, so a request naming n jobs comes back with fewer than n results.
Why: a caller correlates batch results to its request by position or by counting (successful + errors == jobs). With duplicates collapsed, the counts do not reconcile and the caller concludes some jobs were neither cancelled nor reported, so it re-issues cancellations or reports a false partial failure.
Fix: the CancelJobs handler — iterate the request's jobs list element by element and emit one successful or errors entry per element, de-duplicating nothing.
Traces: batch-cancel-jobs-repeated-and-irregular-entries#task#1.

Cause 2 of 2 — DescribeJobDefinitions omits empty EKS pod collections instead of serializing them as [].
AWS: recorded behavior only for the normalization. Smithy: DescribeJobDefinitions output jobDefinitions -> JobDefinitionList; EksPodProperties carries imagePullSecrets, containers, initContainers and volumes (all lists), and EksContainer carries args, env and volumeMounts (all lists); none is required. The recording shows that on read-back of a registered EKS job definition the service materializes each of these as an empty array when the registration supplied no elements — eksProperties.podProperties.imagePullSecrets, .volumes, and per container and init container .args, .env and .volumeMounts all come back as [].
Emulator: answers 200 but omits all eight members from the document, so each reads as absent/None rather than an empty list.
Why: a client that treats absent as unknown and empty as known-empty (and typed SDKs that distinguish null from an empty collection) cannot tell a job definition with no environment variables from one whose environment was not reported, and code that iterates the member without a null guard faults on the read-back of a definition it just registered successfully.
Fix: the DescribeJobDefinitions serializer for eksProperties.podProperties — emit these list members as empty arrays rather than skipping them when the stored job definition has no elements.
Traces: submit-job-init-container-limit-value-length#task#2.

No open issue covers either step: the other divergences on submit-job-init-container-limit-value-length are SubmitJob refusal wording owned by 20261102T113649Z-batch-job-api-refusal-contracts-diverge-two-wrong.md, a different cause that does not carry this DescribeJobDefinitions replay key.

## Evidence
Cause 1 (batch-cancel-jobs-repeated-and-irregular-entries#task#1): status 200 vs 200. $.successful[1] missing (expected the repeated job id, got None). $.errors[1] missing (expected an entry {job: <malformed identifier from the request>, code: 'ValidationException', message: 'Provided name <that identifier> is not supported pattern[a-zA-Z_0-9-]{1,128}'}, got None).
Cause 2 (submit-job-init-container-limit-value-length#task#2): status 200 vs 200, with eight members missing where [] was expected: $.jobDefinitions[0].eksProperties.podProperties.imagePullSecrets, .volumes, .containers[0].args, .containers[0].env, .containers[0].volumeMounts, .initContainers[0].args, .initContainers[0].env, .initContainers[0].volumeMounts.
In the CancelJobs error message the fixed text is "Provided name " ... " is not supported pattern[a-zA-Z_0-9-]{1,128}"; the identifier between them is the request's own value.

## Steps to Reproduce
1. Replay fixture batch-cancel-jobs-repeated-and-irregular-entries. At task#1 call CancelJobs with a jobs list that repeats a valid job id and repeats an identifier outside [a-zA-Z_0-9-]{1,128}; count the successful and errors entries against the number of request elements.
2. Replay fixture submit-job-init-container-limit-value-length. At task#2 call DescribeJobDefinitions for an EKS job definition registered with containers and initContainers that supply no args, env or volumeMounts, and inspect whether those members and podProperties.imagePullSecrets/.volumes are present as empty arrays.
