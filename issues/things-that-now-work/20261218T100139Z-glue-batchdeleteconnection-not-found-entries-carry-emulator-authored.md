Issue-Source: trace-sweep-divergence
Issue-Trace: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-batch-delete-connection-list-and-catalog-id-edges
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-01.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-02.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-03.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-04.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-05.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-06.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-07.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-08.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-09.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-10.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-11.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-12.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-13.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-14.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-15.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-16.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-17.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-18.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-19.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-20.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-21.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-22.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-23.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-24.ErrorMessage
Issue-Key: glue|BatchDeleteConnection|2xx->2xx|$.Errors.sim2real-probe-glue-gone-8f968c77-25.ErrorMessage
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 68b1d227c7b0fe598cee0f513e62afa2580de5cc

# Glue BatchDeleteConnection not-found entries carry emulator-authored ErrorMessage text

> _Note: this issue was identified against the code base at commit `68b1d227c7b0fe598cee0f513e62afa2580de5cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeleteConnection

## Description
Cause 1 of 1: BatchDeleteConnection reports a missing connection with the emulator's own sentence instead of the service's fixed not-found text.

AWS: Smithy -- BatchDeleteConnection takes CatalogId plus a @required ConnectionNameList (DeleteConnectionNameList, @length 0..25) and returns Succeeded (NameStringList) and Errors (ErrorByName, a map keyed by connection name whose value is an ErrorDetail with ErrorCode/ErrorMessage). The operation models only InternalServiceException and OperationTimeoutException, so a name that does not resolve is NOT a top-level error: it is reported inside Errors at HTTP 200. The per-entry ErrorMessage text is not in the model, so recorded behavior only: AWS words the not-found entry as the fixed text "Connection not found " followed by the connection name exactly as it was supplied in ConnectionNameList -- i.e. "Connection not found <ConnectionName>". The only variable part is that name, taken from the request; there is no account id and no catalog id in the message.

Emulator: the status (200) and the Errors map keying are right, but every entry's ErrorMessage is re-worded to "Connection with name <ConnectionName> in account <AccountId> is not found" -- the emulator substitutes its own sentence and splices in the resolved catalog/account id, which AWS does not mention at all. Every name in the batch is re-worded the same way, so one request yields up to 25 diverging ErrorMessage values.

Why: BatchDeleteConnection is a partial-success API -- the caller cannot tell success from failure by status code, it has to read Errors. Clients that classify or surface the per-name outcome by matching the service's message text (or that assert on it in tests) see a sentence that never appears in AWS, and the injected account id makes the message environment-dependent where AWS's is not.

Fix: the per-name not-found branch of the BatchDeleteConnection handler in the glue service crate -- the ErrorDetail it builds for each unresolved ConnectionNameList entry must carry AWS's fixed text with the requested name interpolated, not an emulator-authored sentence naming the account.

Traces: glue-batch-delete-connection-list-and-catalog-id-edges#task#2 (25 names in one batch, every ErrorMessage diverging). The replay reported this cluster with an empty owned_by and an empty stub_path, so no open issue carries its replay key; the closest open issue, 20261217T130719Z-glue-refusal-messages-are-re-worded-by-the.md, covers the crawler/tag/connection refusal paths and does not own this one.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

Step glue-batch-delete-connection-list-and-catalog-id-edges#task#2 -- BatchDeleteConnection, expected HTTP 200, actual HTTP 200, 25 diverging keys, one per name in ConnectionNameList:

  $.Errors.<name>.ErrorMessage: value_mismatch
    expected: 'Connection not found <name>'
    actual:   'Connection with name <name> in account <account-id> is not found'

The fixed text is "Connection not found "; the only variable part is the connection name echoed from the request. The emulator's sentence is entirely emulator-authored and additionally injects the account id, which the recorded response does not contain. (The concrete probe names and the 12-digit account id in this recording are per-run values and are not part of the requirement.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue BatchDeleteConnection with a ConnectionNameList of names that do not exist in the catalog (up to the modeled maximum of 25).
3. Observe HTTP 200 with an Errors map keyed by each name; read Errors.<name>.ErrorMessage.
4. Expected: 'Connection not found <name>'. Actual: 'Connection with name <name> in account <account-id> is not found'.
5. Equivalent replay: replay_wire_corpus and inspect glue-batch-delete-connection-list-and-catalog-id-edges#task#2.
