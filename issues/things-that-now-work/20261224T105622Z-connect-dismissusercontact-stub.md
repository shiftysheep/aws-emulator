Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect.dismiss-user-contact-for-an-unknown-agent-rejected
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|DismissUserContact|NotImplemented
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: d66c44993686ff00970d7f16e0d6ff7692c4d39e

# Implement connect DismissUserContact: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `d66c44993686ff00970d7f16e0d6ff7692c4d39e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DismissUserContact

## Description
`DismissUserContact` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-connect-amazonconnectservice/src/ops/dismiss_user_contact.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DismissUserContact` call, so each one unblocks only when `DismissUserContact` works: `connect.dismiss-user-contact-for-an-unknown-agent-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-connect-amazonconnectservice/src/ops/dismiss_user_contact.rs`. Replaying the corpus, the emulator refused the `DismissUserContact` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the DismissUserContact operation: operation DismissUserContact is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the connect emulator
Call DismissUserContact and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
