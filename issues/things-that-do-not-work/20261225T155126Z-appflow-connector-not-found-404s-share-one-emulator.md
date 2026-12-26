Issue-Source: trace-sweep-divergence
Issue-Trace: appflow-custom-connector-registration-errors
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appflow-custom-connector-registration-errors
Issue-Shape-Id: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Key: appflow|UpdateConnectorRegistration|4xx->4xx|$.message
Issue-Key: appflow|UnregisterConnector|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Commit: d33cd96073941eca3a4b42e0e81457a29e7e22c4

# AppFlow connector not-found 404s share one emulator-authored message instead of each operation's AWS text

> _Note: this issue was identified against the code base at commit `d33cd96073941eca3a4b42e0e81457a29e7e22c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConnectorRegistration

## Description
Two connector-registration operations correctly answer 404 with ResourceNotFoundException when the named custom connector does not exist, but both emit the same emulator-authored sentence rather than the message AWS words for each operation. The shared fault is message construction: one generic not-found string is produced from a common connector-lookup helper instead of each operation's AWS message template. 2 causes. (The open issue '20261029T192701Z-appflow-error-message-text-diverges-from-aws-wording' is the same class of fault on CreateConnectorProfile and DescribeFlow and does not cover either operation below.)

Cause 1 of 2: UpdateConnectorRegistration's not-found message is not AWS's generic resource sentence.
AWS: Smithy: UpdateConnectorRegistration (POST /update-connector-registration) takes connectorLabel (@required, @length 0..256, @pattern ^[a-zA-Z0-9][\\w!@#.-]+$) and models ResourceNotFoundException (httpError 404, documented 'The resource specified in the request (such as the source or destination connector profile) is not found.'), whose single member is message. Recorded behavior for the text: AWS answers 404 with the fixed sentence 'The desired resource does not exist.' — the whole message is fixed text with NO variable parts; the connector label from the request is deliberately not interpolated.
Emulator: also 404 / ResourceNotFoundException, but message 'Connector with label <connectorLabel> not found.' — different fixed text, and it interpolates the requested connectorLabel into a message AWS keeps label-free.
Why: a client that matches AWS's not-found sentence for this operation does not recognise the emulator's error, so an absent connector reads as an unclassified failure; because the status and error code are right the divergence is silent, and anything that logs or asserts the message (or relies on the label NOT leaking into the message) behaves differently against the emulator.
Fix: the appflow UpdateConnectorRegistration handler's connector-lookup-miss branch where the ResourceNotFoundException message is built — it must emit the operation's own fixed AWS sentence rather than the shared formatted string.
Traces: appflow-custom-connector-registration-errors#task#2.

Cause 2 of 2: UnregisterConnector's not-found message uses the wrong template.
AWS: Smithy: UnregisterConnector (POST /unregister-connector) takes connectorLabel (@required, @length 0..256, @pattern ^[a-zA-Z0-9][\\w!@#.-]+$) and forceDelete, and models ConflictException (409), InternalServerException (500) and ResourceNotFoundException (404). Recorded behavior for the text: AWS answers 404 with fixed text 'Connector with Label ' + <connectorLabel> + ' does not exist' — the fixed parts are the leading 'Connector with Label ' (capital L on 'Label') and the trailing ' does not exist' with NO terminating period; the only variable part is the connectorLabel taken verbatim from the request.
Emulator: also 404 / ResourceNotFoundException, but message 'Connector with label <connectorLabel> not found.' — lower-case 'label', 'not found.' in place of 'does not exist', and a trailing period AWS does not send.
Why: the two operations' messages differ on AWS and are identical on the emulator, so a client cannot distinguish them and any exact-match assertion on AWS's sentence fails; a caller parsing the label out of the documented position still gets the label here, but the surrounding wording is wrong, so string comparisons and log-matching rules break.
Fix: the appflow UnregisterConnector handler's lookup-miss branch / the shared connector not-found message formatter — each operation must carry its own AWS template rather than one generic 'Connector with label {} not found.' string.
Traces: appflow-custom-connector-registration-errors#task#3.

## Evidence
Cause 1 (appflow-custom-connector-registration-errors#task#2, UpdateConnectorRegistration): expected status 404, actual 404; detail '$.message: value_mismatch (expected "The desired resource does not exist.", got "Connector with label <connectorLabel> not found.")'. divergence_key: service=appflow|UpdateConnectorRegistration|status=404->404|keys=$.message. Fixed text on AWS: the entire sentence 'The desired resource does not exist.'; variable parts: none.
Cause 2 (appflow-custom-connector-registration-errors#task#3, UnregisterConnector): expected status 404, actual 404; detail '$.message: value_mismatch (expected "Connector with Label <connectorLabel> does not exist", got "Connector with label <connectorLabel> not found.")'. divergence_key: service=appflow|UnregisterConnector|status=404->404|keys=$.message. Fixed text on AWS: 'Connector with Label ' and ' does not exist' (no trailing period); variable part: the connectorLabel from the request.
Model basis: Smithy UpdateConnectorRegistration errors include ResourceNotFoundException(404); UnregisterConnector errors are ConflictException(409), InternalServerException(500), ResourceNotFoundException(404); ResourceNotFoundException is a client error with httpError 404 and a single `message` member (@length 0..2048).

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: POST /update-connector-registration with a connectorLabel that was never registered. The emulator answers 404 ResourceNotFoundException with message 'Connector with label <label> not found.' where AWS answers 404 with 'The desired resource does not exist.'. Fixture appflow-custom-connector-registration-errors, step task#2.
3. Cause 2: POST /unregister-connector with the same unregistered connectorLabel. The emulator answers 404 with the same 'Connector with label <label> not found.' where AWS answers 'Connector with Label <label> does not exist' (capital 'Label', no trailing period). Fixture appflow-custom-connector-registration-errors, step task#3.
4. Confirm the fix by re-replaying both steps listed above; the two operations must produce different messages.
