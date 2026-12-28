Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-assessment-results-read-back
Issue-Step: setup#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-assessment-results-read-back assurance-batch-get-comment-own-and-missing-keys assurance-chat-session-reads-on-own-environment assurance-control-group-delete-requires-empty-group assurance-control-group-id-rules assurance-control-group-lifecycle-in-draft-framework assurance-custom-framework-control-tree-edits assurance-custom-framework-draft-create-and-delete assurance-custom-framework-get-update-and-delete assurance-custom-framework-publish-enable-disable assurance-environment-create-get-list-delete-lifecycle assurance-environment-description-update-and-delete assurance-environment-name-and-description-length-bounds assurance-list-frameworks-custom-versions-and-paging assurance-project-addressed-by-bare-environment-id assurance-project-create-get-list-delete-lifecycle assurance-s3-evidence-source-connection-lifecycle assurance-environment-tags-and-settings-update assurance-project-scope-lifecycle-in-own-environment assurance-project-update-resource-filters
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|GetEnvironment|2xx->2xx|$.environment.serviceRole
Issue-Key: assurance|GetEnvironment|2xx->2xx|$.environment.description
Issue-Key: assurance|GetFramework|2xx->2xx|$.framework.description
Issue-Key: assurance|GetProject|2xx->2xx|$.resourceFilters[*]
Issue-Related: 20261218T135005Z-assurance-framework-publish-leaves-status-pending-instead-of-transitioning.md
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: 45ac5e5342598784795728d1d9b3dc3cfe169110

# Environment framework and project updates not persisted and serviceRole omitted

> _Note: this issue was identified against the code base at commit `45ac5e5342598784795728d1d9b3dc3cfe169110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEnvironment

## Description
Reads in this emulator return stale or incomplete resource state: a modelled Environment member is never populated, and Update* operations report success without their changes being visible on the following read. 4 causes.

Cause 1 of 4 — GetEnvironment omits $.environment.serviceRole.
AWS: Smithy: Environment.serviceRole -> IamRoleArn @length 1..256 @pattern ^arn:aws[a-zA-Z-]*:iam::[0-9]{12}:role/.+$, documented as "The IAM role AWS Assurance assumes to discover and evaluate the account's resources. Not set for ORGANIZATION environments, which always use the AWS Assurance service-linked role (AWSServiceRoleForAssurance)". For a SINGLE_ACCOUNT environment created without an explicit role, the recorded response carries the service-linked role ARN `arn:aws:iam::<accountId>:role/aws-service-role/assurance.amazonaws.com/AWSServiceRoleForAssurance` (fixed path, with the account id from the caller's account).
Emulator: the member is absent from the environment body entirely.
Why: a client reading the environment's service role to render or validate the trust configuration gets nothing, and SDK fields that AWS always populates deserialize as null.
Fix: CreateEnvironment's state (default the service-linked role onto the stored environment) and GetEnvironment's serializer.
Traces: assurance-assessment-results-read-back#setup#2 and 19 more steps in the cluster (assurance-environment-create-get-list-delete-lifecycle#task#2, assurance-project-create-get-list-delete-lifecycle#task#2, assurance-custom-framework-publish-enable-disable#setup#2, ...).

Cause 2 of 4 — UpdateEnvironment's description change is not visible on the next GetEnvironment: the read still returns the description the environment was created with, together with the missing serviceRole of cause 1. AWS: Environment.description @length max 512; a successful update is reflected on the following read. Fix: the update operation's state mutation for environments. Traces: assurance-environment-description-update-and-delete#task#5; assurance-environment-tags-and-settings-update#task#11.

Cause 3 of 4 — UpdateFramework's title and description changes are not visible on the next GetFramework: both members still carry the create-time values. AWS: Framework.title @length max 256, Framework.description @length max 1024; an accepted update is reflected on the following read. Fix: the framework update handler's state mutation. Traces: assurance-custom-framework-get-update-and-delete#task#7.

Cause 4 of 4 — GetProject drops `service:` terms from a stored resource filter. AWS: Smithy: ResourceFilter is an opaque string @length max 1280 documented as "A resource filter that uses AWS Resource Explorer query syntax"; the string must be round-tripped verbatim. Recorded: the filter written at create/update time comes back with its `tag:`, `service:`, `region:` and `-region:` terms intact. Emulator: the returned filter string has the `service:...` term removed while the other terms survive, i.e. the filter is parsed and re-serialized with unrecognised terms dropped instead of being stored as an opaque string. Why: a client that reads back its scope sees a broader scope than it set, and a read-modify-write of the filter silently widens it. Fix: the project state's resource-filter storage (store/return the filter verbatim). Traces: assurance-project-scope-lifecycle-in-own-environment#task#7; assurance-project-update-resource-filters#task#4, #task#6.

## Evidence
Representative (cause 1), fixture assurance-assessment-results-read-back step setup#2, GetEnvironment, 200 expected and 200 received: $.environment.serviceRole missing (expected 'arn:aws:iam::<accountId>:role/aws-service-role/assurance.amazonaws.com/AWSServiceRoleForAssurance', got None); 20 affected steps.
Cause 2, assurance-environment-description-update-and-delete#task#5: $.environment.description value_mismatch (expected the updated description, got the create-time one) plus the same missing serviceRole.
Cause 3, assurance-custom-framework-get-update-and-delete#task#7: $.framework.title and $.framework.description both still the create-time values.
Cause 4, assurance-project-scope-lifecycle-in-own-environment#task#7: $.resourceFilters[0] expected 'tag:<k>=<v> service:s3,dynamodb region:us-west-2 -region:global', got 'tag:<k>=<v> region:us-west-2 -region:global'.
26 fixture steps across 4 clusters.

## Steps to Reproduce
1. Replay fixture assurance-assessment-results-read-back step setup#2: CreateEnvironment then GetEnvironment; observe $.environment.serviceRole is absent.
2. assurance-environment-description-update-and-delete#task#5: update the environment description, then GetEnvironment — the old description is returned.
3. assurance-custom-framework-get-update-and-delete#task#7: update a framework's title/description, then GetFramework — the old values are returned.
4. assurance-project-scope-lifecycle-in-own-environment#task#7: create a project whose resourceFilters entry contains a 'service:s3,dynamodb' term, then GetProject — the term is gone.
