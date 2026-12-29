Issue-Source: trace-sweep-divergence
Issue-Trace: sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found
Issue-Shape-Id: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Key: sqs|ReceiveMessage|2xx->2xx|$.Messages[*].Body
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: d466a7bb48410d2061183b180fea3ddcd50b6e74

# sqs ReceiveMessage: delivered SNS notification envelope announces SigningCertURL/UnsubscribeURL on an authority the emulator does not serve

> _Note: this issue was identified against the code base at commit `d466a7bb48410d2061183b180fea3ddcd50b6e74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReceiveMessage

## Description
Cause 1 of 1: the SNS notification envelope the emulator writes into a subscribed SQS queue renders `SigningCertURL` and `UnsubscribeURL` on an authority that is neither the SNS endpoint host for the topic's region nor the authority the emulator is actually reached on in the very same run, so neither URL is dereferenceable by the client that reads the message.

AWS: recorded behavior only. The Notification JSON an SNS subscription delivers into an SQS queue is a message body, not a modeled output shape — smithy_query on the SNS model (com.amazonaws.sns#AmazonSimpleNotificationService, Publish/Subscribe closures) binds no shape for it — so the requirement comes from the recording. The recorded envelope carries, in order, `Type`, `MessageId`, `TopicArn`, `Message`, `Timestamp`, `SignatureVersion`, `Signature`, `SigningCertURL`, `UnsubscribeURL`. The FIXED text of the two URL members is: the `https` scheme; the path shape `/SimpleNotificationService-<32-hex fingerprint>.pem`; the query `?Action=Unsubscribe&SubscriptionArn=<subscription ARN>`; and the rule that the authority is an authority that actually serves SNS for the reader that follows the URL. The VARIABLE parts are the certificate fingerprint and the SubscriptionArn, both drawn from the emulator's own state. The recorded literal `sns.us-west-2.amazonaws.com`, the recorded fingerprint `1e59c4574facfe41babdb2d652f8ebef`, the recorded `Timestamp` and the recorded `Signature` are one recording's fill-ins and are NOT the requirement — the per-run Timestamp and Signature differences in this cluster are explicitly excluded from this finding.

Emulator: replay of fixture `sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found` step `task#9` (ReceiveMessage) returns HTTP 200 with `$.Messages[0].Body` classified `host_not_own`. `Type`, `MessageId`, `TopicArn`, `Message` and `SignatureVersion` all match the recording; the two URL members are emitted as `https://127.0.0.1:38935/SimpleNotificationService-<fingerprint>.pem` and `https://127.0.0.1:38935/?Action=Unsubscribe&SubscriptionArn=...`. The replay summary for the SAME run records the emulator's own data listener as accepting on a different port (`/__admin/health answered 200 and the :39799 data listener accepts`). This is not a recording-versus-environment difference in a per-run value: inside ONE run the emulator announced :38935 while being reached on :39799, so the envelope names an address other than the address this process is served at.

Why: a client that trusts the envelope follows these URLs. A subscriber verifying the notification signature fetches `SigningCertURL` and dials an authority nothing in this process listens on, so verification fails outright instead of succeeding; a subscriber implementing one-click unsubscribe by GETting `UnsubscribeURL` cannot unsubscribe at all. Because the announced authority is not even the emulator's own listener, client-side endpoint rewriting cannot recover it — the value is wrong wherever it is read.

Fix: the SNS notification-envelope composer in the SNS delivery path (the component in `services/service-com-amazonaws-sns-amazonsimplenotificationservice` that renders the Notification JSON for a subscription delivery and formats `SigningCertURL`/`UnsubscribeURL`). It must derive the URL authority at render time from the endpoint this process is being served on — the post-bind address of the socket its data listener accepts on — rather than from a separately captured or configured address that can go stale, while keeping the path and query shape the recording shows. Note that issue `20261218T011617Z-sqs-sns-notification-envelope-delivered-to-sqs-announces-a` filed this same body key previously and was resolved by DECLINING it as a per-run value, on the claim that the announced base is taken "from the post-bind address of the one socket it accepts on"; this replay contradicts that claim within a single run (announced :38935, served :39799), and that issue is resolved, so it does not cover this failure.

Traces: sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found#task#9 (ReceiveMessage, $.Messages[0].Body, host_not_own).

## Evidence
Fixture `sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found`, step `task#9`, operation ReceiveMessage, service sqs, verdict mismatch. Expected status 200, actual status 200; the only diverging key is `$.Messages[0].Body`, classified `host_not_own`.

Expected (recorded) envelope fragment:
  "SigningCertURL" : "https://sns.us-west-2.amazonaws.com/SimpleNotificationService-1e59c4574facfe41babdb2d652f8ebef.pem",
  "UnsubscribeURL" : "https://sns.us-west-2.amazonaws.com/?Action=Unsubscribe&SubscriptionArn=arn:aws:sns:us-west-2:000000000000:sim2real-probe-sns-sub-5260110a:8ae8004a-dad5-422c-8c60-cb99c0d121e6"

Actual envelope fragment:
  "SigningCertURL" : "https://127.0.0.1:38935/SimpleNotificationService-c4558ab7fb304311d698c21e59130ccc.pem",
  "UnsubscribeURL" : "https://127.0.0.1:38935/?Action=Unsubscribe&SubscriptionArn=arn:aws:sns:us-west-2:000000000000:sim2real-probe-sns-sub-5260110a:8ae8004a-dad5-422c-8c60-cb99c0d121e6"

Same-run emulator address, from the replay summary: "/__admin/health answered 200 and the :39799 data listener accepts". The announced authority 127.0.0.1:38935 is therefore not the authority this process was reached on for the step that produced the body.

Matching members (not part of this finding): Type="Notification", MessageId="18b5f66e-dbf0-404d-901a-24cb5d7fd0a4", TopicArn="arn:aws:sns:us-west-2:000000000000:sim2real-probe-sns-sub-5260110a", Message="sim2real-probe-message-envelope", SignatureVersion="1". Excluded as per-run values: Timestamp and Signature.

## Steps to Reproduce
1. Clone the repository and boot the emulator built from that checkout; note the port its data listener accepts on (this run: :39799).
2. Replay the wire corpus for trace set simparity-wire-aws-v1.
3. Replay fixture `sns-sqs-subscription-defaults-envelope-then-raw-delivery-queue-policy-cleared-and-not-found` through step `task#9`: it creates an SNS topic, subscribes an SQS queue with default (envelope) delivery, publishes a message, then calls SQS ReceiveMessage.
4. Parse the Notification JSON in `$.Messages[0].Body` of the ReceiveMessage response.
5. Observe `SigningCertURL` and `UnsubscribeURL` are rendered on authority `127.0.0.1:38935` while the emulator is served on :39799, and that fetching either URL reaches nothing — the step is reported as `host_not_own` on `$.Messages[0].Body`.
