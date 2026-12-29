Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-request-environment-info-info-type-outside-enum
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-request-environment-info-info-type-outside-enum request-environment-info-info-type-unchecked elasticbeanstalk-retrieve-environment-info-unknown-name-answered-before-info-type-enum elasticbeanstalk-terminate-environment-name-above-max elasticbeanstalk-update-environment-application-and-environment-name-above-max
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|RequestEnvironmentInfo|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticbeanstalk|RequestEnvironmentInfo|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|RetrieveEnvironmentInfo|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticbeanstalk|RetrieveEnvironmentInfo|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|TerminateEnvironment|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticbeanstalk|UpdateEnvironment|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# Environment-not-found is reported with the wrong code and wording, and infoType enum validation preempts it

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RequestEnvironmentInfo

## Description
5 causes, all in how the emulator reports an environment that does not exist and how it orders that check against input validation of InfoType. The shared fault: the emulator enforces an InfoType enum rejection that AWS does not enforce on the wire, and where it does report a missing environment it uses its own message template instead of AWS's.

Cause 1 of 5 — RequestEnvironmentInfo rejects an off-enum InfoType instead of reporting the unknown environment.
AWS: Smithy: RequestEnvironmentInfo.InfoType targets EnvironmentInfoType (enum values tail|bundle|analyze) and is @required, but the awsQuery wire protocol does not reject an unmodelled value for it; the recording shows AWS resolving the environment first and answering HTTP 400 with Error.Type=Sender, Error.Code=InvalidParameterValue and Error.Message "No Environment found for EnvironmentName = '<environmentName>'." — fixed text "No Environment found for EnvironmentName = " and the trailing ".", with <environmentName> taken verbatim from the request's EnvironmentName member and wrapped in single quotes.
Emulator: HTTP 400 with Error.Code=ValidationError and Error.Message "1 validation error detected: Value 'logs' at 'infoType' failed to satisfy constraint: Member must satisfy enum value set: [bundle, analyze, tail]". The environment lookup is never reached.
Why: a client that catches InvalidParameterValue to detect a missing/not-yet-created environment sees ValidationError instead and treats a recoverable "environment not ready" as a malformed request; worse, a request with a perfectly valid InfoType and a missing environment is reported as a client-side enum problem, so retry/wait logic never engages.
Fix: the RequestEnvironmentInfo handler's validation stage — drop the InfoType enum check and let environment resolution produce the InvalidParameterValue error.
Traces: elasticbeanstalk-request-environment-info-info-type-outside-enum#task#1 (cluster also covers task#3, task#4 of the same fixture and request-environment-info-info-type-unchecked#task#1).

Cause 2 of 5 — RetrieveEnvironmentInfo has the same inverted order.
AWS: Smithy: RetrieveEnvironmentInfo.InfoType targets the same EnvironmentInfoType enum; recorded behavior shows HTTP 400 Error.Code=InvalidParameterValue, Error.Message "No Environment found for EnvironmentName = '<environmentName>'." for an unknown environment even when InfoType is outside the modelled value set.
Emulator: HTTP 400 Error.Code=ValidationError, Error.Message "1 validation error detected: Value 'summary' at 'infoType' failed to satisfy constraint: Member must satisfy enum value set: [bundle, analyze, tail]".
Why: identical to cause 1 — the error code a caller branches on is wrong, and the message names the wrong member as the problem.
Fix: the RetrieveEnvironmentInfo handler's validation stage.
Traces: elasticbeanstalk-retrieve-environment-info-unknown-name-answered-before-info-type-enum#task#2.

Cause 3 of 5 — the InfoType enum check is also appended to otherwise-correct validation reports.
AWS: recorded behavior only: with EnvironmentName='eb3' (below the modelled @length min of 4 on EnvironmentName) and InfoType='summary', AWS reports exactly one validation error — HTTP 400 with Error.Message "1 validation error detected: Value 'eb3' at 'environmentName' failed to satisfy constraint: Member must have length greater than or equal to 4". InfoType is not validated against the enum at all. Fixed text is "<n> validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint: ..."; the count, value and member name come from the request.
Emulator: HTTP 400 with "2 validation errors detected: Value 'eb3' at 'environmentName' failed to satisfy constraint: Member must have length greater than or equal to 4; Value 'summary' at 'infoType' failed to satisfy constraint: Member must satisfy enum value set: [bundle, analyze, tail]" — an extra clause and therefore a wrong leading count.
Why: a client that parses the validation report to map errors back to form fields is told a second, non-existent field is invalid, and the "N validation errors detected" count it keys off is wrong.
Fix: the RequestEnvironmentInfo input validator — remove InfoType from the set of validated members.
Traces: request-environment-info-info-type-unchecked#task#3.

Cause 4 of 5 — TerminateEnvironment's not-found message is not AWS's.
AWS: Smithy: TerminateEnvironment.EnvironmentName targets EnvironmentName @length min 4 max 40; the modelled error list carries only InsufficientPrivilegesException, so a missing environment is the service-common InvalidParameterValue. Recorded behavior: HTTP 400, Error.Code=InvalidParameterValue, Error.Message "No Environment found for EnvironmentName = '<environmentName>'." — the fixed text is "No Environment found for EnvironmentName = " plus the single-quoted name from the request and a trailing period; no account id appears.
Emulator: HTTP 400 with Error.Message "Environment not found with Name: <environmentName> in account '<accountId>'" — different fixed text, the name unquoted, an account id AWS never includes, and no trailing period.
Why: tooling and tests that match on AWS's message text (or extract the environment name from it) fail to recognise the condition; the leaked account id also makes the message environment-specific.
Fix: the TerminateEnvironment handler's not-found error construction.
Traces: elasticbeanstalk-terminate-environment-name-above-max#task#1.

Cause 5 of 5 — UpdateEnvironment's not-found message is not AWS's, the same way.
AWS: Smithy: UpdateEnvironment.EnvironmentName targets EnvironmentName @length min 4 max 40; modelled errors are InsufficientPrivilegesException and TooManyBucketsException, so a missing environment is InvalidParameterValue. Recorded behavior: HTTP 400, Error.Code=InvalidParameterValue, Error.Message "No Environment found for EnvironmentName = '<environmentName>'.".
Emulator: HTTP 400 with "Environment not found with Name: <environmentName> in account '<accountId>'".
Why: as cause 4.
Fix: the UpdateEnvironment handler's not-found error construction — both handlers should share one not-found message builder.
Traces: elasticbeanstalk-update-environment-application-and-environment-name-above-max#task#1 (cluster also covers task#4).

## Evidence
Cause 1 — expected Error.Code 'InvalidParameterValue', Message "No Environment found for EnvironmentName = 'sim2real-probe-ebenv-7a744bd2'."; actual Error.Code 'ValidationError', Message "1 validation error detected: Value 'logs' at 'infoType' failed to satisfy constraint: Member must satisfy enum value set: [bundle, analyze, tail]" (both HTTP 400). 4 steps affected.
Cause 2 — expected 'InvalidParameterValue' / "No Environment found for EnvironmentName = 'sim2real-probe-ebrt-3aafced1a68378aaca4d'."; actual 'ValidationError' / "1 validation error detected: Value 'summary' at 'infoType' failed to satisfy constraint: Member must satisfy enum value set: [bundle, analyze, tail]".
Cause 3 — expected "1 validation error detected: Value 'eb3' at 'environmentName' failed to satisfy constraint: Member must have length greater than or equal to 4"; actual "2 validation errors detected: Value 'eb3' at 'environmentName' failed to satisfy constraint: Member must have length greater than or equal to 4; Value 'summary' at 'infoType' failed to satisfy constraint: Member must satisfy enum value set: [bundle, analyze, tail]".
Cause 4 — expected "No Environment found for EnvironmentName = 'sim2real-probe-ebterm-2fd81a0d09898cc11d'."; actual "Environment not found with Name: sim2real-probe-ebterm-2fd81a0d09898cc11d in account '000000000000'".
Cause 5 — expected "No Environment found for EnvironmentName = 'sim2real-probe-ebupd-1b104417611965ebabb'."; actual "Environment not found with Name: sim2real-probe-ebupd-1b104417611965ebabb in account '000000000000'". 2 steps affected.
Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice): EnvironmentInfoType enum = [tail, bundle, analyze]; EnvironmentName @length min 4 max 40; RequestEnvironmentInfo/RetrieveEnvironmentInfo declare no operation errors.

## Steps to Reproduce
1. Replay fixture elasticbeanstalk-request-environment-info-info-type-outside-elastic enum set: elasticbeanstalk-request-environment-info-info-type-outside-enum, step task#1 — RequestEnvironmentInfo with EnvironmentName naming a non-existent environment and InfoType='logs'; observe ValidationError instead of InvalidParameterValue "No Environment found for EnvironmentName = '...'.".
2. Replay elasticbeanstalk-retrieve-environment-info-unknown-name-answered-before-info-type-enum step task#2 (RetrieveEnvironmentInfo, InfoType='summary') — same inversion.
3. Replay request-environment-info-info-type-unchecked step task#3 — RequestEnvironmentInfo with EnvironmentName='eb3' and InfoType='summary'; observe "2 validation errors detected" where AWS reports 1.
4. Replay elasticbeanstalk-terminate-environment-name-above-max step task#1 — TerminateEnvironment on a non-existent environment; compare Error.Message to "No Environment found for EnvironmentName = '<name>'.".
5. Replay elasticbeanstalk-update-environment-application-and-environment-name-above-max step task#1 — UpdateEnvironment on a non-existent environment; same comparison.
