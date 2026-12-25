Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-privacy-budget-template-lifecycle
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-privacy-budget-template-lifecycle
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|UpdatePrivacyBudgetTemplate|2xx->2xx|$.privacyBudgetTemplate.arn
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: a7c027b099843adbff3873b1cd1968f9323e9a13

# cleanrooms UpdatePrivacyBudgetTemplate returns a privacy-budget-template ARN missing the membership segment

> _Note: this issue was identified against the code base at commit `a7c027b099843adbff3873b1cd1968f9323e9a13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePrivacyBudgetTemplate

## Description
1 cause.

Cause 1 of 1: UpdatePrivacyBudgetTemplate builds the privacy budget template's ARN without the membership scope that the create and read paths use.
  AWS: Smithy: UpdatePrivacyBudgetTemplate (PATCH /memberships/{membershipIdentifier}/privacybudgettemplates/{privacyBudgetTemplateIdentifier}) returns the required `privacyBudgetTemplate` (target PrivacyBudgetTemplate), whose `arn` member is required. The recorded wire behavior shows AWS returning a membership-scoped ARN of the form arn:aws:cleanrooms:<region>:<accountId>:membership/<membershipId>/privacybudgettemplate/<privacyBudgetTemplateId>, where region, account id, membership id and template id all come from the request and the resource's own state; the ARN is identical to the one the create and read paths of the same fixture return (those steps replay clean). Note that the model's PrivacyBudgetTemplateArn @pattern is the looser `^arn:aws:[\w]+:...:privacybudgettemplate/[\d\w-]+$`; recorded behavior is the membership-scoped form, and the emulator is internally inconsistent either way.
  Emulator: 200, but `$.privacyBudgetTemplate.arn` drops the membership/<membershipId>/ segment, yielding arn:aws:cleanrooms:<region>:<accountId>:privacybudgettemplate/<templateId> (replay: expected 'arn:aws:cleanrooms:us-west-2:000000000000:membership/2163bd75-0f08-4ca0-b942-ffb182601c29/privacybudgettemplate/a2d30279-5b8d-4467-ad33-8c943cccaa3d', got 'arn:aws:cleanrooms:us-west-2:000000000000:privacybudgettemplate/a2d30279-5b8d-4467-ad33-8c943cccaa3d'). The region, account id and template id are per-environment values and are not the divergence; the missing membership path segment is.
  Why: the same logical resource is identified by two different ARNs depending on which call produced it, so a client that caches the ARN from create/get and compares it with the one returned by update sees a mismatch; anything that keys state, tags or IAM resource statements on the ARN, or that parses the membership id back out of it, breaks after an update.
  Fix: the UpdatePrivacyBudgetTemplate handler/serializer's ARN construction - it must reuse the same membership-scoped ARN builder (or the stored arn) that the create and read paths use instead of composing a bare privacybudgettemplate ARN. The open issue 20261209T181751Z-cleanrooms-success-responses-omit-modeled-members-and-mis.md reports mis-populated derived fields on other cleanrooms operations but does not cover UpdatePrivacyBudgetTemplate and does not carry this replay key.
  Traces: cleanrooms-privacy-budget-template-lifecycle#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture cleanrooms-privacy-budget-template-lifecycle, step task#6, operation UpdatePrivacyBudgetTemplate: expected status 200, got 200.

$.privacyBudgetTemplate.arn: value_mismatch
  expected 'arn:aws:cleanrooms:us-west-2:000000000000:membership/2163bd75-0f08-4ca0-b942-ffb182601c29/privacybudgettemplate/a2d30279-5b8d-4467-ad33-8c943cccaa3d'
  got      'arn:aws:cleanrooms:us-west-2:000000000000:privacybudgettemplate/a2d30279-5b8d-4467-ad33-8c943cccaa3d'

The create and get steps of the same fixture replay clean, so the emulator already builds the membership-scoped ARN elsewhere for this very resource; only the update path composes a different one. Model evidence: PrivacyBudgetTemplate.arn is a required member of the required UpdatePrivacyBudgetTemplate output `privacyBudgetTemplate`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the cleanrooms wire fixtures.
2. Create a collaboration and membership, then POST /memberships/{membershipId}/privacybudgettemplates and note privacyBudgetTemplate.arn (membership-scoped).
3. PATCH /memberships/{membershipId}/privacybudgettemplates/{privacyBudgetTemplateId} with new parameters.
4. Compare the arn in the update response with the one from step 2: the update response omits the membership/<membershipId>/ segment (replay cleanrooms-privacy-budget-template-lifecycle step task#6).
