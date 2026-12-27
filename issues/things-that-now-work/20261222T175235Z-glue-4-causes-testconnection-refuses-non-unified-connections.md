Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.test-connection-unknown-name-rejected glue.test-connection-rejects-incomplete-jdbc-properties glue.data-quality-ruleset-evaluation-run-lookup-rejections glue.start-crawler-already-running-fails
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.test-connection-unknown-name-rejected|run#11|AssertionError|assert code == "ValidationException", f"expected ValidationException, got {code}: {message!r}"
Issue-Key: glue.test-connection-rejects-incomplete-jdbc-properties|run#3|AssertionError|assert code1 == "ValidationException", f"an inline JDBC TestConnectionInput gave {code1!r}"
Issue-Key: glue.data-quality-ruleset-evaluation-run-lookup-rejections|run#18|AssertionError|assert get_malformed == ("InvalidInputException", "Invalid RunId: must start with 'dqrun-'"), (
Issue-Key: glue.start-crawler-already-running-fails|run#10|AssertionError|assert message == f"Crawler with name {crawler_name} has already started", message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: a049adc128659dd8c9cd86eaca34f7ab30e802a3

# glue: 4 causes — TestConnection refuses non-unified connections with the wrong code/message (both request forms), DataQuality run lookups never distinguish a malformed RunId, StartCrawler's CrawlerRunningException message is emulator-authored

> _Note: this issue was identified against the code base at commit `a049adc128659dd8c9cd86eaca34f7ab30e802a3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestConnection

## Description
Four net-new root causes in the Glue emulator, all refusal-shape faults (wrong error CODE and/or wrong error MESSAGE). They are distinct causes in distinct handlers and must each be closed.

Cause 1 of 4 — TestConnection(ConnectionName=<an existing legacy connection>) is refused with the wrong code and the wrong message.
AWS: Smithy (com.amazonaws.glue#AWSGlue) models TestConnection with input members ConnectionName (NameString, @length 1..255), CatalogId and TestConnectionInput, and binds AccessDeniedException, ConflictException, EntityNotFoundException, FederationSourceException, GlueEncryptionException, InternalServiceException, InvalidInputException, OperationTimeoutException and ResourceNumberLimitExceededException. The model says nothing about which connection types TestConnection accepts, so for the refusal itself this is recorded behavior only: once the named connection is found, a connection that is not a Unified Connection is refused HTTP 400 with error code `ValidationException` and the message, fixed text in full, `This operation is only supported for the Unified Connections` — the message carries no variable part at all (no connection name, no type). Note the lookup step is already right: TestConnection on a name nobody created is correctly refused EntityNotFoundException with the message template `Connection with name <ConnectionName> in account <accountId> is not found` (fixed text with the requested name and the caller's account id substituted), and that assertion passes.
Emulator: answers error code `InvalidInputException` with the message `TestConnection is not supported for the ConnectionType: JDBC` — i.e. an emulator-authored template `TestConnection is not supported for the ConnectionType: <ConnectionType>` that interpolates the stored connection's type, which AWS does not include.
Why: a client catching `glue.exceptions.ValidationException` (or branching on Error.Code == 'ValidationException') to tell "this connection predates Unified Connections, skip validation" from a genuine bad-input refusal never fires; botocore classifies the response as InvalidInputException instead, so the caller takes the malformed-request branch and reports a client bug where AWS reports an unsupported-feature refusal. Code and message are both part of the contract.
Fix: the TestConnection handler's unified-connection gate (the refusal code mapping and its message), in the Glue service crate's TestConnection operation handler.
Traces: glue.test-connection-unknown-name-rejected.

Cause 2 of 4 — TestConnection with an inline TestConnectionInput of a legacy type is refused with the wrong code and a different wrong message.
AWS: recorded behavior only (the model constrains the shape, not the type policy): an inline TestConnectionInput whose ConnectionType is a legacy/non-unified type (e.g. JDBC with JDBC_CONNECTION_URL/USERNAME/PASSWORD) is refused HTTP 400 with error code `ValidationException` and the message, fixed text in full, `TestConnection is only supported for the Unified Connections`. This is deliberately a DIFFERENT fixed string from the by-name form in cause 1 (`This operation is only supported for the Unified Connections`), and the recording distinguishes it from a field-level refusal of a supported type: an inline SALESFORCE input with AuthenticationConfiguration.AuthenticationType=OAUTH2 and no OAuth2Properties is refused with the DIFFERENT code `InvalidInputException` and the message `[AuthenticationConfiguration.OAuth2Properties is required for OAUTH2 AuthenticationType.]` (fixed text; the bracketed member path is the variable part). So the two refusal classes must not collapse onto one code.
Emulator: answers `InvalidInputException` for the inline JDBC input, collapsing the type-policy refusal onto the same code AWS reserves for field-level validation of a supported type.
Why: a caller cannot tell "this connection type can never be tested" (permanent, do not retry, do not fix the request) from "this request is missing a required property" (fixable) — they get the same code, so configuration validators retry or mis-report forever.
Fix: the TestConnection handler's inline-TestConnectionInput path — refuse an unsupported ConnectionType as ValidationException with its own message, before and separately from the per-type property validation.
Traces: glue.test-connection-rejects-incomplete-jdbc-properties.

Cause 3 of 4 — Get/CancelDataQualityRulesetEvaluationRun do not separate a malformed RunId from an unissued one.
AWS: Smithy models GetDataQualityRulesetEvaluationRun and CancelDataQualityRulesetEvaluationRun with RunId (@required, HashString, @length 1..255) and binds both EntityNotFoundException and InvalidInputException. Recorded behavior splits the two classes: a RunId outside the issued shape (one that does not begin with the `dqrun-` prefix) is a FORMAT rejection — HTTP 400 `InvalidInputException` with the message, fixed text in full, `Invalid RunId: must start with 'dqrun-'` (no variable part; the offending value is not echoed) — while a well-shaped-but-never-issued RunId (`dqrun-<hex>`) is a LOOKUP failure — HTTP 400 `EntityNotFoundException` with the message template `Cannot find Data Quality Run in account <accountId> with id <RunId>` (fixed text with the caller's account id and the requested run id substituted). BatchGetDataQualityRulesetEvaluationRun splits them a third way: it reports the never-issued id in RunsNotFound, and refuses a malformed id with InvalidInputException carrying NO message.
Emulator: for a malformed id (e.g. `sim2real-<hex>`) GetDataQualityRulesetEvaluationRun answers `EntityNotFoundException` with `Cannot find Data Quality Run in account <accountId> with id <the malformed id>` — the not-found path, i.e. there is no prefix/shape check at all and every unknown id is treated as a lookup miss.
Why: a client that validates user-supplied run ids by calling Get and branching on InvalidInputException-vs-EntityNotFoundException ("you typed a bad id" vs "that run has aged out") always reports the second, and retry logic that treats not-found as eventually-consistent will poll forever on an id that can never resolve.
Fix: a RunId shape check at the front of the GetDataQualityRulesetEvaluationRun and CancelDataQualityRulesetEvaluationRun handlers (and the corresponding BatchGet path), refusing InvalidInputException before the state lookup is attempted.
Traces: glue.data-quality-ruleset-evaluation-run-lookup-rejections.

Cause 4 of 4 — StartCrawler on a crawler already RUNNING carries an emulator-authored message.
AWS: Smithy binds StartCrawler to CrawlerRunningException, EntityNotFoundException and OperationTimeoutException; Name is @required NameString. Recorded behavior: starting a crawler whose State is RUNNING is refused HTTP 400 `CrawlerRunningException` with the message template `Crawler with name <Name> has already started` — the fixed text is `Crawler with name ` / ` has already started` and the single variable part is the crawler name taken from the request.
Emulator: the code is right (CrawlerRunningException) but the message is the emulator's own sentence `Crawler is already running.` — different fixed text, trailing period, and the crawler name dropped entirely.
Why: a caller fanning out concurrent starts over many crawlers logs or parses the message to learn WHICH crawler was already running; with the name gone it cannot attribute the refusal, and any message assertion or log-based alerting tuned to AWS fails.
Fix: the StartCrawler handler's already-running refusal message.
Traces: glue.start-crawler-already-running-fails.

Related but not covering: the open issue 20261216T225108Z-glue-metadata-catalog-refusals-use-an-unmodeled-validationexception.md describes the INVERSE fault on the glossary/form-type surface (the emulator emits ValidationException where AWS emits InvalidInputException) and names none of TestConnection, Get/CancelDataQualityRulesetEvaluationRun or StartCrawler, so these four causes stay broken when it is closed.

## Evidence
Cause 1 — glue.test-connection-unknown-name-rejected: after TestConnection(ConnectionName=<missing>) is correctly refused ('EntityNotFoundException', 'Connection with name <missing> in account <account> is not found'), the positive control TestConnection(ConnectionName=<an existing JDBC connection>) answered ('InvalidInputException', 'TestConnection is not supported for the ConnectionType: JDBC'); expected ('ValidationException', 'This operation is only supported for the Unified Connections').

Cause 2 — glue.test-connection-rejects-incomplete-jdbc-properties: TestConnection(TestConnectionInput={ConnectionType: 'JDBC', ConnectionProperties: {JDBC_CONNECTION_URL, USERNAME, PASSWORD}}) answered code 'InvalidInputException'; expected code 'ValidationException' with message 'TestConnection is only supported for the Unified Connections'. The check further requires that the SALESFORCE/OAUTH2-without-OAuth2Properties refusal keep the DISTINCT code 'InvalidInputException' with message '[AuthenticationConfiguration.OAuth2Properties is required for OAUTH2 AuthenticationType.]' — the emulator returns the same code for both classes.

Cause 3 — glue.data-quality-ruleset-evaluation-run-lookup-rejections: GetDataQualityRulesetEvaluationRun(RunId='sim2real-<hex>') (a value outside the 'dqrun-' shape) answered ('EntityNotFoundException', 'Cannot find Data Quality Run in account 000000000000 with id sim2real-876f050022ad499ba859b11c97a473d8'); expected ('InvalidInputException', "Invalid RunId: must start with 'dqrun-'"). The account id and hex suffix above are this run's values filling the template, not part of it. The same split is required of CancelDataQualityRulesetEvaluationRun, and of BatchGetDataQualityRulesetEvaluationRun (InvalidInputException with no message for a malformed id; RunsNotFound for a well-shaped unissued one).

Cause 4 — glue.start-crawler-already-running-fails: with the crawler polled to State == 'RUNNING', a second StartCrawler(Name=<crawler>) was refused CrawlerRunningException (correct code) with message 'Crawler is already running.'; expected 'Crawler with name <crawler> has already started' (the crawler name is the variable part, taken from the request).

## Steps to Reproduce
Boot the emulator and replay the four checks in trace_ids.
Cause 1: glue.create_connection(ConnectionInput={Name: n, ConnectionType: 'JDBC', ConnectionProperties: {...}}) then glue.test_connection(ConnectionName=n) — read Error.Code/Error.Message.
Cause 2: glue.test_connection(TestConnectionInput={'ConnectionType': 'JDBC', 'ConnectionProperties': {'JDBC_CONNECTION_URL': 'jdbc:mysql://198.51.100.10:3306/exampledb', 'USERNAME': 'u', 'PASSWORD': 'p'}}) and compare its code against glue.test_connection(TestConnectionInput={'ConnectionType': 'SALESFORCE', 'ConnectionProperties': {}, 'AuthenticationConfiguration': {'AuthenticationType': 'OAUTH2'}}) — the two must not share a code.
Cause 3: glue.get_data_quality_ruleset_evaluation_run(RunId='sim2real-' + uuid4().hex) and glue.cancel_data_quality_ruleset_evaluation_run(RunId=<same>) — both must be InvalidInputException, while RunId='dqrun-' + uuid4().hex must be EntityNotFoundException.
Cause 4: create a crawler with an S3 target, glue.start_crawler(Name=n), poll get_crawler until State == 'RUNNING', then glue.start_crawler(Name=n) again and read Error.Message.
