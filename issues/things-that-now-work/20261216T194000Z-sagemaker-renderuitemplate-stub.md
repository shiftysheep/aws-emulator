Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__kms__s3__sagemaker.render-ui-template-url-for-kms-object-without-decrypt-rejected iam__s3__sagemaker.render-ui-template-presign-filters-serve-object-bytes-through-role iam__s3__sagemaker.render-ui-template-url-from-role-without-get-object-rejected iam__sagemaker.render-ui-template-role-arn-naming-no-role-rejected iam__sagemaker.render-ui-template-role-not-trusting-sagemaker-rejected
Issue-Key: sagemaker|RenderUiTemplate|NotImplemented
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3 com.amazonaws.sagemaker#SageMaker
Issue-Commit: 13c2401b214af345850673f5aff6c95fe05295cb

# Implement sagemaker RenderUiTemplate: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `13c2401b214af345850673f5aff6c95fe05295cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RenderUiTemplate

## Description
`RenderUiTemplate` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/render_ui_template.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

5 recorded unit(s) fail on their `RenderUiTemplate` call, so each one unblocks only when `RenderUiTemplate` works: `iam__kms__s3__sagemaker.render-ui-template-url-for-kms-object-without-decrypt-rejected`, `iam__s3__sagemaker.render-ui-template-presign-filters-serve-object-bytes-through-role`, `iam__s3__sagemaker.render-ui-template-url-from-role-without-get-object-rejected`, `iam__sagemaker.render-ui-template-role-arn-naming-no-role-rejected`, `iam__sagemaker.render-ui-template-role-not-trusting-sagemaker-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/render_ui_template.rs`. Replaying the corpus, the emulator refused the `RenderUiTemplate` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the RenderUiTemplate operation: operation RenderUiTemplate is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the sagemaker emulator
Call RenderUiTemplate and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
