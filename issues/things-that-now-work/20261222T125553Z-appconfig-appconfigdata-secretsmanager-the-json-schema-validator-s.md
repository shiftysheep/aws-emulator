Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__appconfigdata__secretsmanager.json-schema-validator-rejects-a-secret-version-outside-its-enum
Issue-Key: appconfig__appconfigdata__secretsmanager.json-schema-validator-rejects-a-secret-version-outside-its-enum|run#23|AssertionError|assert got == _SCHEMA_REFUSAL, f"expected {_SCHEMA_REFUSAL!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.appconfigdata#AppConfigData com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 182649e7fb82b86b25205ee4569c045663df50b8

# appconfig__appconfigdata__secretsmanager: the JSON_SCHEMA validator's refusal embeds emulator-authored validator prose instead of AWS's json-schema report (1 cause)

> _Note: this issue was identified against the code base at commit `182649e7fb82b86b25205ee4569c045663df50b8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeployment

## Description
One net-new root cause under `### appconfig__appconfigdata__secretsmanager`.

Cause 1 of 1: StartDeployment correctly refuses a secret version whose content violates the profile's JSON_SCHEMA validator, and correctly uses BadRequestException, but the validator report embedded in the Message is written in the emulator's own words instead of the json-schema validator report AWS returns.

AWS: Smithy: StartDeployment errors {BadRequestException 400, ConflictException 409, ResourceNotFoundException 404}; ConfigurationVersion required (@length 1..1024); CreateConfigurationProfile.Validators (@length 0..2) carries the JSON_SCHEMA Content. The model does not word the message, so: recorded behavior only — AppConfig refuses the deployment with code BadRequestException and a Message whose fixed text is "Could not build JSON schema from invalid input:\n " + <the validator's Content verbatim> + ".\n Original error message:\n" followed by the underlying draft-04 validator's own report, one bracketed entry per violation of the form `[message: "<validator finding>" - parent node: <json pointer>]`. For an enum violation the validator finding is `instance value ("<the offending value>") not found in enum (possible values: ["<allowed 1>","<allowed 2>",...])` — the fixed text is `instance value (`, `) not found in enum (possible values: [`, `])`, while the offending value comes from the secret version's content and the allowed values come from the schema's `enum` array, quoted and comma-separated with no spaces; the json pointer after `parent node: ` is the path of the failing member in the instance.

Emulator: same code (BadRequestException) and the same envelope, but the bracketed report reads `[message: "value must be one of 'standard', 'premium'" - parent node: /tier]` — i.e. the emulator writes its own `value must be one of <single-quoted, space-separated allowed values>` sentence, drops the offending instance value entirely, and uses single quotes and a different template from the json-schema validator AWS embeds. (`standard`/`premium`/`/tier` here are this recording's schema values filling the template, not part of it.)

Why: a client that parses or matches on the validator report — to show which member failed and which value was rejected, or to key retries/alerts on the finding text — cannot read the emulator's sentence: the rejected instance value is not in it at all, and any pattern written against AWS's `instance value (...) not found in enum (possible values: [...])` form never matches. Operators reading the refusal also lose the single most useful datum, the value that was rejected.

Fix: AppConfig's JSON_SCHEMA validator in the StartDeployment validation path — the component that renders a schema-validation failure into the BadRequestException Message must emit the json-schema validator's report format (instance value + enum possibilities, json pointer per finding) rather than hand-written prose.

Traces: appconfig__appconfigdata__secretsmanager.json-schema-validator-rejects-a-secret-version-outside-its-enum.

## Evidence
Check appconfig__appconfigdata__secretsmanager.json-schema-validator-rejects-a-secret-version-outside-its-enum, assertion at line 249:

expected ('BadRequestException', 'Could not build JSON schema from invalid input:\n {"$schema": "http://json-schema.org/draft-04/schema#", "type": "object", "properties": {"tier": {"type": "string", "enum": ["standard", "premium"]}}, "required": ["tier"]}.\n Original error message:\n[message: "instance value (\\"platinum\\") not found in enum (possible values: [\\"standard\\",\\"premium\\"])" - parent node: /tier]')

got      ('BadRequestException', 'Could not build JSON schema from invalid input:\n {"$schema": "http://json-schema.org/draft-04/schema#", "type": "object", "properties": {"tier": {"type": "string", "enum": ["standard", "premium"]}}, "required": ["tier"]}.\n Original error message:\n[message: "value must be one of \'standard\', \'premium\'" - parent node: /tier]')

The error code, the HTTP class and the envelope (the schema echo and the " Original error message:" lead-in) match; only the embedded validator finding diverges. The emulator's finding omits the rejected instance value ("platinum" in this run, taken from the secret version's content) and renders the enum possibilities as single-quoted, space-separated values instead of the double-quoted, comma-separated JSON array AWS's validator reports.

## Steps to Reproduce
1. CreateSecret with SecretString '{"tier": "standard"}' and a retrieval role trusting appconfig.amazonaws.com with secretsmanager:GetSecretValue on that secret.
2. CreateApplication, CreateEnvironment, and a zero-duration/zero-bake deployment strategy.
3. CreateConfigurationProfile with LocationUri='secretsmanager://<secret name>', RetrievalRoleArn=<that role>, Type='AWS.Freeform', Validators=[{Type:'JSON_SCHEMA', Content: a draft-04 schema requiring member 'tier' with enum ["standard","premium"]}].
4. StartDeployment at the secret's first VersionId — COMPLETE, and the data plane serves it.
5. PutSecretValue with '{"tier": "platinum"}' (outside the enum) and StartDeployment at the new VersionId.
6. Read the refusal: code BadRequestException is correct, but the Message's bracketed validator finding is the emulator's `value must be one of 'standard', 'premium'` instead of AWS's `instance value ("platinum") not found in enum (possible values: ["standard","premium"])`.
