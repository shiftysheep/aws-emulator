Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__ssm.application-configuration-document-without-a-schema-rejected
Issue-Key: appconfig__ssm.application-configuration-document-without-a-schema-rejected|run#35|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.ssm#AmazonSSM
Issue-Commit: 0c3f2cd7495bcc4ac61b104d4fc1bbb82f042625

# appconfig: ValidateConfiguration's not-found refusal for an ssm-document configuration version is worded in the emulator's own terms instead of AWS's 'Document ssm-document://<name>, version <n> not found' (1 cause)

> _Note: this issue was identified against the code base at commit `0c3f2cd7495bcc4ac61b104d4fc1bbb82f042625`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateConfiguration

## Description
One net-new root cause under `### appconfig__ssm`.

Cause 1 of 1: ValidateConfiguration against a configuration profile whose LocationUri is `ssm-document://<document>`, for a ConfigurationVersion the document never minted, is refused with the right status and the right error code but with a Message built from the emulator's internal resolution failure rather than AWS's refusal template.

AWS: Smithy (com.amazonaws.appconfig#AmazonAppConfig): ValidateConfiguration POST /applications/{ApplicationId}/configurationprofiles/{ConfigurationProfileId}/validators, success code 204, input member ConfigurationVersion (target Version, httpQuery `configuration_version`, required, @length 1..1024); modeled errors {BadRequestException 400, InternalServerException 500, ResourceNotFoundException 404}. The model does not word the message, so: recorded behavior only — validating a configuration version that does not exist in the profile's SSM-document source is refused with code ResourceNotFoundException and a Message whose FIXED text is "Document ", then ", version ", then " not found"; the VARIABLE parts are the profile's LocationUri (`ssm-document://<document name>`, taken from state) and the ConfigurationVersion from the request. AWS words the failure as the named document-at-version not existing; it does not mention the configuration profile, and it does not leak the upstream SSM document-version diagnostic.

Emulator: code ResourceNotFoundException (correct) with Message "Configuration version '<requested version>' of configuration profile '<profile id>' could not be retrieved from ssm-document://<document name>: Document version: <requested version> is invalid, latest version is <latest version>" — a different template entirely: it leads with "Configuration version", quotes the generated configuration-profile id, says "could not be retrieved from", and then appends the raw SSM-side "Document version: N is invalid, latest version is M" text. (The profile id, document name and version numbers in the recording are per-run values filling that template, not requirements.)

Why: a client or operator that classifies AppConfig's source-not-found refusal by its message — including this check, which compares the whole (code, message) pair against AWS's wording — cannot match it, so error-handling branches keyed on AppConfig's "Document ... not found" refusal never fire even though status 404 and code ResourceNotFoundException are right. The emulator also exposes an internal profile id and an upstream SSM diagnostic that AWS does not put on the wire.

Fix: the ValidateConfiguration handler's ssm-document source-resolution path in the AppConfig service — the message construction for the ResourceNotFoundException raised when ConfigurationVersion does not resolve against the SSM document must use AWS's "Document <LocationUri>, version <ConfigurationVersion> not found" template and must not wrap the upstream SSM error text.

Related: 20261222T125553Z-appconfig-secretsmanager-startdeployment-s-not-found-refusal-for.md (open) reports the same class of defect for StartDeployment on a `secretsmanager://` profile; it names a different operation and a different source type and does not cover this one.

Traces: appconfig__ssm.application-configuration-document-without-a-schema-rejected.

## Evidence
Check appconfig__ssm.application-configuration-document-without-a-schema-rejected, assertion at check line 188 (`assert refused == (...)`):

AssertionError: AppConfig validating the never-stored version 2 returned ('ResourceNotFoundException', "Configuration version '2' of configuration profile 'algcbw8' could not be retrieved from ssm-document://sim2real-xsvc-acd-831b8767f4a7: Document version: 2 is invalid, latest version is 1")

Expected (code, message): ('ResourceNotFoundException', 'Document ssm-document://<document name>, version 2 not found').

Fixed text of the expected message: "Document ", ", version ", " not found". Variable parts: the document name (from the profile's LocationUri in state) and the version number (from the request's `configuration_version`). The profile id `algcbw8`, the document name `sim2real-xsvc-acd-831b8767f4a7` and the "latest version is 1" clause in the emulator's message are this run's values / internal detail, not part of any requirement.

Everything earlier in the check passes: the ApplicationConfiguration document with no Requires is refused ValidationException, the schema-requiring document is created at version 1, a schema-violating UpdateDocument is refused InvalidDocumentContent, and ValidateConfiguration of version 1 answers HTTP 204. Only the version-2 refusal's wording diverges.

## Steps to Reproduce
1. ssm.CreateDocument an ApplicationConfigurationSchema document (JSON schema requiring `retries` >= 0).
2. ssm.CreateDocument an ApplicationConfiguration document with Content '{"retries": 3}' and Requires=[{Name: <schema>, Version: '1'}] — it is created at DocumentVersion '1'.
3. iam.CreateRole trusting appconfig.amazonaws.com with ssm:GetDocument on both document ARNs.
4. appconfig.CreateApplication, then appconfig.CreateConfigurationProfile with LocationUri='ssm-document://<document name>' and RetrievalRoleArn=<that role>.
5. appconfig.ValidateConfiguration with ConfigurationVersion='1' — answers HTTP 204 as expected.
6. appconfig.ValidateConfiguration with ConfigurationVersion='2' (a version the document never had). Observe the refusal: code ResourceNotFoundException as expected, but Message is "Configuration version '2' of configuration profile '<profile id>' could not be retrieved from ssm-document://<doc>: Document version: 2 is invalid, latest version is 1" instead of "Document ssm-document://<doc>, version 2 not found".
