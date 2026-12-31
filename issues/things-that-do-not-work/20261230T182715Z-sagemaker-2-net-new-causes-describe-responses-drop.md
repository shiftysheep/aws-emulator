Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-studio-user-profile-create-describe-delete
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-studio-user-profile-create-describe-delete sagemaker-job-schema-version-describe-relations
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeUserProfile|2xx->2xx|$.UserSettings.AutoMountHomeEFS
Issue-Key: sagemaker|DescribeJobSchemaVersion|2xx->2xx|$.JobConfigSchema
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 3db020753d80353d4f1d1ca632080de696005854

# sagemaker: 2 net-new causes - Describe responses drop or misshape a required UserSettings/JobConfigSchema output member

> _Note: this issue was identified against the code base at commit `3db020753d80353d4f1d1ca632080de696005854`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeUserProfile, DescribeJobSchemaVersion

## Description
TWO root causes, both from wire-fixture replay of trace set simparity-wire-aws-v1 against the booted emulator, both on SageMaker read operations that answer HTTP 200 with a response body whose modeled output member is missing or carries a document the recording does not describe. Neither cluster was marked as blocked by an unimplemented operation (stub_path empty) nor OWNED by an open issue (owned_by empty). They are numbered and EACH must be closed before this issue is submitted; the replay pointer covers both (Cause 1 in Issue-Trace/Issue-Step, Cause 2 in Issue-Trace-Ids).

=== Cause 1 of 2: DescribeUserProfile omits UserSettings.AutoMountHomeEFS entirely, so a profile that carries the user-profile default reports no auto-mount setting at all ===
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) models DescribeUserProfile.UserSettings -> com.amazonaws.sagemaker#UserSettings, whose member AutoMountHomeEFS targets the enum com.amazonaws.sagemaker#AutoMountHomeEFS with values Enabled | Disabled | DefaultAsDomain; its documentation states "Indicates whether auto-mounting of an EFS volume is supported for the user profile. The DefaultAsDomain value is only supported for user profiles. Do not use the DefaultAsDomain value when setting this parameter for a domain." Recorded behavior: DescribeUserProfile for a profile created inside a Studio domain reports UserSettings.AutoMountHomeEFS = 'DefaultAsDomain' - i.e. a profile that does not override the setting still has the member PRESENT in the describe payload, carrying the user-profile-only default that says the domain's value applies. The value is an enum member of the fixed set above, not a per-run value.
Emulator: the member is absent from the response. Replay reports `$.UserSettings.AutoMountHomeEFS: missing (expected 'DefaultAsDomain', got None)` on a 200/200 DescribeUserProfile, so the whole UserSettings projection serves no AutoMountHomeEFS key.
Why: a client that reads UserSettings.AutoMountHomeEFS to decide whether a profile auto-mounts its home EFS (a Studio provisioning tool, an infrastructure drift check, a CreateUserProfile/UpdateUserProfile round-trip that reads back what it set, or a typed SDK that treats the absent member as unset rather than as the domain default) sees no setting where AWS reports 'DefaultAsDomain' - the profile reads as having no auto-mount configuration, and a round-trip that re-submits the describe output silently drops the setting.
Fix: the DescribeUserProfile handler's output projection, services/service-com-amazonaws-sagemaker-sagemaker/src/ops/describe_user_profile.rs, together with the stored user-profile UserSettings it projects (src/state/user_profile.rs): a user profile whose settings do not override auto-mount must still report AutoMountHomeEFS, defaulting to 'DefaultAsDomain' for a profile, and an explicitly set Enabled/Disabled must be echoed back.
Traces: sagemaker-studio-user-profile-create-describe-delete#task#7.

=== Cause 2 of 2: DescribeJobSchemaVersion serves a hand-written draft-07 JSON Schema whose document does not match the schema the recording publishes for the job category/version ===
AWS: Smithy models DescribeJobSchemaVersion with required output members JobCategory (enum JobCategory: AgentRFT | SyntheticDataGeneration | DataQualityEvaluation | AgentRFTEvaluation | GenAIEvaluation | GapAnalysis | DataTransformation), JobConfigSchemaVersion (JobSchemaVersion, len 5..16, pattern ^\d+\.\d+\.\d+$) and JobConfigSchema (JobConfigDocument, a string of length 1..262144); its only modeled error is ResourceNotFound (HTTP 400). The model constrains JobConfigSchema only as a bounded string, so the document's CONTENT is recorded behavior only: the recording publishes, for the requested JobCategory and JobConfigSchemaVersion, the schema document AWS actually serves for that category, and the replay asserts that document's shape rather than a literal byte string.
Emulator: the response is 200 but the document diverges - replay reports `$.JobConfigSchema: value_mismatch (expected '<shaped-not-asserted>', got '{"$schema":"http://json-schema.org/draft-07/schema#","title":"Agent reinforcement fine-tuning job configuration","type":"object","properties":{"AgentConfig":...,"InputDataConfig":...,"ModelPackageConfig":...,"OutputDataConfig":...,"TrainingConfig":...},"required":["AgentConfig","InputDataConfig","ModelPackageConfig","OutputDataConfig","TrainingConfig"],"additionalProperties":false}')`. That is the single hard-coded draft-07 document the emulator keeps for the job-config schema (the handler's own doc comment says it "reports the JSON schema ... the one crate::state::job_config_schema states and CreateJob admits a document against"), served regardless of the category/version pair requested, and its shape is not the shape the recorded document has. Hypothesis: the emulator publishes the schema it validates CreateJob against instead of the schema the service publishes, so one local document stands in for every (JobCategory, JobConfigSchemaVersion) pair the operation can be asked about.
Why: the whole point of this operation is that a client validates its JobConfigDocument against the published schema before calling CreateJob. A client that fetches the schema and validates against it accepts or rejects a configuration on different grounds than AWS would - a document AWS's schema admits can be rejected locally (and vice versa), and a code generator or form builder driven off the published schema produces the wrong configuration surface. Because the same document is returned for every category, per-category differences vanish entirely.
Fix: the DescribeJobSchemaVersion handler and the schema catalog it reads, services/service-com-amazonaws-sagemaker-sagemaker/src/ops/describe_job_schema_version.rs with crate::state::job_config_schema (src/state/), which must publish, per (JobCategory, JobConfigSchemaVersion), the schema document the service publishes for that pair - keeping the CreateJob admission check consistent with it - rather than one hand-written draft-07 document for all of them.
Traces: sagemaker-job-schema-version-describe-relations#task#2, sagemaker-job-schema-version-describe-relations#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, /__admin/health 200; 290 fixtures replayed, 2132 steps, 1984 passed, score 93.1%). Both clusters below carry stub_path="" and owned_by=[] - neither is already filed.

Cause 1 - divergence_key `service=sagemaker|DescribeUserProfile|status=200->200|keys=$.UserSettings.AutoMountHomeEFS`, verdict mismatch:
  fixture_id: sagemaker-studio-user-profile-create-describe-delete, step_key: task#7, affected_count 1.
  Expected status 200, actual status 200.
  detail: `$.UserSettings.AutoMountHomeEFS: missing (expected 'DefaultAsDomain', got None)`.
  Expected: the 200 DescribeUserProfile body contains UserSettings.AutoMountHomeEFS with the enum value 'DefaultAsDomain' (one of Enabled | Disabled | DefaultAsDomain).
  Actual: the member is absent from UserSettings.
  Smithy: DescribeUserProfile output member UserSettings -> UserSettings; UserSettings.AutoMountHomeEFS -> AutoMountHomeEFS enum [Enabled, Disabled, DefaultAsDomain], documented as "The DefaultAsDomain value is only supported for user profiles."
  Source: services/service-com-amazonaws-sagemaker-sagemaker/src/ops/describe_user_profile.rs ("This is the ONLY file to touch for this operation"), src/state/user_profile.rs.

Cause 2 - divergence_key `service=sagemaker|DescribeJobSchemaVersion|status=200->200|keys=$.JobConfigSchema`, verdict mismatch:
  fixture_id: sagemaker-job-schema-version-describe-relations, step_key: task#2, affected_count 2 (task#2 and task#3 of the same fixture).
  Expected status 200, actual status 200.
  detail: `$.JobConfigSchema: value_mismatch (expected '<shaped-not-asserted>', got '{"$schema":"http://json-schema.org/draft-07/schema#","title":"Agent reinforcement fine-tuning job configuration","type":"object","properties":{"AgentConfig":{"type":"object",..."MaxTurns":{"type":"integer","minimum":1}},"InputDataConfig":{..."S3Uri":{"type":"string","pattern":"^(https|s3)://([^/]+)/?(.*)$","maxLength":1024}},"ModelPackageConfig":{..."BaseModel":{"type":"string","minLength":1}},"OutputDataConfig":{...},"TrainingConfig":{..."Epochs":{"type":"integer","minimum":1}}},"required":["AgentConfig","InputDataConfig","ModelPackageConfig","OutputDataConfig","TrainingConfig"],"additionalProperties":false}')`.
  Expected: the JobConfigSchema document the recording publishes for the requested (JobCategory, JobConfigSchemaVersion) pair, asserted by shape.
  Actual: one fixed hand-written draft-07 "Agent reinforcement fine-tuning job configuration" document whose shape does not match it, served for the pairs both steps request.
  Smithy: DescribeJobSchemaVersion output = {JobCategory (required, enum JobCategory), JobConfigSchemaVersion (required, len 5..16, pattern ^\\d+\\.\\d+\\.\\d+$), JobConfigSchema (required, JobConfigDocument string len 1..262144)}; errors = [ResourceNotFound, HTTP 400]. The model does not constrain the document's content, so its content is recorded behavior only.
  Source: services/service-com-amazonaws-sagemaker-sagemaker/src/ops/describe_job_schema_version.rs:3-8 (states the published schema is "the one crate::state::job_config_schema states and CreateJob admits a document against").

## Steps to Reproduce
Against the booted emulator with an AWS SDK/CLI pointed at it (region and account as the harness signs for):

Cause 1 (replay fixture sagemaker-studio-user-profile-create-describe-delete, step task#7): CreateDomain(DomainName=<name>, AuthMode='IAM', DefaultUserSettings={'ExecutionRole': <role arn>}, VpcId=<vpc>, SubnetIds=[<two subnets>]); wait for DescribeDomain Status='InService'; CreateUserProfile(DomainId=<id>, UserProfileName=<profile>, UserSettings={'ExecutionRole': <role arn>}) WITHOUT setting AutoMountHomeEFS; then DescribeUserProfile(DomainId=<id>, UserProfileName=<profile>). Expected: 200 with UserSettings.AutoMountHomeEFS = 'DefaultAsDomain'. Observed: 200 with no AutoMountHomeEFS key in UserSettings at all. Repeat with CreateUserProfile(UserSettings={'AutoMountHomeEFS': 'Enabled'}) - the describe must echo 'Enabled'.

Cause 2 (replay fixture sagemaker-job-schema-version-describe-relations, steps task#2 and task#3): call ListJobSchemaVersions / DescribeJobSchemaVersion(JobCategory='AgentRFT', JobConfigSchemaVersion=<a published version matching ^\\d+\\.\\d+\\.\\d+$>) and then the same for the other category/version pair the fixture walks. Expected: 200 whose JobConfigSchema is the schema document the service publishes for THAT (category, version) pair. Observed: 200 whose JobConfigSchema is always the same hard-coded draft-07 document titled 'Agent reinforcement fine-tuning job configuration' with required [AgentConfig, InputDataConfig, ModelPackageConfig, OutputDataConfig, TrainingConfig] and additionalProperties:false, whose shape does not match the recorded document. Validate a JobConfigDocument that the published schema admits and submit it to CreateJob to confirm the published schema and the admission check agree.
