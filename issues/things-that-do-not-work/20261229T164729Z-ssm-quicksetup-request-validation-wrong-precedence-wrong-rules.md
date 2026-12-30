Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-quicksetup-create-configuration-manager-parameter-value-length
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-quicksetup-create-configuration-manager-parameter-value-length ssm-quicksetup-create-configuration-manager-tag-value-length ssm-quicksetup-create-manager-type-version-length ssm-quicksetup-list-configuration-managers-filter-key-length ssm-quicksetup-update-configuration-definition-parameter-key-length ssm-quicksetup-update-manager-arn-path-shape ssm-quicksetup-update-manager-description-pattern-bounds
Issue-Shape-Id: com.amazonaws.ssmquicksetup#QuickSetup
Issue-Key: ssm-quicksetup|CreateConfigurationManager|4xx->4xx|$.message
Issue-Key: ssm-quicksetup|CreateConfigurationManager|4xx->4xx|$.Message
Issue-Key: ssm-quicksetup|ListConfigurationManagers|4xx->4xx|$.Message
Issue-Key: ssm-quicksetup|ListConfigurationManagers|2xx->4xx|$.ConfigurationManagersList
Issue-Key: ssm-quicksetup|ListConfigurationManagers|2xx->4xx|status
Issue-Key: ssm-quicksetup|UpdateConfigurationDefinition|4xx->4xx|$.message
Issue-Key: ssm-quicksetup|UpdateConfigurationDefinition|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: ssm-quicksetup|UpdateConfigurationDefinition|4xx->4xx|status
Issue-Key: ssm-quicksetup|UpdateConfigurationManager|4xx->4xx|$.message
Issue-Key: ssm-quicksetup|UpdateConfigurationManager|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: ssm-quicksetup|UpdateConfigurationManager|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.ssmquicksetup#QuickSetup
Issue-Trace-Services: com.amazonaws.ssmquicksetup#QuickSetup
Issue-Commit: 9beeae5c0cf5d0817f8674491b3ebd1503922019

# ssm-quicksetup request validation: wrong precedence, wrong rules and wrong ValidationException text

> _Note: this issue was identified against the code base at commit `9beeae5c0cf5d0817f8674491b3ebd1503922019`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationManager

## Description
The ssm-quicksetup (sdkId "SSM QuickSetup", restJson1) emulator diverges from AWS across the whole 400-validation path: it validates in the wrong ORDER relative to authentication and resource lookup, it enforces RULES AWS does not enforce (and misses one AWS does), and it renders ValidationException messages that are not the text AWS emits. Seven distinct causes, all on the same request-validation path. A fixer must close all seven before submitting.

Cause 1 of 7 — CreateConfigurationManager does not aggregate multiple constraint violations into one AWS-shaped message.
AWS: Smithy — ConfigurationDefinitionInput.Type is @required String with @pattern ^[a-zA-Z0-9_\-.:/]{3,200}$; ConfigurationParametersMap value is @length max 40960; TagsMap value is @length max 256; the operation's modelled client error is ValidationException (httpError 400), whose body carries the message under the lowercase key `message` on this path. When a single request breaks more than one constraint, AWS answers ONE ValidationException whose message is the fixed frame "<N> validation errors detected: " followed by every violation joined by "; ", each violation being "Value '<value>' at '<memberPath>' failed to satisfy constraint: <constraint sentence>". N is the number of violations; <memberPath> is the lowerCamel wire path with list indices and map entries spelled out (e.g. configurationDefinitions.1.member.type); <value> is the rejected value echoed IN FULL from the request; the constraint sentence is derived from the model ("Member must satisfy regular expression pattern: <pattern without ^/$ anchors>", "Member must have length less than or equal to <max>", ...). The recorded AWS response is 400 with a message beginning "2 validation errors detected:" and naming both the definition type pattern violation and the over-long parameter value.
Emulator: answers 400 but $.message is not that aggregate — the count prefix and the two concatenated violations with their fully echoed values are not reproduced.
Why: clients and operators read this message to learn WHICH members are wrong; an emulator that reports a different (or single) violation hides the remaining ones, so a caller fixes one field, retries and fails again, and any assertion on the documented message frame fails.
Fix: the shared ValidationException message builder behind CreateConfigurationManager's input validation — it must collect every violation for a request and render the "<N> validation error(s) detected: ..." frame, not stop at the first.
Traces: ssm-quicksetup-create-configuration-manager-parameter-value-length#task#2 (representative), plus ssm-quicksetup-create-configuration-manager-tag-value-length#task#2, ssm-quicksetup-create-manager-type-version-length#task#1, #task#2, #task#3.

Cause 2 of 7 — the echoed value in a ValidationException message is truncated instead of reproduced in full.
AWS: Smithy — UpdateConfigurationManager.Description is String with @pattern ^.{0,512}$. A description that breaks it is rejected 400 ValidationException with message "1 validation error detected: Value '<value>' at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: .{0,512}". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the rejected value exactly as the request sent it, the member path, and the pattern taken from the model with its anchors stripped. The whole value is echoed however long it is.
Emulator: truncates the echoed value and appends an elision marker of the form "... [<n> bytes]" (the recorded run shows "... [513 bytes]"), so the message is a different string from the one AWS returns; everything else about the response is right.
Why: a client comparing or logging the rejected value gets a mutilated value, and any consumer matching the documented message does not match.
Fix: the same ValidationException message builder — echo the offending value verbatim, with no length cap or elision marker.
Traces: ssm-quicksetup-update-manager-description-pattern-bounds#task#1.

Cause 3 of 7 — CreateConfigurationManager invents a configuration-type catalog check and skips AWS's required deployment-target check.
AWS: the model constrains ConfigurationDefinitionInput.Type only by @pattern ^[a-zA-Z0-9_\-.:/]{3,200}$ — there is no enum of accepted types and no modelled "unknown type" error, so the type catalog is recorded behavior only. The recording shows AWS does NOT gate Type against the types ListQuickSetupTypes publishes: given a definition whose Type names no published type AND whose Parameters omit both TargetAccounts and TargetOrganizationalUnits, AWS answers 400 with Message exactly "Either TargetAccounts or TargetOrganizationalUnits must be defined in parameters." — entirely fixed text, no variable parts. AWS validates the required deployment-target parameters; it does not reject the type.
Emulator: answers 400 but with its own prose under $.Message — "ConfigurationDefinitions.Type must name a Quick Setup configuration type this service offers (one of the types ListQuickSetupTypes publishes), got '<type>'" — applying a rule AWS does not apply and wording AWS never emits, while the missing-targets rule AWS does apply is never reached.
Why: a client deploying a type the emulator's catalog does not list is hard-failed where the real service proceeds, and a client that genuinely forgot TargetAccounts/TargetOrganizationalUnits is never told what to add.
Fix: CreateConfigurationManager's definition validation — drop the type-catalog rejection and enforce the deployment-target parameter requirement with AWS's message.
Traces: ssm-quicksetup-create-manager-type-version-length#task#4.

Cause 4 of 7 — ListConfigurationManagers publishes the wrong accepted-filter-key catalog in its rejection message.
AWS: Smithy — Filter.Key is @required String, @length max 128, @pattern ^[A-Za-z0-9+=@_\/\s-]*$; error ValidationException (400). Recorded behavior: the only filter key this operation accepts is ConfigurationType, and any other key is rejected 400 with Message exactly "Allowed filters are: [ConfigurationType]" — all fixed text, the bracketed list being this operation's accepted-key catalog.
Emulator: answers 400 with its own wording, "Filters carries key '<key>', which this operation does not filter on; accepted keys are [Name, Description]" — a different sentence naming a different catalog (Name, Description instead of ConfigurationType).
Why: the message is the only place a caller learns which keys exist, so a caller is pointed at keys the real service refuses and away from the one it accepts. (The open issue 20261029T180337Z-ssm-quicksetup-listconfigurationmanagers-maintainability only reworded the comment justifying MANAGER_FILTER_KEYS = ["Name", "Description"]; it does not correct the catalog and does not carry this replay key.)
Fix: the ListConfigurationManagers filter-key catalog in the crate's state module plus that operation's filter validation message.
Traces: ssm-quicksetup-list-configuration-managers-filter-key-length#task#1.

Cause 5 of 7 — the same wrong catalog makes a valid ConfigurationType filter fail instead of returning an empty page.
AWS: ListConfigurationManagers returns 200 with ConfigurationManagersList present (an empty list when nothing matches) for a filter on an accepted key — the output shape models ConfigurationManagersList as a list and the operation is @paginated over it, so a no-match query is an empty page, not an error.
Emulator: answers 400 and omits ConfigurationManagersList entirely (expected 200 with [], got 400 with no list member), because the requested key is not in its [Name, Description] catalog.
Why: a client that filters on the service's only real filter key cannot list at all — a no-match listing surfaces as a client error instead of an empty result, breaking pagination loops.
Fix: same component as cause 4 — once ConfigurationType is an accepted key, the filtered listing must return 200 with an empty ConfigurationManagersList when nothing matches.
Traces: ssm-quicksetup-list-configuration-managers-filter-key-length#task#3.

Cause 6 of 7 — UpdateConfigurationDefinition resolves the manager before validating input, so a 400 arrives as a 404.
AWS: Smithy — UpdateConfigurationDefinition.Parameters targets ConfigurationParametersMap whose key is @length min 1 max 256 with @pattern ^[A-Za-z0-9+=@_\/\s-]+$; the operation models both ValidationException (400) and ResourceNotFoundException (404). Framework input validation runs BEFORE resource resolution: a request carrying an over-long parameter map key against a ManagerArn that does not exist is answered 400 ValidationException with message "1 validation error detected: Value '{<key>=<value>}' at 'parameters' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [A-Za-z0-9+=@_\/\s-]+]". Fixed text: the "1 validation error detected: Value '" frame, "' at '", "' failed to satisfy constraint: Map keys must satisfy constraint: " and the bracketed constraint list in that order; variable parts: the rendered map entry from the request and the member path.
Emulator: answers 404 ResourceNotFoundException (x-amzn-errortype: ResourceNotFoundException) with a manager-not-found message — it looks the manager up first and never validates the parameter map.
Why: 400 and 404 drive entirely different client handling — a caller told NotFound retries or recreates the manager, when the real fault is a malformed parameter key it would have been told about.
Fix: UpdateConfigurationDefinition's handler ordering — run input validation (path labels and body constraints) before any state lookup.
Traces: ssm-quicksetup-update-configuration-definition-parameter-key-length#task#2, plus #task#3.

Cause 7 of 7 — UpdateConfigurationManager validates input before rejecting an unauthenticated request, so a 401 arrives as a 400.
AWS: recorded behavior only (the model's authScheme is sigv4 and no 401 is modelled on the operation): the recorded request is answered 401 with body message exactly "Unauthorized" — fixed text, no variable parts, and the error-type header is not asserted — even though its ManagerArn path label does not satisfy the modelled @pattern ^arn:aws:ssm-quicksetup:([^:]+):(\d{12}):configuration-manager/[0-9a-fA-F]{8}\b-[0-9a-fA-F]{4}\b-[0-9a-fA-F]{4}\b-[0-9a-fA-F]{4}\b-[0-9a-fA-F]{12}$. Hypothesis: the authentication/authorization decision is taken before the request is parsed and validated, so a request lacking a usable credential never reaches label validation.
Emulator: answers 400 ValidationException with "1 validation error detected: Value '<managerArn>' at 'managerArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws:ssm-quicksetup:([^:]+):(\d{12}):configuration-manager/..." and sets x-amzn-errortype: ValidationException.
Why: a caller with a credential problem is told its ARN is malformed, so it rewrites the ARN instead of fixing its signing — and an authorization regression in a client is silently reported as a shape error.
Fix: the UpdateConfigurationManager request pipeline — the auth rejection must precede httpLabel/body validation.
Traces: ssm-quicksetup-update-manager-arn-path-shape#task#1, plus #task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 (16 fixtures, 68 steps, 49 passed, 19 mismatched, score 72.1%; emulator_up=true, bootstrap_signal=false). Every cause below is a reported mismatch cluster, none carrying stub_path or owned_by.

Cause 1 — ssm-quicksetup-create-configuration-manager-parameter-value-length#task#2, CreateConfigurationManager, divergence_key "service=ssm-quicksetup|CreateConfigurationManager|status=400->400|keys=$.message", 5 further affected steps. Expected vs actual: status 400 both; $.message value_mismatch — expected begins "2 validation errors detected: Value 'ab' at 'configurationDefinitions.1.member.type' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_\-.:/]{3,200}; Value '{TargetType=vvvv...}' ..." (two violations, full values), actual does not reproduce that aggregate.

Cause 2 — ssm-quicksetup-update-manager-description-pattern-bounds#task#1, UpdateConfigurationManager, status 400 both, keys=$.message. Expected: "1 validation error detected: Value 'qqq...<full 513-byte value>' at 'description' failed to satisfy constraint: Member must satisfy regular expression pattern: .{0,512}". Actual: same sentence but the value is cut and marked "... [513 bytes]".

Cause 3 — ssm-quicksetup-create-manager-type-version-length#task#4, CreateConfigurationManager, status 400 both, keys=$.Message. Expected 'Either TargetAccounts or TargetOrganizationalUnits must be defined in parameters.'; actual "ConfigurationDefinitions.Type must name a Quick Setup configuration type this service offers (one of the types ListQuickSetupTypes publishes), got 'sim2real-absent-type'".

Cause 4 — ssm-quicksetup-list-configuration-managers-filter-key-length#task#1, ListConfigurationManagers, status 400 both, keys=$.Message. Expected 'Allowed filters are: [ConfigurationType]'; actual "Filters carries key 'kkkk...', which this operation does not filter on; accepted keys are [Name, Description]".

Cause 5 — ssm-quicksetup-list-configuration-managers-filter-key-length#task#3, ListConfigurationManagers, divergence_key "...|status=200->400|keys=$.ConfigurationManagersList,status". Expected status 200 with $.ConfigurationManagersList = []; actual 400 with the member missing (None).

Cause 6 — ssm-quicksetup-update-configuration-definition-parameter-key-length#task#2 (and #task#3), UpdateConfigurationDefinition, divergence_key "...|status=400->404|keys=$.message,$headers.x-amzn-errortype,status". Expected 400 with "1 validation error detected: Value '{ppp...=x}' at 'parameters' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [A-Za-z0-9+=@_\/\s-]+]"; actual 404 with 'Quick setup manager with arn: <arn> could not be found.' and x-amzn-errortype: ResourceNotFoundException.

Cause 7 — ssm-quicksetup-update-manager-arn-path-shape#task#1 (and #task#2), UpdateConfigurationManager, divergence_key "...|status=401->400|keys=$.message,$headers.x-amzn-errortype,status". Expected 401 with $.message 'Unauthorized'; actual 400 with "1 validation error detected: Value '<arn>' at 'managerArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws:ssm-quicksetup:([^:]+):(\d{12}):configuration-manager/[0-9a-fA-F]{8}\b-..." and x-amzn-errortype: ValidationException.

Model evidence (services/service-com-amazonaws-ssmquicksetup-quicksetup/smithy-model/com-amazonaws-ssmquicksetup-quicksetup.json): smithy_query(query="shape", shape="ConfigurationDefinitionInput") -> Type @required @pattern ^[a-zA-Z0-9_\-.:/]{3,200}$; shape="ConfigurationParametersMap" -> key @length 1..256 @pattern ^[A-Za-z0-9+=@_\/\s-]+$, value @length max 40960; shape="Filter" -> Key @required @length max 128; shape="ValidationException" -> httpError 400, shape="ResourceNotFoundException" -> httpError 404; smithy_query(query="operation", operation="UpdateConfigurationManager") -> Description @pattern ^.{0,512}$, ManagerArn @httpLabel with the UUID ARN pattern; operation="ListConfigurationManagers" -> @paginated items ConfigurationManagersList.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 against it (replay_wire_corpus).
3. Cause 1: replay ssm-quicksetup-create-configuration-manager-parameter-value-length step task#2 — POST /configurationManager with a definition whose Type breaks ^[a-zA-Z0-9_\-.:/]{3,200}$ AND a Parameters value over its modelled length; AWS returns one 400 whose message starts "2 validation errors detected:" and lists both violations, the emulator's $.message differs.
4. Cause 2: replay ssm-quicksetup-update-manager-description-pattern-bounds step task#1 — PUT /configurationManager/{ManagerArn} with a Description longer than 512 characters; the emulator's message elides the echoed value as "... [<n> bytes]".
5. Cause 3: replay ssm-quicksetup-create-manager-type-version-length step task#4 — POST /configurationManager with a definition whose Type is not a published Quick Setup type and whose Parameters omit both TargetAccounts and TargetOrganizationalUnits; expect 'Either TargetAccounts or TargetOrganizationalUnits must be defined in parameters.', observe the emulator's type-catalog prose.
6. Causes 4 and 5: replay ssm-quicksetup-list-configuration-managers-filter-key-length steps task#1 and task#3 — POST /listConfigurationManagers with an unaccepted Filters key (expect 'Allowed filters are: [ConfigurationType]'), then with a ConfigurationType filter matching nothing (expect 200 and ConfigurationManagersList: []); the emulator names [Name, Description] and answers 400 to the second.
7. Cause 6: replay ssm-quicksetup-update-configuration-definition-parameter-key-length steps task#2 and task#3 — PUT /configurationDefinition/{ManagerArn}/{Id} for a manager that does not exist, with a Parameters map key longer than 256 characters; expect 400 ValidationException, observe 404 ResourceNotFoundException.
8. Cause 7: replay ssm-quicksetup-update-manager-arn-path-shape steps task#1 and task#2 — PUT /configurationManager/{ManagerArn} exactly as recorded (credential-less) with a ManagerArn that does not match the modelled UUID ARN pattern; expect 401 with message 'Unauthorized', observe 400 ValidationException.
