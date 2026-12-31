Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-job-schema-version-describe-relations
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-job-schema-version-describe-relations sagemaker-list-cluster-nodes-unknown-cluster-refusals transform-job-list-filter-and-token-length-edge user-profile-update-execution-role
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeJobSchemaVersion|2xx->2xx|$.JobConfigSchema
Issue-Key: sagemaker|ListClusterNodes|4xx->4xx|$.Message
Issue-Key: sagemaker|ListTransformJobs|4xx->4xx|$.message
Issue-Key: sagemaker|DescribeUserProfile|2xx->2xx|$.UserSettings
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 6fc154a52b5a6e5bfe2d41bff7e8b377b9407846

# sagemaker: 4 net-new causes — describe payloads and refusal messages carry emulator-authored values

> _Note: this issue was identified against the code base at commit `6fc154a52b5a6e5bfe2d41bff7e8b377b9407846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJobSchemaVersion

## Description
4 net-new causes that share one fault: a 200 response body or a 400 refusal message carries a value the emulator authored itself instead of the value AWS puts on the wire — a placeholder schema document, an exception-class-prefixed sentence, a re-worded pagination refusal, and a synthesized settings member. Status codes and error codes are correct in all four; only the payload diverges.

Cause 1 of 4: DescribeJobSchemaVersion returns a placeholder JSON-Schema skeleton as JobConfigSchema.
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json): DescribeJobSchemaVersion output declares JobCategory, JobConfigSchemaVersion (@pattern ^\\d+\\.\\d+\\.\\d+$, @length 5..16) and JobConfigSchema as REQUIRED; JobConfigSchema targets JobConfigDocument, a string with @length min 1, max 262144. Recorded behavior only: for the requested (JobCategory, JobConfigSchemaVersion) pair AWS returns the service's real JSON-Schema document, in which each configuration property is a fully described subschema (member types, nested object/array structure and constraints); the fixture asserts the document's shape rather than a literal string.
Emulator: DescribeJobSchemaVersion answers 200 with JobConfigSchema = a draft-07 skeleton whose every property maps to an EMPTY schema object — '{"$schema":"http://json-schema.org/draft-07/schema#","type":"object","properties":{"AgentConfig":{},"InputDataConfig":{},"ModelPackageConfig":{},"OutputDataConfig":{},"TrainingConfig":{}},"required":["AgentConfig","InputDataConfig","ModelPackageConfig","OutputDataConfig","TrainingConfig"],"additionalProperties":false}' — so the document describes only the five top-level property NAMES and nothing about their contents. The replay flags it as a value mismatch on both steps of the cluster (task#2 and task#3, i.e. for more than one schema version/category).
Why: the document exists so a client can validate a job configuration before submitting it. Against a skeleton whose properties are '{}', client-side validation accepts any content for every section, so configurations SageMaker will reject pass validation, and schema-driven form/doc generation renders five empty objects with no fields.
Fix: the DescribeJobSchemaVersion handler and the schema catalogue it reads in the SageMaker crate — serve the stored per-category, per-version schema document instead of generating a property-name-only skeleton.
Traces: sagemaker-job-schema-version-describe-relations#task#2; also #task#3 (same cluster).

Cause 2 of 4: ListClusterNodes' unknown-cluster refusal prefixes AWS's sentence with the internal exception class name.
AWS: Smithy: ListClusterNodes declares exactly one error, ResourceNotFound (client, HTTP 400), and ClusterName targets ClusterNameOrArn. Recorded behavior: a well-formed cluster name/ARN that names no cluster is refused with HTTP 400 and the message body 'Specified cluster not found' — the whole sentence is FIXED text with no variable part (it echoes neither the name nor the ARN) and no trailing period.
Emulator: HTTP 400 with the right error code but the message 'ClusterNotExistsException: Specified cluster not found' — AWS's sentence with an internal exception class name and ': ' prepended.
Why: the error code does not distinguish 'unknown cluster' from 'unknown node', so the message is the only discriminator AWS gives; a client matching the sentence (equality or startswith) stops recognising the unknown-cluster case, and anything that logs the message shows users a class name AWS never emits.
Fix: the shared cluster-identifier not-found message builder in the SageMaker crate's state/resource-lookup helper, which every cluster-resolving operation refuses through — emit the fixed sentence alone, with no class prefix or separator, keeping the distinct 'Specified cluster node not found' sentence distinct.
Note: open issue 20261226T195829Z-sagemaker-the-shared-cluster-not-found-sentence-is.md describes the same shared helper from a BEHAVIORAL check on AttachClusterNodeVolume; it carries no wire replay key for this step (this cluster's owned_by is empty), so the ListClusterNodes binding is filed here and a fixer should close both together.
Traces: sagemaker-list-cluster-nodes-unknown-cluster-refusals#task#2.

Cause 3 of 4: ListTransformJobs re-words the invalid-pagination-token refusal.
AWS: Smithy: ListTransformJobs declares NO modeled errors; NextToken targets NextToken (@length min 0, max 8192, @pattern .*). Recorded behavior: a NextToken that is not a token this service issued is refused with HTTP 400 and the message 'Invalid pagination token because "{0}".' — reproduced exactly as AWS words it, including the literal, unsubstituted '{0}' placeholder in double quotes and the trailing period. Nothing in that sentence is taken from the request or from state; it is fixed text end to end.
Emulator: HTTP 400 (status and error code match) with the message 'Invalid or expired next token'.
Why: a client or SDK retry/branch keyed on AWS's pagination-token sentence does not match, so an invalid-token condition is surfaced as a generic 400; test suites and log parsers pinned to the AWS wording diverge.
Fix: the pagination-token validation in the ListTransformJobs handler — more precisely the shared next-token decoder's refusal message in the SageMaker crate — must emit AWS's fixed sentence.
Traces: transform-job-list-filter-and-token-length-edge#task#4.

Cause 4 of 4: DescribeUserProfile synthesizes a UserSettings structure (with a defaulted AutoMountHomeEFS) for a profile that carries no user settings.
AWS: Smithy: DescribeUserProfileResponse.UserSettings targets UserSettings and is OPTIONAL with no default; UserSettings.AutoMountHomeEFS targets the AutoMountHomeEFS enum (Enabled | Disabled | DefaultAsDomain). Recorded behavior: for a user profile created without UserSettings — and then updated only in its execution role — AWS answers 200 with NO UserSettings member in the body at all; it does not materialise the structure, and it does not default AutoMountHomeEFS.
Emulator: DescribeUserProfile answers 200 with $.UserSettings present as {'AutoMountHomeEFS': 'DefaultAsDomain'} — a member the request never set.
Why: presence of UserSettings is how a client tells 'this profile overrides the domain defaults' from 'this profile inherits them'; a synthesized structure makes every profile look like it carries an override, and a read-modify-write (describe, change one field, UpdateUserProfile) writes back an AutoMountHomeEFS setting the user never chose, pinning the profile away from the domain default.
Fix: the DescribeUserProfile response projection and the user-profile state in the SageMaker crate — omit UserSettings when the profile stores none, and never default AutoMountHomeEFS on read.
Note: open issue 20261226T130046Z-sagemaker-studio-describe-responses-describespace-url-announces-the.md covers the INVERSE direction on the same projection (AutoMountHomeEFS dropped when it WAS supplied). It does not cover this step (owned_by is empty here); both are the same projection and a fix must satisfy both — echo what was supplied, emit nothing when nothing was supplied.
Traces: user-profile-update-execution-role#task#12.

None of the four clusters carries a stub_path and none is owned by an open issue.

## Evidence
Cause 1 — fixture sagemaker-job-schema-version-describe-relations, step task#2, DescribeJobSchemaVersion, expected 200 / actual 200:
  $.JobConfigSchema: value_mismatch (expected '<shaped-not-asserted>', got '{"$schema":"http://json-schema.org/draft-07/schema#","type":"object","properties":{"AgentConfig":{},"InputDataConfig":{},"ModelPackageConfig":{},"OutputDataConfig":{},"TrainingConfig":{}},"required":["AgentConfig","InputDataConfig","ModelPackageConfig","OutputDataConfig","TrainingConfig"],"additionalProperties":false}')
  Cluster members: sagemaker-job-schema-version-describe-relations#task#2 and #task#3 (affected_count 2).

Cause 2 — fixture sagemaker-list-cluster-nodes-unknown-cluster-refusals, step task#2, ListClusterNodes, expected 400 / actual 400:
  $.Message: value_mismatch (expected 'Specified cluster not found', got 'ClusterNotExistsException: Specified cluster not found')
  Fixed text: the entire sentence 'Specified cluster not found'. Divergence: the added leading 'ClusterNotExistsException: '.

Cause 3 — fixture transform-job-list-filter-and-token-length-edge, step task#4, ListTransformJobs, expected 400 / actual 400:
  $.message: value_mismatch (expected 'Invalid pagination token because "{0}".', got 'Invalid or expired next token')
  Fixed text: the whole recorded sentence, '{0}' placeholder included.

Cause 4 — fixture user-profile-update-execution-role, step task#12, DescribeUserProfile, expected 200 / actual 200:
  $.UserSettings: unexpected_present (expected None, got {'AutoMountHomeEFS': 'DefaultAsDomain'})

## Steps to Reproduce
Cause 1:
1. Replay fixture sagemaker-job-schema-version-describe-relations and stop at step task#2 (DescribeJobSchemaVersion for the job category/version the flow lists).
2. Read $.JobConfigSchema: it is a draft-07 skeleton whose five properties are all empty objects '{}' instead of the service's real schema document. The same holds at task#3.

Cause 2:
1. Replay fixture sagemaker-list-cluster-nodes-unknown-cluster-refusals and stop at step task#2: ListClusterNodes with a syntactically valid ClusterName/ARN that names no cluster.
2. Read the 400 body: Message is 'ClusterNotExistsException: Specified cluster not found' instead of 'Specified cluster not found'.

Cause 3:
1. Replay fixture transform-job-list-filter-and-token-length-edge and stop at step task#4: ListTransformJobs with a NextToken the service never issued (within the 0..8192 length bound).
2. Read the 400 body: $.message is 'Invalid or expired next token' instead of 'Invalid pagination token because "{0}".'.

Cause 4:
1. Replay fixture user-profile-update-execution-role up to step task#12 (CreateUserProfile without UserSettings, UpdateUserProfile changing only the execution role, then DescribeUserProfile).
2. Read the 200 body: a UserSettings structure is present carrying AutoMountHomeEFS='DefaultAsDomain', where AWS returns no UserSettings member at all.
