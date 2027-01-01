Issue-Source: trace-sweep-divergence
Issue-Trace: dms-sqlserver-source-settings-enum-handling
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dms-sqlserver-source-settings-enum-handling dms-kinesis-target-message-format-refusal dms-s3-target-date-partition-enum-refusals mysql-endpoint-authentication-method-outside-allowed-values s3-endpoint-encoding-type-outside-allowed-values oracle-endpoint-authentication-method-unlisted-values-stored-as-password mongodb-endpoint-auth-type-outside-allowed-values
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|CreateEndpoint|4xx->2xx|$.__type
Issue-Key: dms|CreateEndpoint|4xx->2xx|$.message
Issue-Key: dms|CreateEndpoint|4xx->2xx|status
Issue-Key: dms|CreateEndpoint|4xx->4xx|$.message
Issue-Key: dms|CreateEndpoint|2xx->4xx|$.Endpoint
Issue-Key: dms|CreateEndpoint|2xx->4xx|status
Issue-Key: dms|DescribeEndpoints|4xx->2xx|$.__type
Issue-Key: dms|DescribeEndpoints|4xx->2xx|$.message
Issue-Key: dms|DescribeEndpoints|4xx->2xx|status
Issue-Key: dms|CreateEndpoint|4xx->4xx|$.__type
Issue-Key: dms|DescribeEndpoints|2xx->4xx|$.Endpoints
Issue-Key: dms|DescribeEndpoints|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: 8401ce031e60b4b812f646b5143698282e148bf0

# DMS CreateEndpoint and DescribeEndpoints settings validation misclassifies values and returns the wrong error

> _Note: this issue was identified against the code base at commit `8401ce031e60b4b812f646b5143698282e148bf0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpoint

## Description
This issue bundles SIX distinct causes, all of them defects in how the emulator decides whether a DMS endpoint-settings value is acceptable and how it reports the refusal. A fixer must close ALL SIX before submitting. They share one root shape: the emulator's endpoint-settings validator does not match AWS's accept/reject boundary (it rejects values AWS stores and stores values AWS rejects), and when it does refuse it picks the wrong error class or the wrong message template. These are status and error-code divergences, so every one of them is visible to any client that branches on the HTTP status.

NOTE: none of these is covered by the open issue `20261224T210906Z-dms-describeendpointsettings-reports-applicability-both-and-drops-numeric.md`, which concerns the static DescribeEndpointSettings catalogue rather than request validation.

--- Cause 1 of 6: refusal message says 'target field' where AWS says 'source field' ---
AWS: Smithy: KinesisSettings.MessageFormat targets enum MessageFormatValue {json, json-unformatted}; CreateEndpoint's modeled error list does not include this error, so the error class and text are recorded behavior only. Recorded: HTTP 400 with `__type` `InvalidParameterValueException` and message `Invalid value provided for KinesisSettings source field messageFormat`. The fixed text is `Invalid value provided for ` + <settings member name> + ` ` + <role word> + ` field ` + <camelCased member name>; AWS emits the role word `source` here. The same template is exercised by the MySQL `authenticationMethod` and S3 `encodingType` members in this cluster, so the defect is in the shared template, not in one member.
Emulator: HTTP 400 with the right code but the message `Invalid value provided for KinesisSettings target field messageFormat` — it substitutes the endpoint's EndpointType (`TARGET`, lower-cased) for the role word instead of the constant AWS uses for that settings member.
Why: a client that matches on the refusal message to surface a field-level validation error to its user, or that asserts on it in a test, sees a different sentence than AWS produces for the same request.
Fix: the message template in the CreateEndpoint endpoint-settings validator.
Traces: dms-kinesis-target-message-format-refusal#task#5 (representative of a 5-step cluster also covering dms-s3-target-date-partition-enum-refusals#task#4 and #task#5, mysql-endpoint-authentication-method-outside-allowed-values#task#1, s3-endpoint-encoding-type-outside-allowed-values#task#4).

--- Cause 2 of 6: CreateEndpoint refuses settings values AWS accepts (over-rejection) ---
AWS: recorded behavior: AWS accepts the request and returns HTTP 200 with the created `Endpoint` — for a Kinesis target carrying `MessageFormat: json`, and (in the same cluster) for SQL Server source settings and for an Oracle source whose `AuthenticationMethod` is an unlisted token that AWS silently stores as `password` (Smithy: OracleSettings.AuthenticationMethod targets enum OracleAuthenticationMethod {password, kerberos}; the lenient coercion is recorded behavior only).
Emulator: HTTP 400 with no `Endpoint` in the body (`$.Endpoint: missing`, `status: expected 200, got 400`) — the validator rejects a value that is inside the modeled enum or that AWS coerces, so the endpoint is never created.
Why: the endpoint does not exist, so every later step in the client's workflow (describe, modify, start task) fails against a resource AWS would have had. This is the most damaging cause in the bundle: it turns a successful provisioning flow into a hard failure.
Fix: the accept/reject predicate in the CreateEndpoint endpoint-settings validator (and its coercion of unlisted OracleSettings.AuthenticationMethod tokens to `password`).
Traces: dms-kinesis-target-message-format-refusal#task#6 (representative of a 6-step cluster also covering dms-s3-target-date-partition-enum-refusals#task#6, dms-sqlserver-source-settings-enum-handling#task#3 and #task#4, oracle-endpoint-authentication-method-unlisted-values-stored-as-password#task#1 and #task#3).

--- Cause 3 of 6: CreateEndpoint accepts an out-of-range TlogAccessMode AWS rejects (under-rejection) ---
AWS: Smithy: MicrosoftSQLServerSettings.TlogAccessMode targets enum TlogAccessMode {BackupOnly, PreferBackup, PreferTlog, TlogOnly}. Recorded: a value outside that set is refused with HTTP 400, `__type` `InvalidParameterValueException` and message `Invalid value provided for MicrosoftSQLServerSettings source field tlogAccessMode` — same fixed template as Cause 1, with the settings member name and the camelCased field name taken from the request.
Emulator: HTTP 200 — the endpoint is created and the invalid value is stored; no `__type` and no `message` are emitted at all.
Why: the client gets a successfully-created endpoint holding a value real DMS would never hold, so the validation bug is discovered only later, in production, when the real service refuses the same call.
Fix: the MicrosoftSQLServerSettings branch of the CreateEndpoint endpoint-settings validator (TlogAccessMode is not being range-checked against its enum).
Traces: dms-sqlserver-source-settings-enum-handling#task#2.

--- Cause 4 of 6: DescribeEndpoints returns an empty 200 where AWS raises ResourceNotFoundFault ---
AWS: Smithy: DescribeEndpoints declares exactly one error, `ResourceNotFoundFault` (client error, HTTP 400). Recorded: a filtered DescribeEndpoints that matches nothing returns HTTP 400 with `__type` `ResourceNotFoundFault` and message `No Endpoints found matching provided filters` — the whole sentence is fixed text with no variable part.
Emulator: HTTP 200 with neither `__type` nor `message`, i.e. an empty success.
Why: DMS signals 'no match' as an error, not as an empty list. A client that treats 200 as 'found' proceeds with an empty result set instead of handling the not-found branch — and a client doing existence checks by filter gets the opposite answer from AWS.
Fix: the DescribeEndpoints handler's empty-result path, which must raise ResourceNotFoundFault rather than return an empty EndpointList when a filter was supplied.
Traces: dms-sqlserver-source-settings-enum-handling#task#6.

--- Cause 5 of 6: MongoDB authType refusal uses the wrong error class and message ---
AWS: Smithy: MongoDbSettings.AuthType targets enum AuthTypeValue {no, password}. Recorded behavior only for the error class: an authType outside that set is refused with HTTP 400, `__type` `InvalidParameterCombinationException` and message `Invalid credential settings provided.` — the entire message is fixed text (including the trailing period) with no variable part. AWS classifies this as a credential-combination problem, not a per-field value problem, because authType participates in a cross-field credential rule with Username/Password/AuthMechanism.
Emulator: HTTP 400 (status correct) but `__type` `InvalidParameterValueException` and message `Invalid value provided for MongoDbSettings source field authType` — it routes the member through the generic per-field template of Cause 1 instead of the credential-combination error.
Why: a client retrying on `InvalidParameterValueException` but surfacing `InvalidParameterCombinationException` to the operator (or vice versa) takes the wrong branch, and the message it shows is a sentence AWS never emits for this request.
Fix: the MongoDbSettings branch of the CreateEndpoint endpoint-settings validator, which must emit InvalidParameterCombinationException with the credential-settings message for AuthType rather than fall through to the generic field-value error.
Traces: mongodb-endpoint-auth-type-outside-allowed-values#task#1.

--- Cause 6 of 6: DescribeEndpoints returns 400 for an Oracle endpoint AWS lists at 200 ---
AWS: recorded: after an Oracle source endpoint is created with an unlisted AuthenticationMethod that AWS stores as `password` (Smithy: OracleAuthenticationMethod {password, kerberos}), DescribeEndpoints returns HTTP 200 with that endpoint in `Endpoints` — EngineName `oracle`, EndpointType `SOURCE`, Status `active`, and `OracleSettings.AuthenticationMethod` equal to `password`.
Emulator: HTTP 400 with `$.Endpoints: missing` (`status: expected 200, got 400`) — the describe fails because the create was refused (Cause 2), so the filter matches nothing and the handler's not-found path fires.
Why: the client cannot enumerate an endpoint AWS would have returned; the readback that confirms AWS's lenient coercion to `password` is unobservable. This cause is listed separately because it is a distinct replay step with a distinct status divergence and must be re-replayed to confirm the fix — fixing Cause 2 alone does not prove it, since the describe also depends on the filter matching and on the OracleSettings projection.
Fix: downstream of the CreateEndpoint validator fix (Cause 2); verify the DescribeEndpoints filter path and the OracleSettings projection then return the endpoint with AuthenticationMethod `password`.
Traces: oracle-endpoint-authentication-method-unlisted-values-stored-as-password#task#2.

## Evidence
Cause 1 — dms-kinesis-target-message-format-refusal#task#5 (CreateEndpoint), status 400 expected, 400 actual:
  $.message: value_mismatch (expected 'Invalid value provided for KinesisSettings source field messageFormat', got 'Invalid value provided for KinesisSettings target field messageFormat')
  cluster also covers: dms-s3-target-date-partition-enum-refusals#task#4, #task#5; mysql-endpoint-authentication-method-outside-allowed-values#task#1; s3-endpoint-encoding-type-outside-allowed-values#task#4

Cause 2 — dms-kinesis-target-message-format-refusal#task#6 (CreateEndpoint):
  status: expected 200, got 400
  $.Endpoint: missing (expected the created Endpoint with EngineName 'kinesis', EndpointType 'TARGET', Status 'active', KinesisSettings.MessageFormat 'json', got None)
  cluster also covers: dms-s3-target-date-partition-enum-refusals#task#6; dms-sqlserver-source-settings-enum-handling#task#3, #task#4; oracle-endpoint-authentication-method-unlisted-values-stored-as-password#task#1, #task#3

Cause 3 — dms-sqlserver-source-settings-enum-handling#task#2 (CreateEndpoint):
  status: expected 400, got 200
  $.__type: missing (expected 'InvalidParameterValueException', got None)
  $.message: missing (expected 'Invalid value provided for MicrosoftSQLServerSettings source field tlogAccessMode', got None)

Cause 4 — dms-sqlserver-source-settings-enum-handling#task#6 (DescribeEndpoints):
  status: expected 400, got 200
  $.__type: missing (expected 'ResourceNotFoundFault', got None)
  $.message: missing (expected 'No Endpoints found matching provided filters', got None)

Cause 5 — mongodb-endpoint-auth-type-outside-allowed-values#task#1 (CreateEndpoint), status 400 expected, 400 actual:
  $.__type: value_mismatch (expected 'InvalidParameterCombinationException', got 'InvalidParameterValueException')
  $.message: value_mismatch (expected 'Invalid credential settings provided.', got 'Invalid value provided for MongoDbSettings source field authType')

Cause 6 — oracle-endpoint-authentication-method-unlisted-values-stored-as-password#task#2 (DescribeEndpoints):
  status: expected 200, got 400
  $.Endpoints: missing (expected a one-element list holding the Oracle SOURCE endpoint with Status 'active' and OracleSettings.AuthenticationMethod 'password', got None)

Model citations: DescribeEndpoints declares exactly one error, ResourceNotFoundFault (client, HTTP 400); MessageFormatValue = {json, json-unformatted}; TlogAccessMode = {BackupOnly, PreferBackup, PreferTlog, TlogOnly}; AuthTypeValue = {no, password}; OracleAuthenticationMethod = {password, kerberos}. InvalidParameterValueException and InvalidParameterCombinationException are not in CreateEndpoint's modeled error list — their codes and messages are taken from the recorded responses.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus().
2. Cause 1: replay `dms-kinesis-target-message-format-refusal` step task#5 — CreateEndpoint for a Kinesis TARGET with a messageFormat outside {json, json-unformatted}; assert the 400 body's message uses the role word `source`, not the endpoint type.
3. Cause 2: replay `dms-kinesis-target-message-format-refusal` step task#6 — CreateEndpoint for a Kinesis TARGET with MessageFormat `json`; assert HTTP 200 and a populated Endpoint. Repeat for oracle-endpoint-authentication-method-unlisted-values-stored-as-password#task#1 (unlisted AuthenticationMethod stored as `password`).
4. Cause 3: replay `dms-sqlserver-source-settings-enum-handling` step task#2 — CreateEndpoint with MicrosoftSQLServerSettings.TlogAccessMode outside its enum; assert HTTP 400 / InvalidParameterValueException and the quoted message.
5. Cause 4: replay `dms-sqlserver-source-settings-enum-handling` step task#6 — DescribeEndpoints with a filter matching nothing; assert HTTP 400 / ResourceNotFoundFault / 'No Endpoints found matching provided filters'.
6. Cause 5: replay `mongodb-endpoint-auth-type-outside-allowed-values` step task#1 — CreateEndpoint with MongoDbSettings.AuthType outside {no, password}; assert HTTP 400 / InvalidParameterCombinationException / 'Invalid credential settings provided.'.
7. Cause 6: replay `oracle-endpoint-authentication-method-unlisted-values-stored-as-password` step task#2 — DescribeEndpoints after that create; assert HTTP 200 and the endpoint listed with OracleSettings.AuthenticationMethod 'password'.
8. All six steps must pass before the fix is submitted.
