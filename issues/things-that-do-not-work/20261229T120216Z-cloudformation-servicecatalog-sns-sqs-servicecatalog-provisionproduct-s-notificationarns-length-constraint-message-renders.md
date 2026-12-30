Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__servicecatalog__sns__sqs.provision-product-six-notification-arns-rejected
Issue-Key: cloudformation__servicecatalog__sns__sqs.provision-product-six-notification-arns-rejected|run#16|AssertionError|assert got == ("ValidationException", (
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.servicecatalog#AWS242ServiceCatalogService com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# servicecatalog: ProvisionProduct's NotificationArns length-constraint message renders the value as "6 items" instead of the bracketed list of ARNs (1 cause)

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ProvisionProduct

## Description
Cause 1 of 1: the ValidationException ProvisionProduct returns for more than five NotificationArns renders the offending value as a count rather than as the submitted list.

AWS: Service Catalog refuses a ProvisionProduct whose NotificationArns holds more than five entries with ValidationException and the standard AWS SDK-framework constraint message `1 validation error detected: Value '<rendered value>' at 'notificationArns' failed to satisfy constraint: Member must have length less than or equal to 5`, where `<rendered value>` is the submitted list rendered as `[arn1, arn2, ...]` (recorded behavior only). Fixed text: `1 validation error detected: Value '`, `' at 'notificationArns' failed to satisfy constraint: Member must have length less than or equal to 5`. Variable parts: the bracketed, comma-space-joined list of the ARNs the request sent; the limit 5 and the member path `notificationArns` are from the model.
Emulator: the same code and frame, but the value renders as `6 items` — the element count instead of the elements.
Why: the message is a requirement; a caller (or a test) that reads which values were rejected gets a count it cannot map back to the ARNs it sent, and the refusal cannot be reproduced against AWS.
Fix: the constraint-violation renderer used by the ProvisionProduct input validation — render a list-typed value as the bracketed list of its members, not as its length.
Note: an open issue, 20261117T145304Z-cloudformation-sns-cloudformation-createstack-s-notificationarns-length-constraint-message-renders.md, reports the same rendering fault in CloudFormation's CreateStack. This finding is Service Catalog's own handler and is not covered by it.
Traces: cloudformation__servicecatalog__sns__sqs.provision-product-six-notification-arns-rejected.

## Evidence
Expected ('ValidationException', "1 validation error detected: Value '[arn:aws:sns:...:t1, arn:aws:sns:...:t2, ... ]' at 'notificationArns' failed to satisfy constraint: Member must have length less than or equal to 5"); got ('ValidationException', "1 validation error detected: Value '6 items' at 'notificationArns' failed to satisfy constraint: Member must have length less than or equal to 5"). The ARNs themselves are per-run values filling the template.

## Steps to Reproduce
1. Create six SNS topics; create a Service Catalog product, portfolio, principal grant and launch path.
2. sc.provision_product(ProductId=..., ProvisioningArtifactId=..., PathId=..., ProvisionedProductName=..., ProvisionToken=..., NotificationArns=[<six topic ARNs>]).
3. Read Error.Code and Error.Message: the message must quote the bracketed list of the six ARNs.
