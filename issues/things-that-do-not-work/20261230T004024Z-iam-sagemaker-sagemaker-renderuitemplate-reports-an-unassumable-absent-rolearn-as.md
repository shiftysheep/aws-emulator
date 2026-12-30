Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__sagemaker.render-ui-template-role-arn-naming-no-role-rejected iam__sagemaker.render-ui-template-role-not-trusting-sagemaker-rejected
Issue-Key: iam__sagemaker.render-ui-template-role-arn-naming-no-role-rejected|run#19|AssertionError|assert refused["Errors"] == expected, f"preview errors were {refused['Errors']!r}"
Issue-Key: iam__sagemaker.render-ui-template-role-not-trusting-sagemaker-rejected|run#16|AssertionError|assert refused["Errors"] == expected, f"preview errors were {refused['Errors']!r}"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sagemaker#SageMaker
Issue-Commit: 2c35c59fc076429ec0074ea5e9e873fb0dad82b2

# sagemaker RenderUiTemplate reports an unassumable/absent RoleArn as AccessDenied instead of AWS's MisconfiguredRole rendering error

> _Note: this issue was identified against the code base at commit `2c35c59fc076429ec0074ea5e9e873fb0dad82b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RenderUiTemplate

## Description
ONE net-new cause on the iam__sagemaker surface, grounded in two failing behavioral checks that exercise the same handler path. (No open issue owns it: list_existing_issues finds no RenderUiTemplate issue at all; the only neighbouring SageMaker/IAM issues — 20261229T124706Z-iam-sagemaker-2-net-new-causes-describedomain-states.md — cover DescribeDomain tag propagation and tuning-config validation, not template rendering.)

=== Cause 1 of 1: RenderUiTemplate's role check emits RenderingError Code 'AccessDenied' with an STS-style sentence, where AWS emits Code 'MisconfiguredRole' with the improperly-configured-role sentence ===
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) models RenderUiTemplate with required input Task and RoleArn (RoleArn, @length 20..2048, @pattern ^arn:aws[a-z\\-]*:iam::\\d{12}:role/?[a-zA-Z_0-9+=,.@\\-_/]+$), optional UiTemplate/HumanTaskUiArn, and required output RenderedContent + Errors (RenderingErrorList of RenderingError{Code: "A unique identifier for a specific class of errors.", Message: "A human-readable message describing the error."}); the only modelled operation error is ResourceNotFound. The model does not enumerate the rendering-error Code values, so the Code and its sentence are recorded behavior only: AWS answers HTTP 200 and reports the role problem *inside* Errors — for a RoleArn in the caller's account that names no role, and equally for a role whose trust policy does not allow the service principal sagemaker.amazonaws.com to assume it, Errors is exactly one entry with Code 'MisconfiguredRole' and Message 'The role ARN '<RoleArn>' is improperly configured. Make sure the role exists and that its trust relationship policy allows the action "sts:AssumeRole" for the service principal "sagemaker.amazonaws.com".' The fixed text is `The role ARN '` + `' is improperly configured. Make sure the role exists and that its trust relationship policy allows the action "sts:AssumeRole" for the service principal "sagemaker.amazonaws.com".`; the single variable is the RoleArn copied verbatim from the request (the account id, partition and role name in any one recording are that run's values, not part of the template). Both failing checks reach this on a template whose img src applies the grant_read_access filter to an s3:// URI, and both confirm the control path first: the same call with a role that does trust sagemaker.amazonaws.com returns Errors == [] and renders.
Emulator: the same two requests are answered with one Errors entry whose Code is 'AccessDenied' and whose Message is 'SageMaker is not authorized to perform: sts:AssumeRole on resource: <role-arn>. Check if you have a trust relationship for 'sagemaker.amazonaws.com' to assume the role.' — an entirely different error class identifier and an entirely different sentence (an STS authorization phrasing), for both the role-does-not-exist case and the role-trusts-another-principal case.
Why: Code is the documented machine-readable discriminator of the rendering-error class, so a worker-task/A2I console or SDK caller that branches on Errors[].Code == 'MisconfiguredRole' to tell "your execution role is wrong" apart from other rendering failures never matches, and falls through to its generic/unknown branch; anything surfacing Errors[].Message to an operator shows text AWS never produces, and the guidance AWS gives (make sure the role exists and its trust policy allows sts:AssumeRole for sagemaker.amazonaws.com) is replaced by a sentence that asserts an authorization denial the account cannot act on.
Fix: the RenderUiTemplate handler's role-resolution/trust-evaluation branch, where the RenderingError is constructed — it must classify both the absent-role and the untrusted-principal outcome as the single MisconfiguredRole rendering error and render AWS's sentence with the request's RoleArn substituted, rather than reusing the generic sts:AssumeRole access-denied text. The two checks differ only in why the role is unusable, so the classification belongs in one shared place.
Traces: iam__sagemaker.render-ui-template-role-arn-naming-no-role-rejected (role ARN of this account naming no role) and iam__sagemaker.render-ui-template-role-not-trusting-sagemaker-rejected (role whose trust names lambda.amazonaws.com) — 2 checks in one cluster.

## Evidence
Behavioral replay against the booted emulator (569/644 checks passed; these 2 are listed under '### iam__sagemaker' and are marked neither ALREADY FILED nor OWNED).

[mismatch] iam__sagemaker.render-ui-template-role-arn-naming-no-role-rejected
  check_iam__sagemaker_render_ui_template_role_arn_naming_no_role_rejected.py:143
  assert refused["Errors"] == expected
  AssertionError: preview errors were [{'Code': 'AccessDenied', 'Message': "SageMaker is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::<account>:role/sim2real-xsvc-ruta-<suffix>. Check if you have a trust relationship for 'sagemaker.amazonaws.com' to assume the role."}]
  expected == [{'Code': 'MisconfiguredRole', 'Message': "The role ARN '<absent_arn>' is improperly configured. Make sure the role exists and that its trust relationship policy allows the action \"sts:AssumeRole\" for the service principal \"sagemaker.amazonaws.com\"."}]

[mismatch] iam__sagemaker.render-ui-template-role-not-trusting-sagemaker-rejected
  check_iam__sagemaker_render_ui_template_role_not_trusting_sagemaker_rejected.py:137
  assert refused["Errors"] == expected
  AssertionError: preview errors were [{'Code': 'AccessDenied', 'Message': "SageMaker is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::<account>:role/sim2real-xsvc-ruto-<suffix>. Check if you have a trust relationship for 'sagemaker.amazonaws.com' to assume the role."}]
  expected == [{'Code': 'MisconfiguredRole', 'Message': "The role ARN '<other_arn>' is improperly configured. ..."}]

In both checks the positive control immediately before the divergence passes: RenderUiTemplate with a role whose AssumeRolePolicyDocument allows sagemaker.amazonaws.com returns Errors == [], renders the task input, and signs the img src as an https:// URL. So the divergence is confined to how an unusable role is reported, not to rendering generally.

Message anatomy (requirement): fixed text `The role ARN '` … `' is improperly configured. Make sure the role exists and that its trust relationship policy allows the action "sts:AssumeRole" for the service principal "sagemaker.amazonaws.com".`; one variable, the request's RoleArn. The account id and the generated role names in the excerpt above are per-run values and are NOT part of the requirement.

Smithy: RenderUiTemplate output Errors -> RenderingErrorList -> RenderingError{Code (required), Message (required)}; operation errors: [ResourceNotFound]. The Code vocabulary is not modelled, hence 'recorded behavior only' for the value MisconfiguredRole.

## Steps to Reproduce
Against the booted emulator with AWS SDK clients for iam, s3 and sagemaker in one Region:
1. s3: create a bucket and put an object, e.g. key 'page/scan.png'; note its s3:// URI as <image>.
2. iam: CreateRole <trusted> with AssumeRolePolicyDocument allowing Principal {"Service": "sagemaker.amazonaws.com"} to sts:AssumeRole.
3. sagemaker: RenderUiTemplate(RoleArn=<trusted arn>, UiTemplate={'Content': '<crowd-form><h2 id="caption">{{ task.input.caption }}</h2><img src="{{ task.input.image | grant_read_access }}"/></crowd-form>'}, Task={'Input': json of {caption, image: <image>}}).
   Observed and expected agree: HTTP 200, Errors == [], caption rendered, img src an https:// signed URL.
4a. Absent role: take the trusted role's ARN, replace the role name with a name no role has (same account/path), and repeat the RenderUiTemplate call with that RoleArn.
4b. Untrusted role: iam: CreateRole <other> whose trust policy names Principal {"Service": "lambda.amazonaws.com"}, and repeat the RenderUiTemplate call with <other>'s ARN.
   Expected (both): HTTP 200 with Errors == [{'Code': 'MisconfiguredRole', 'Message': "The role ARN '<the RoleArn sent>' is improperly configured. Make sure the role exists and that its trust relationship policy allows the action \"sts:AssumeRole\" for the service principal \"sagemaker.amazonaws.com\"."}].
   Observed (both): HTTP 200 with Errors == [{'Code': 'AccessDenied', 'Message': "SageMaker is not authorized to perform: sts:AssumeRole on resource: <the RoleArn sent>. Check if you have a trust relationship for 'sagemaker.amazonaws.com' to assume the role."}].
5. In 4a, afterwards CreateRole with that previously-absent name and a trust policy allowing sagemaker.amazonaws.com, then repeat the call: it must render with Errors == [].
