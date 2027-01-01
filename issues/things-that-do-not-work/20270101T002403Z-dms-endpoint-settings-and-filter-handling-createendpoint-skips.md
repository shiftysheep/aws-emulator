Issue-Source: trace-sweep-divergence
Issue-Trace: dms-sqlserver-source-settings-enum-handling
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dms-sqlserver-source-settings-enum-handling
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|CreateEndpoint|4xx->2xx|$.__type
Issue-Key: dms|CreateEndpoint|4xx->2xx|$.message
Issue-Key: dms|CreateEndpoint|4xx->2xx|status
Issue-Key: dms|CreateEndpoint|2xx->2xx|$.Endpoint.MicrosoftSQLServerSettings.AuthenticationMethod
Issue-Key: dms|DescribeEndpoints|4xx->2xx|$.__type
Issue-Key: dms|DescribeEndpoints|4xx->2xx|$.message
Issue-Key: dms|DescribeEndpoints|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: b9cb540ec21247968c886987d62f11d3c06cc30b

# dms endpoint settings and filter handling: CreateEndpoint skips SQL Server enum validation, mis-echoes AuthenticationMethod, DescribeEndpoints never faults on a filter miss

> _Note: this issue was identified against the code base at commit `b9cb540ec21247968c886987d62f11d3c06cc30b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpoint

## Description
Three distinct causes, all in the dms emulator's endpoint path, found replaying fixture dms-sqlserver-source-settings-enum-handling. They must all be closed before submitting.

Cause 1 of 3: CreateEndpoint accepts an out-of-range MicrosoftSQLServerSettings.TlogAccessMode value and reports success.
AWS: MicrosoftSQLServerSettings.TlogAccessMode targets the enum TlogAccessMode, whose only members are BackupOnly, PreferBackup, PreferTlog and TlogOnly (Smithy: MicrosoftSQLServerSettings.TlogAccessMode -> TlogAccessMode enum values BackupOnly|PreferBackup|PreferTlog|TlogOnly). A CreateEndpoint carrying a value outside that set is rejected, recorded behavior only for the error identity (the fault is not in CreateEndpoint's modelled error list): HTTP 400 with awsJson1_1 body {"__type": "InvalidParameterValueException", "message": "Invalid value provided for MicrosoftSQLServerSettings source field tlogAccessMode"}. In that message the fixed text is "Invalid value provided for MicrosoftSQLServerSettings source field " and the variable part is the offending member name as the service spells it on the wire for that settings structure (here the lower-camel form tlogAccessMode); no endpoint is created.
Emulator: returns HTTP 200 with a CreateEndpointResponse; __type and message are absent. The invalid enum value is stored and the endpoint exists afterwards.
Why: a client that sends a typo'd or newer-than-supported TlogAccessMode is told the endpoint was created. It never sees InvalidParameterValueException, so error-handling and retry/repair paths are never exercised, and the emulator's state afterwards contains an endpoint AWS would never have created, which desynchronises every later describe/modify in the same session.
Fix: CreateEndpoint's input validation for the engine-specific settings structures - enum members of MicrosoftSQLServerSettings must be checked against the modelled enum before the endpoint is committed to state, and the failure must be serialized as the 400 InvalidParameterValueException above.
Traces: dms-sqlserver-source-settings-enum-handling#task#2 (expected 400, got 200).

Cause 2 of 3: CreateEndpoint returns the wrong MicrosoftSQLServerSettings.AuthenticationMethod in its response.
AWS: AuthenticationMethod targets the enum SqlServerAuthenticationMethod with values password and kerberos (Smithy: MicrosoftSQLServerSettings.AuthenticationMethod -> SqlServerAuthenticationMethod). The CreateEndpoint response echoes the endpoint as stored, so $.Endpoint.MicrosoftSQLServerSettings.AuthenticationMethod is the value the request supplied, and the recorded response for this step is 'password'.
Emulator: returns HTTP 200 but with $.Endpoint.MicrosoftSQLServerSettings.AuthenticationMethod = 'kerberos' where the recording has 'password'. Hypothesis: the handler does not carry the request's AuthenticationMethod through into the stored endpoint and instead emits a fixed or stale value for that member.
Why: a client reading back the endpoint it just created sees an authentication method it did not ask for. Anything that branches on password vs kerberos (credential wiring, secret lookup, connection tests) takes the wrong branch, and a describe-after-create comparison fails even though nothing was modified.
Fix: CreateEndpoint's handler/state for the MicrosoftSQLServerSettings projection - the response member must be populated from the request's value for that endpoint rather than defaulted.
Traces: dms-sqlserver-source-settings-enum-handling#task#4 ($.Endpoint.MicrosoftSQLServerSettings.AuthenticationMethod expected 'password', got 'kerberos').

Cause 3 of 3: DescribeEndpoints returns an empty success instead of ResourceNotFoundFault when no endpoint matches the filters.
AWS: DescribeEndpoints declares exactly one error, ResourceNotFoundFault (Smithy: DescribeEndpoints errors = [ResourceNotFoundFault], client error, HTTP 400). When the supplied Filters match no endpoint, the call fails rather than returning an empty Endpoints list: HTTP 400 with awsJson1_1 body {"__type": "ResourceNotFoundFault", "message": "No Endpoints found matching provided filters"}. That message is entirely fixed text for this error class - it names no request value.
Emulator: returns HTTP 200; __type and message are absent and the response carries no fault at all.
Why: the fault is the only signal a filtered describe has matched nothing, and it is the only error the operation models. A client that distinguishes "not there" from "there but empty" - a waiter polling for an endpoint, a delete-then-confirm sequence, a CloudFormation-style existence probe - reads the 200 as proof the endpoint exists and proceeds, so deletions and failed creates are never detected.
Fix: DescribeEndpoints' handler - after applying Filters, an empty result set for an explicitly filtered request must raise ResourceNotFoundFault, serialized as the 400 above, instead of returning an empty Endpoints list.
Traces: dms-sqlserver-source-settings-enum-handling#task#6 (expected 400, got 200).

Note: the other dms divergences in this replay (DescribeEndpointSettings Applicability/IntValueMin/IntValueMax/ServerlessObject) are already owned by open issue 20261224T210906Z-dms-describeendpointsettings-reports-applicability-both-and-drops-numeric.md and are not duplicated here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (service dms, awsJson1_1):

Cause 1 - fixture dms-sqlserver-source-settings-enum-handling step task#2, operation CreateEndpoint:
  expected: status 400, $.__type = 'InvalidParameterValueException', $.message = 'Invalid value provided for MicrosoftSQLServerSettings source field tlogAccessMode'
  actual:   status 200, $.__type missing, $.message missing

Cause 2 - fixture dms-sqlserver-source-settings-enum-handling step task#4, operation CreateEndpoint:
  expected: status 200, $.Endpoint.MicrosoftSQLServerSettings.AuthenticationMethod = 'password'
  actual:   status 200, $.Endpoint.MicrosoftSQLServerSettings.AuthenticationMethod = 'kerberos'

Cause 3 - fixture dms-sqlserver-source-settings-enum-handling step task#6, operation DescribeEndpoints:
  expected: status 400, $.__type = 'ResourceNotFoundFault', $.message = 'No Endpoints found matching provided filters'
  actual:   status 200, $.__type missing, $.message missing

Model evidence: Smithy MicrosoftSQLServerSettings.TlogAccessMode -> enum TlogAccessMode [BackupOnly, PreferBackup, PreferTlog, TlogOnly]; MicrosoftSQLServerSettings.AuthenticationMethod -> enum SqlServerAuthenticationMethod [password, kerberos]; DescribeEndpoints errors -> [ResourceNotFoundFault] (client, httpError 400). InvalidParameterValueException is not in CreateEndpoint's modelled error list; its status/code/message above are taken from the recorded response.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a dms client (awsJson1_1, target prefix AmazonDMSv20160101) at its data listener.
2. Cause 1: call CreateEndpoint with EndpointIdentifier/EndpointType=source/EngineName=sqlserver and MicrosoftSQLServerSettings.TlogAccessMode set to a value outside {BackupOnly, PreferBackup, PreferTlog, TlogOnly}. Expect HTTP 400 with __type 'InvalidParameterValueException' and message 'Invalid value provided for MicrosoftSQLServerSettings source field tlogAccessMode'; observe HTTP 200 and an endpoint created.
3. Cause 2: call CreateEndpoint for a sqlserver source endpoint whose MicrosoftSQLServerSettings selects password authentication, and read $.Endpoint.MicrosoftSQLServerSettings.AuthenticationMethod in the response. Expect 'password'; observe 'kerberos'.
4. Cause 3: call DescribeEndpoints with Filters that match no stored endpoint. Expect HTTP 400 with __type 'ResourceNotFoundFault' and message 'No Endpoints found matching provided filters'; observe HTTP 200 with no fault.
5. Or replay the whole corpus: replay_wire_corpus() and look at fixture dms-sqlserver-source-settings-enum-handling steps task#2, task#4 and task#6.
