Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm.inventory-usages-of-imported-certificate-rejected-outside-management
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm.inventory-usages-of-imported-certificate-rejected-outside-management|run#16|AssertionError|assert (code, status) == ("AccessDeniedException", 400), (
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 59631a873e9a3b050afacc1c519ae9b1dc155ad1

# ACM ListInventoryUsages is still a scaffold stub: every call answers HTTP 501 NotImplemented instead of the organization authorization refusal (or a usage page)

> _Note: this issue was identified against the code base at commit `59631a873e9a3b050afacc1c519ae9b1dc155ad1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInventoryUsages

## Description
One net-new root cause in the ACM Certificate Inventory surface.

Cause 1 of 1: ListInventoryUsages is unimplemented — its handler returns the scaffold's not_implemented error, so the operation answers HTTP 501 with error code 'NotImplemented' for every well-formed request, and neither its success shape nor any of its modeled refusals is reachable.
AWS: Smithy com.amazonaws.acm#ListInventoryUsages (awsJson1_1) takes CertificateIdentifier (ContentHashIdentifier, required, @length 1..64, @pattern ^[a-z0-9]{1,64}$), MaxResults (Integer, @range 1..100) and NextToken (String, @length 1..2048), and returns {Usages (InventoryUsageList, required, @length ..100), NextToken, TotalCount (Long, required), TotalCountRelation (enum AT_LEAST|EXACT, required)}; it is @readonly and @paginated. Its modeled errors are AccessDeniedException, InternalServerException, ResourceNotFoundException, ThrottlingException and ValidationException. The operation's own documentation (carried in the scaffold file's "Modeled contract" block) states: "The caller must be the organization's management account or its delegated administrator. If the caller's account is not in an organization, or the caller is neither of these accounts, the operation returns AccessDeniedException. The message names the unmet condition." The recorded behavior for a caller that is neither — the ordinary single-account caller the check runs as, listing usages of its OWN imported certificate by that certificate's DER SHA-256 — is a refusal with error code AccessDeniedException at HTTP 400 (the model's default httpError for this shape is 403, so 400 is recorded behavior only for this service) whose message is the fixed sentence for that unmet condition: "Only the organization's management account or its delegated administrator for Certificate Inventory can perform this operation." That sentence is entirely fixed text — no request or state value is interpolated into it; the only variable thing is WHICH unmet-condition sentence is selected.
Emulator: HTTP 501 with Error.Code 'NotImplemented' and the scaffold message 'operation ListInventoryUsages is scaffolded but not implemented in this emulator'. The modeled @pattern refusal on CertificateIdentifier IS enforced (an uppercase identifier is correctly refused with ValidationException 400 and AWS's constraint-violation wording), because constraint validation runs ahead of the handler — so the stub is the ONLY thing between a valid request and the modeled response.
Why: 501 is a server-fault status. A client cannot tell "this account is not permitted to read the organization's certificate inventory" from "the service is down": SDK retry policies treat 501 as non-retryable server breakage rather than surfacing the modeled AccessDeniedException, error-class matching on AccessDeniedException never fires, and the entire Certificate Inventory usage-listing surface (including its NextToken pagination, TotalCount/TotalCountRelation contract and the documented ResourceNotFoundException before the first PutInventoryConfiguration) is unobservable. Nothing built on inventory usage enumeration can be exercised against the emulator at all.
Fix: the operation's handler — services/service-com-amazonaws-acm-certificatemanager/src/ops/list_inventory_usages.rs (line 185 returns Err(crate::scaffolded::Scaffolded::not_implemented("ListInventoryUsages"))); replace it with the organization-authorization gate feeding the access-denied envelope with the unmet-condition sentence, plus the inventory read and its pagination, and delete the '//! SCAFFOLDED, NOT IMPLEMENTED' marker on line 4.
Traces: acm.inventory-usages-of-imported-certificate-rejected-outside-management.

Open issues that do NOT cover this cause, checked before filing: 20261022T143245Z-acm-seven-modeled-operations-answer-http-501-notimplemented.md enumerates the ACM 501 stubs it covers by name (ExportCertificate, TagResource, UntagResource, RenewCertificate, DescribeAcmeAccount, ListAcmeEndpoints, GetAcmeExternalAccountBindingCredentials, and the already-filed set it lists) — ListInventoryUsages is in none of them, and each stub is its own handler file and its own cause. 20261220T111202Z-acm-getinventoryconfiguration-names-the-wrong-unmet-condition-when.md concerns a wrong unmet-condition SENTENCE on GetInventoryConfiguration, which is implemented and answers 400; it does not touch ListInventoryUsages. 20261217T054918Z-acm-validation-error-messages-diverge-from-aws-wording.md bundles ListInventoryUsages' ValidationException WORDING, which the replay shows now passes; the authorization leg behind it is still a 501 stub and is not covered there.

## Evidence
Failing check acm.inventory-usages-of-imported-certificate-rejected-outside-management (verdict: mismatch).
AssertionError at check_acm_inventory_usages_of_imported_certificate_rejected_outside_management.py line 130: "ListInventoryUsages of the own certificate gave 'NotImplemented' with HTTP 501, expected AccessDeniedException 400".

The check reached that assertion having already passed every preceding leg, so the divergence is isolated to this one call:
  - ImportCertificate returned a well-shaped certificate ARN; DescribeCertificate read it back as IMPORTED/ISSUED with the imported DomainName; GetCertificate served the certificate with the same DER SHA-256 — all PASS.
  - list_inventory_usages(CertificateIdentifier=<identifier>.upper()) was refused with ValidationException 400 and the exact AWS message "1 validation error detected: Value at 'certificateIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{1,64}" — PASS (modeled constraint validation runs before the handler).
  - list_inventory_usages(CertificateIdentifier=<der-sha256>, MaxResults=10):
      Expected: HTTP 400, Error.Code "AccessDeniedException", Error.Message "Only the organization's management account or its delegated administrator for Certificate Inventory can perform this operation." (whole sentence is fixed text for this unmet condition).
      Actual:   HTTP 501, Error.Code "NotImplemented".

Source confirmation in the checkout: services/service-com-amazonaws-acm-certificatemanager/src/ops/list_inventory_usages.rs line 4 carries "//! SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 `NotImplemented`" and line 185 ends handle() with Err(crate::scaffolded::Scaffolded::not_implemented("ListInventoryUsages")).
Model grounding: smithy_query(operation="ListInventoryUsages") — input CertificateIdentifier required @length 1..64 @pattern ^[a-z0-9]{1,64}$, MaxResults @range 1..100, NextToken @length 1..2048; output Usages/TotalCount/TotalCountRelation required; errors AccessDeniedException (httpError 403 modeled; recorded 400), InternalServerException, ResourceNotFoundException, ThrottlingException, ValidationException; paginated(inputToken=NextToken, outputToken=NextToken, pageSize=MaxResults, items=Usages); readonly.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Import a self-signed certificate: acm.import_certificate(Certificate=<PEM>, PrivateKey=<PEM>) and keep the returned CertificateArn.
3. Compute the inventory identifier for that certificate: lowercase hex SHA-256 of its DER bytes.
4. Call acm.list_inventory_usages(CertificateIdentifier=<that identifier>, MaxResults=10) as the ordinary (non-management, non-delegated-administrator) caller.
5. Observe HTTP 501 with Error.Code 'NotImplemented'. Expected: HTTP 400 with Error.Code 'AccessDeniedException' and Error.Message "Only the organization's management account or its delegated administrator for Certificate Inventory can perform this operation."
6. Re-replay acm.inventory-usages-of-imported-certificate-rejected-outside-management to confirm the fix; the check also asserts the certificate is unchanged after the refusal (Status ISSUED, InUseBy []) and that DescribeCertificate on the deleted ARN answers ResourceNotFoundException with "Could not find certificate <certificate-arn>."
