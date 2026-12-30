Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs.change-visibility-path-only-word-account-url-refused sqs.purge-queue-path-only-word-account-url-refused sqs.fifo-batch-with-a-non-ascii-group-id-entry-rejected-whole sqs.fifo-group-id-non-ascii-letter-or-symbol-rejected sqs.create-queue-redrive-policy-with-an-unknown-key-rejected sqs.set-queue-attributes-redrive-policy-with-an-unknown-key-rejected sqs.fifo-queue-attribute-in-upper-case-creates-an-ordered-fifo-queue sqs.fifo-receive-attempt-retry-after-visibility-expiry-rejected sqs.fifo-receive-attempt-retry-with-changed-receive-parameters-rejected sqs.list-queues-next-token-under-another-prefix-rejected sqs.visibility-release-of-a-purged-message-is-accepted-and-delivers-nothing sqs.send-message-after-rekeying-to-an-rsa-key-rejected sqs.send-message-under-sign-verify-kms-key-rejected sqs.message-sealed-under-a-symmetric-key-stays-receivable-after-an-asymmetric-key-swap
Issue-Shape-Id: com.amazonaws.sqs#AmazonSQS
Issue-Key: sqs.change-visibility-path-only-word-account-url-refused|run#13|AssertionError|assert message == expected, f"InvalidAddress message was {message!r}, expected {expected!r}"
Issue-Key: sqs.purge-queue-path-only-word-account-url-refused|run#10|AssertionError|assert message == expected, f"InvalidAddress message was {message!r}, expected {expected!r}"
Issue-Key: sqs.fifo-batch-with-a-non-ascii-group-id-entry-rejected-whole|run#6|AssertionError|assert re.fullmatch(url_form, url), f"CreateQueue QueueUrl {url!r} does not have the form {url_form!r}"
Issue-Key: sqs.fifo-group-id-non-ascii-letter-or-symbol-rejected|run#6|AssertionError|assert re.fullmatch(url_form, url), f"CreateQueue QueueUrl {url!r} does not have the form {url_form!r}"
Issue-Key: sqs.create-queue-redrive-policy-with-an-unknown-key-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected the call to be refused, but it returned {result!r}")
Issue-Key: sqs.set-queue-attributes-redrive-policy-with-an-unknown-key-rejected|_refusal#15|AssertionError|raise AssertionError(f"expected the call to be refused, but it returned {result!r}")
Issue-Key: sqs|CreateQueue|InvalidParameterValue
Issue-Key: sqs.fifo-receive-attempt-retry-after-visibility-expiry-rejected|_refusal#21|AssertionError|raise AssertionError(f"expected the retry to be refused, but it returned {result!r}")
Issue-Key: sqs.fifo-receive-attempt-retry-with-changed-receive-parameters-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected the retry to be refused, but it returned {result!r}")
Issue-Key: sqs.list-queues-next-token-under-another-prefix-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected the call to be refused, but it answered {result!r}")
Issue-Key: sqs|ChangeMessageVisibility|InvalidParameterValue
Issue-Key: sqs.send-message-after-rekeying-to-an-rsa-key-rejected|run#22|AssertionError|assert message.startswith(head) and message.endswith(tail), (
Issue-Key: sqs.send-message-under-sign-verify-kms-key-rejected|run#19|AssertionError|assert (code, message) == ("KMS.InvalidKeyUsageException", expected), (
Issue-Key: sqs.message-sealed-under-a-symmetric-key-stays-receivable-after-an-asymmetric-key-swap|run#15|AssertionError|code == _BAD_USAGE
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sqs#AmazonSQS
Issue-Commit: 21b5ee04752c1c61ac384eda50036e7caee6638d

# sqs: 8 causes — InvalidAddress names the public endpoint, queue URLs drop the service host form, unknown RedrivePolicy keys and cross-prefix NextTokens are accepted, FifoQueue=TRUE is not read, receive-attempt retries are not refused, a purged handle is refused, and the KMS key-usage refusal is reworded

> _Note: this issue was identified against the code base at commit `21b5ee04752c1c61ac384eda50036e7caee6638d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateQueue

## Description
Eight net-new causes outside the message-attribute surface.

Cause 1 of 8: the InvalidAddress message names the Region's public AWS endpoint instead of the address the request was addressed to.
AWS: a request whose QueueUrl is a path-only, word-account form is refused HTTP 400 InvalidAddress with 'The address <the endpoint root the request was sent to, with a trailing slash> is not valid for this endpoint.' Fixed text: "The address " ... " is not valid for this endpoint."; variable: the address the CALLER addressed, taken from the request (scheme, host and port as received), not a constant.
Emulator: always answers 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.' whatever address the request arrived on.
Why: the refusal tells the caller its own request named an address it never used, so the diagnosis is unactionable; a client or proxy that echoes the message misleads its operator. Note: the resolved issues 20261225T031037Z-sqs-the-invalidaddress-refusal-for-a-path-only.md and 20261227T143701Z-sqs-the-invalidaddress-message-names-the-public-aws.md claimed this path fixed; both of these checks still observe the hard-coded public endpoint.
Fix: the InvalidAddress message builder — substitute the request's own endpoint root.
Traces: sqs.change-visibility-path-only-word-account-url-refused, sqs.purge-queue-path-only-word-account-url-refused.

Cause 2 of 8: CreateQueue's QueueUrl does not have the SQS service-host form.
AWS: CreateQueue returns a QueueUrl of the form https://sqs.<region>.<domain>/<account-id>/<queue-name>; the host is the service endpoint for the queue's Region (clients that override the endpoint still take only the path from it).
Emulator: returns the bare serving address instead, e.g. 'https://127.0.0.1:45125/000000000000/<name>.fifo', which does not match the form https?://sqs\.<region>\.[^/]+/<account>/<name>. The specific host and port are environment detail and not the requirement; the missing 'sqs.<region>.' service-host form is.
Why: anything that parses a queue URL to recover its Region or to rebuild an ARN (SDK helpers, CloudFormation outputs, cross-service targets) gets no Region at all, and both of these checks are stopped before they can exercise the FIFO group-id refusals they exist for.
Fix: the queue-URL construction in the CreateQueue/GetQueueUrl serializer.
Traces: sqs.fifo-batch-with-a-non-ascii-group-id-entry-rejected-whole, sqs.fifo-group-id-non-ascii-letter-or-symbol-rejected.

Cause 3 of 8: a RedrivePolicy carrying an unknown key is accepted.
AWS: CreateQueue/SetQueueAttributes with RedrivePolicy holding a key outside {maxReceiveCount, deadLetterTargetArn} is refused HTTP 400 InvalidParameterValue 'Value <the RedrivePolicy JSON as submitted> for parameter RedrivePolicy is invalid. Reason: Only following attributes are supported: [maxReceiveCount, deadLetterTargetArn].' — fixed text apart from the echoed policy; the queue is NOT created (GetQueueUrl then answers AWS.SimpleQueueService.NonExistentQueue 'The specified queue does not exist.').
Emulator: answers HTTP 200 — CreateQueue returns a QueueUrl and SetQueueAttributes returns an empty 200 — storing a redrive policy AWS would never accept.
Why: a typo'd redrive key (retryLimit for maxReceiveCount) is silently kept, so the queue has no working redrive and messages are never dead-lettered, with nothing in the API to reveal it.
Fix: RedrivePolicy parsing/validation shared by CreateQueue and SetQueueAttributes.
Traces: sqs.create-queue-redrive-policy-with-an-unknown-key-rejected, sqs.set-queue-attributes-redrive-policy-with-an-unknown-key-rejected.

Cause 4 of 8: the FifoQueue attribute value is matched case-sensitively, so FifoQueue='TRUE' leaves a .fifo name invalid.
AWS: CreateQueue reads FifoQueue='TRUE' as true: the queue is created, its name may carry the .fifo suffix FIFO queues require, GetQueueAttributes reports FifoQueue 'true' and ContentBasedDeduplication 'false', and a send without MessageGroupId is refused MissingParameter 'The request must contain the parameter MessageGroupId.'
Emulator: refuses the create outright with HTTP 400 InvalidParameterValue 'Can only include alphanumeric characters, hyphens, or underscores. 1 to 80 in length' — the upper-case value is not read as true, so the .fifo name is judged against the standard-queue name rule.
Why: a caller that writes 'TRUE' (as CloudFormation and many templating layers do) cannot create a FIFO queue at all, and the refusal blames the queue name rather than the attribute.
Fix: the FifoQueue attribute parsing in CreateQueue (case-insensitive boolean) before name validation.
Traces: sqs.fifo-queue-attribute-in-upper-case-creates-an-ordered-fifo-queue.

Cause 5 of 8: a FIFO ReceiveRequestAttemptId retry is not refused when it must be.
AWS: re-using a ReceiveRequestAttemptId after the returned messages' visibility timeout has lapsed, or re-using it with CHANGED receive parameters (a different MaxNumberOfMessages or VisibilityTimeout), is refused HTTP 400 InvalidParameterValue 'Value <the attempt id> for parameter receiveRequestDeduplicationId is invalid. Reason: receiveRequestDeduplicationId is invalid.' Fixed text apart from the echoed attempt id.
Emulator: answers 200 and hands messages back in both situations, so the attempt-id contract is never enforced.
Why: a consumer retrying a receive believes it replayed the same attempt when it has actually taken a new delivery, which double-processes messages and corrupts the receive-count bookkeeping FIFO ordering depends on.
Fix: the ReceiveMessage handler's receive-request attempt bookkeeping for FIFO queues.
Traces: sqs.fifo-receive-attempt-retry-after-visibility-expiry-rejected, sqs.fifo-receive-attempt-retry-with-changed-receive-parameters-rejected.

Cause 6 of 8: ListQueues accepts a NextToken issued under a different QueueNamePrefix.
AWS: ListQueues with a NextToken from a previous page but other request parameters changed is refused HTTP 400 with 'Invalid NextToken value. If you are passing in NextToken, you must not change the other request parameters.'
Emulator: answers HTTP 200 with an empty body (no QueueUrls), silently accepting the mismatched cursor.
Why: a paginating client that mutates its filter mid-walk gets a wrong, silently-empty page instead of the error that tells it to restart the listing.
Fix: the ListQueues pagination-token validation (bind the token to the request parameters).
Traces: sqs.list-queues-next-token-under-another-prefix-rejected.

Cause 7 of 8: ChangeMessageVisibility with the receipt handle of a purged message is refused instead of accepted.
AWS: after PurgeQueue completes, releasing a message taken before the purge is ACCEPTED — ChangeMessageVisibility answers HTTP 200 — and simply delivers nothing (the queue stays empty until a fresh send).
Emulator: refuses it with HTTP 400 InvalidParameterValue 'Value <receipt handle> for parameter ReceiptHandle is invalid. Reason: Message does not exist or is not available for visibility timeout change.'
Why: a consumer that releases in-flight work after a purge (a normal shutdown/abort path) now takes a hard error it must special-case, where AWS makes the release a harmless no-op.
Fix: the ChangeMessageVisibility handler's treatment of a handle whose message was purged — accept it.
Traces: sqs.visibility-release-of-a-purged-message-is-accepted-and-delivers-nothing.

Cause 8 of 8: the KMS key-usage refusal surfaced by SendMessage is reworded.
AWS: sending to a queue whose KmsMasterKeyId is an asymmetric or sign-verify key is refused with code KMS.InvalidKeyUsageException and the message 'You cannot generate a data key with an asymmetric CMK (Service: AWSKMS; Status Code: 400; Error Code: InvalidKeyUsageException; Request ID: <request-id>; Proxy: null)'. Fixed text apart from the per-request Request ID.
Emulator: answers the right code but the message '<key arn> cannot be used to encrypt or decrypt a message; its KeyUsage must be ENCRYPT_DECRYPT and its key spec a symmetric encryption spec. (Service: AWSKMS; Status Code: 400; Error Code: InvalidKeyUsageException; Request ID: <id>; Proxy: null)' — an emulator-authored sentence in place of AWS's.
Why: a caller matching AWS's KMS sentence (or a runbook quoting it) does not recognise the refusal, and the three scenarios that assert the rekey/key-swap behaviour all stop at the wording.
Fix: the KMS data-key request path's InvalidKeyUsage message.
Traces: sqs.send-message-after-rekeying-to-an-rsa-key-rejected, sqs.send-message-under-sign-verify-kms-key-rejected, sqs.message-sealed-under-a-symmetric-key-stays-receivable-after-an-asymmetric-key-swap.

## Evidence
C1: InvalidAddress message was 'The address https://sqs.us-west-2.amazonaws.com/ is not valid for this endpoint.', expected 'The address https://127.0.0.1:39429/ is not valid for this endpoint.' (the address the request was sent to).
C2: CreateQueue QueueUrl 'https://127.0.0.1:45125/000000000000/<name>.fifo' does not match 'https?://sqs\\.us-west-2\\.[^/]+/000000000000/<name>.fifo'.
C3: expected ('InvalidParameterValue', 'Value {"deadLetterTargetArn":...,"maxReceiveCount":3,"retryLimit":3} for parameter RedrivePolicy is invalid. Reason: Only following attributes are supported: [maxReceiveCount, deadLetterTargetArn].'); got HTTP 200 (CreateQueue returned a QueueUrl / SetQueueAttributes returned 200).
C4: CreateQueue(Attributes={'FifoQueue':'TRUE'}) raised (InvalidParameterValue) 'Can only include alphanumeric characters, hyphens, or underscores. 1 to 80 in length'.
C5: expected ('InvalidParameterValue', 'Value <attempt-id> for parameter receiveRequestDeduplicationId is invalid. Reason: receiveRequestDeduplicationId is invalid.'); got 200 with Messages.
C6: expected the 'Invalid NextToken value. If you are passing in NextToken, you must not change the other request parameters.' refusal; got HTTP 200 with an empty body.
C7: expected ChangeMessageVisibility -> HTTP 200; got (InvalidParameterValue) 'Value <handle> for parameter ReceiptHandle is invalid. Reason: Message does not exist or is not available for visibility timeout change.'
C8: got 'arn:aws:kms:...:key/<id> cannot be used to encrypt or decrypt a message; its KeyUsage must be ENCRYPT_DECRYPT and its key spec a symmetric encryption spec. (Service: AWSKMS; ...)'; expected 'You cannot generate a data key with an asymmetric CMK (Service: AWSKMS; Status Code: 400; Error Code: InvalidKeyUsageException; Request ID: <id>; Proxy: null)'.

## Steps to Reproduce
C1: call ChangeMessageVisibility / PurgeQueue with a path-only QueueUrl naming the word 'account' and read the InvalidAddress message.
C2: CreateQueue and inspect the returned QueueUrl host.
C3: CreateQueue (and SetQueueAttributes) with RedrivePolicy {"deadLetterTargetArn":<dlq>,"maxReceiveCount":3,"retryLimit":3}.
C4: CreateQueue(QueueName='<name>.fifo', Attributes={'FifoQueue':'TRUE'}).
C5: on a FIFO queue, ReceiveMessage with ReceiveRequestAttemptId=X; after the visibility timeout lapses retry with X, and separately retry X with MaxNumberOfMessages=10 / VisibilityTimeout=30.
C6: ListQueues(QueueNamePrefix='<p>-a', MaxResults=1), then ListQueues(QueueNamePrefix='<p>-b', MaxResults=1, NextToken=<token>).
C7: receive a message, PurgeQueue, wait for the purge to finish, then ChangeMessageVisibility with the pre-purge handle.
C8: set a queue's KmsMasterKeyId to an RSA/sign-verify key and SendMessage; read the KMS.InvalidKeyUsageException message.
