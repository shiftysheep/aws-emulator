Issue-Source: trace-sweep-divergence
Issue-Trace: scan-provisioned-products-access-level-filter-members
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: scan-provisioned-products-access-level-filter-members servicecatalog-scan-provisioned-products-parameter-validation servicecatalog-provisioned-product-plan-execute
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|ScanProvisionedProducts|4xx->2xx|$.__type
Issue-Key: servicecatalog|ScanProvisionedProducts|4xx->2xx|$.message
Issue-Key: servicecatalog|ScanProvisionedProducts|4xx->2xx|status
Issue-Key: servicecatalog|ScanProvisionedProducts|4xx->4xx|$.__type
Issue-Key: servicecatalog|DescribeRecord|2xx->2xx|$.RecordDetail.RecordType
Issue-Related: 20261230T083146Z-servicecatalog-validationexception-messages-state-the-wrong-constraint-descriptor.md
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: ac87767695ab85b478d91f98ec9274a1529f816f

# servicecatalog: ScanProvisionedProducts accepts and misclassifies accessLevelFilter.value, and an executed plan's record is typed PROVISION_PRODUCT

> _Note: this issue was identified against the code base at commit `ac87767695ab85b478d91f98ec9274a1529f816f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ScanProvisionedProducts, DescribeRecord

## Description
THREE independent root causes in the Service Catalog emulator, all from wire clusters the replay marked neither stubbed nor owned. Causes 1 and 2 are both in ScanProvisionedProducts' handling of AccessLevelFilter$Value; Cause 3 is in the record ExecuteProvisionedProductPlan opens. All three must be closed before this issue is submitted.

Cause 1 of 3: ScanProvisionedProducts ACCEPTS an accessLevelFilter.value that AWS refuses, answering HTTP 200.
AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): ScanProvisionedProducts.AccessLevelFilter -> AccessLevelFilter, whose Value member targets AccessLevelFilterValue (a plain string) and is documented "The user to which the access level applies. The only supported value is self."; the operation models InvalidParametersException at HTTP 400. Recorded behavior for the refusal: AWS validates that member as a one-element value set at the REQUEST-VALIDATION layer and refuses anything else with HTTP 400, __type 'ValidationException' and the constraint-violation message "<n> validation error detected: Value '<the submitted value>' at 'accessLevelFilter.value' failed to satisfy constraint: Member must satisfy enum value set: [self]". Fixed text: "1 validation error detected: Value '", "' at 'accessLevelFilter.value' failed to satisfy constraint: Member must satisfy enum value set: [self]" — including the bracketed descriptor [self]. Variable part: ONLY the rejected value, taken from the request (a Value carrying a JSON null is rendered as the four characters null, which is what this fixture's step submits; the recording's own 'null' is that request's value, not part of the requirement). A value the member cannot carry is refused whether or not it is empty/absent-shaped.
Emulator: the request is not refused at all — status 200 with a ProvisionedProducts listing, and NO __type and NO message member. Replay detail: "status: expected 400, got 200; $.__type: missing (expected 'ValidationException'); $.message: missing". The handler guards its own Value check with a `.filter(|value| !value.is_empty())`, so any value that reaches it as empty-shaped (null included) skips validation entirely and the listing is served.
Why: a client that mis-sends the access-level filter gets a full account/user listing instead of a refusal, so a scoping mistake is silently served as data rather than surfaced; code that relies on AWS rejecting the malformed filter proceeds on results it was never meant to see.
Fix: ScanProvisionedProducts' request validation — accessLevelFilter.value must be validated as the modelled one-value set before the handler runs, for every submitted value including a null/empty one, rather than by a post-deserialization guard in the handler body.
Traces: scan-provisioned-products-access-level-filter-members#task#2.

Cause 2 of 3: when ScanProvisionedProducts DOES refuse an out-of-set accessLevelFilter.value, it uses the wrong error code and a bespoke sentence.
AWS: same Smithy citation as Cause 1. Recorded behavior: a value outside the supported set is refused with HTTP 400, __type 'ValidationException' and exactly the constraint-violation message of Cause 1 — "1 validation error detected: Value '<the submitted value>' at 'accessLevelFilter.value' failed to satisfy constraint: Member must satisfy enum value set: [self]". Fixed text as in Cause 1; the only variable part is the submitted value ('everyone' in the recording is this fixture's value).
Emulator: the status is right (400) but the error code is 'InvalidParametersException' — the operation's modelled handler error — and the message is this service's own sentence, "Invalid AccessLevelFilter value <value>: the only supported value is self." Replay detail: "$.__type: expected 'ValidationException', got 'InvalidParametersException'; $.message: expected \"...Member must satisfy enum value set: [self]\", got 'Invalid AccessLevelFilter value everyone: the only supported value is self.'". The refusal is constructed in the handler (an InvalidParametersException carrying crate::state::invalid_access_level_value_message) instead of being raised as a request-validation failure.
Why: the error code and the message are both requirements. A client switching on __type sees a modelled operation error where AWS reports a framework validation error, so retry/branching logic and SDK-level error matching take the wrong path; a caller or test comparing the refusal to AWS's never matches, and the message does not name the member path 'accessLevelFilter.value' that tells the caller which field it sent was wrong.
Fix: the same ScanProvisionedProducts request-validation layer as Cause 1 — this member's violation must be answered as ValidationException with the shared constraint-violation formatter (value + member path + 'Member must satisfy enum value set: [self]'), and the handler's bespoke InvalidParametersException for it removed. Note 20261230T083146Z-servicecatalog-validationexception-messages-state-the-wrong-constraint-descriptor.md reports descriptor-WORDING defects for accessLevelFilter.KEY and other members; it does not carry this cluster or accessLevelFilter.value, so it does not cover Causes 1 or 2 — but the per-member descriptor table it asks for is where [self] belongs.
Traces: servicecatalog-scan-provisioned-products-parameter-validation#task#5.

Cause 3 of 3: the record opened by executing a provisioned product plan is typed PROVISION_PRODUCT where AWS types it UPDATE_PROVISIONED_PRODUCT.
AWS: Smithy: ExecuteProvisionedProductPlan returns RecordDetail; RecordDetail.RecordType is a plain string documented as PROVISION_PRODUCT | UPDATE_PROVISIONED_PRODUCT | TERMINATE_PROVISIONED_PRODUCT, so WHICH of those a plan execution opens is recorded behavior only: DescribeRecord(Id=<the RecordId that ExecuteProvisionedProductPlan returned>) reports $.RecordDetail.RecordType == 'UPDATE_PROVISIONED_PRODUCT' for the plan execution this fixture performs. HTTP 200 on both sides; only that member diverges.
Emulator: DescribeRecord answers 200 and reports RecordType 'PROVISION_PRODUCT'. Replay detail: "$.RecordDetail.RecordType: value_mismatch (expected 'UPDATE_PROVISIONED_PRODUCT', got 'PROVISION_PRODUCT')". The handler picks the type from a single boolean — the provisioned product's `plan_created` flag — typing the record PROVISION_PRODUCT when CreateProvisionedProductPlan is what first registered the provisioned product entry and UPDATE_PROVISIONED_PRODUCT otherwise. Hypothesis (neither the model nor the recording states which): either AWS types EVERY plan execution UPDATE_PROVISIONED_PRODUCT, or that flag is still true at execution time for the flow this fixture runs, so the branch picks the provisioning type for a change applied to a provisioned product the account already holds.
Why: RecordType is how a client tells a first provisioning apart from a change to an existing deployment. A consumer reconstructing a provisioned product's history (DescribeRecord, ListRecordHistory, or the console view over them) sees a phantom initial provisioning and finds no update record at all, so change auditing and any selection on RecordType == 'UPDATE_PROVISIONED_PRODUCT' come back empty. One record carries one type, so the response of the execution and every later read of that record are all wrong together.
Fix: the ExecuteProvisionedProductPlan handler and the record it writes into Service Catalog state — the record-type decision it makes for a plan execution (and, if the flag is what is stale, the point in the provisioned-product lifecycle that clears it). Related but distinct: 20261230T161443Z-servicecatalog-updateprovisionedproductproperties-opens-update-provisioned-product-records-and.md reports a wrong record type for UpdateProvisionedProductProperties (a behavioral check, different operation and different expected value), so it does not cover this cause.
Traces: servicecatalog-provisioned-product-plan-execute#task#12.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against this checkout: 648/698 steps passed (92.8%), 50 mismatched, 0 errored, 16 divergence clusters, emulator_up true. The three clusters below are the only clusters with BOTH an empty stub_path and an empty owned_by.

Cause 1 — fixture scan-provisioned-products-access-level-filter-members step task#2, ScanProvisionedProducts, expected 400 / actual 200 (cluster affects that step only):
  status: expected 400, got 200
  $.__type: missing (expected 'ValidationException', got None)
  $.message: missing (expected "1 validation error detected: Value 'null' at 'accessLevelFilter.value' failed to satisfy constraint: Member must satisfy enum value set: [self]", got None)
  ('null' is the value this step submits — a request value filling the template; the sentence, the member path 'accessLevelFilter.value' and the descriptor [self] are the requirement. The emulator returned a normal 200 listing with no error members at all.)
  Source: services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/scan_provisioned_products.rs lines 164-175 — the Value check is reached only via `.and_then(|filter| filter.value.as_deref()).filter(|value| !value.is_empty())`, so an empty/null-shaped Value is never checked.

Cause 2 — fixture servicecatalog-scan-provisioned-products-parameter-validation step task#5, ScanProvisionedProducts, 400/400 (cluster affects that step only):
  $.__type: expected 'ValidationException', got 'InvalidParametersException'
  $.message: expected "1 validation error detected: Value 'everyone' at 'accessLevelFilter.value' failed to satisfy constraint: Member must satisfy enum value set: [self]"
             got      'Invalid AccessLevelFilter value everyone: the only supported value is self.'
  ('everyone' is this step's submitted value.)
  Source: same file, lines 170-174 returning `invalid_parameters(crate::state::invalid_access_level_value_message(value))`, and the helper at lines 248-257 which constructs InvalidParametersException.

Cause 3 — fixture servicecatalog-provisioned-product-plan-execute step task#12, DescribeRecord, 200/200 (cluster affects that step only):
  $.RecordDetail.RecordType: value_mismatch (expected 'UPDATE_PROVISIONED_PRODUCT', got 'PROVISION_PRODUCT')
  Every other member of the RecordDetail matched, and every other step of that fixture passed.
  Source: services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/execute_provisioned_product_plan.rs lines 280-283:
    let record_type = match provisioned.plan_created { true => crate::state::RECORD_TYPE_PROVISION_PRODUCT, false => crate::state::RECORD_TYPE_UPDATE_PROVISIONED_PRODUCT };
  written onto the stored record at line 312 and read back by DescribeRecord from that one record (line 352 / state.remember_record).

Smithy citations (model services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): AccessLevelFilter.Value -> AccessLevelFilterValue (string), documented "The only supported value is self"; AccessLevelFilterKey enum values [Account, Role, User]; ScanProvisionedProducts models InvalidParametersException at HTTP 400; ExecuteProvisionedProductPlan returns RecordDetail and models InvalidParametersException / InvalidStateException / ResourceNotFoundException at 400; RecordDetail.RecordType is an unconstrained string documented as PROVISION_PRODUCT | UPDATE_PROVISIONED_PRODUCT | TERMINATE_PROVISIONED_PRODUCT. The ValidationException code, the [self] descriptor and the record type a plan execution opens are recorded behavior only — the model does not state them.

## Steps to Reproduce
Cause 1: ScanProvisionedProducts(AccessLevelFilter={'Key': 'Account', 'Value': <null>}) — a filter whose Value member is present but carries no usable value. AWS answers HTTP 400 with __type 'ValidationException' and "1 validation error detected: Value 'null' at 'accessLevelFilter.value' failed to satisfy constraint: Member must satisfy enum value set: [self]"; the emulator answers HTTP 200 with a ProvisionedProducts listing and no error members.

Cause 2: ScanProvisionedProducts(AccessLevelFilter={'Key': 'Account', 'Value': 'everyone'}). Both answer HTTP 400; read $.__type and $.message — AWS reports 'ValidationException' with the constraint-violation sentence naming 'accessLevelFilter.value' and the set [self], the emulator reports 'InvalidParametersException' with 'Invalid AccessLevelFilter value everyone: the only supported value is self.'

Cause 3: run the provisioned-product plan flow of fixture servicecatalog-provisioned-product-plan-execute — create a portfolio and a CLOUD_FORMATION_TEMPLATE product, associate them, read the launch path, CreateProvisionedProductPlan for the provisioned product, wait for the plan to reach CREATE_SUCCESS, ExecuteProvisionedProductPlan(PlanId=<plan>, IdempotencyToken=<token>), then DescribeRecord(Id=<the RecordId the execution returned>). AWS reports $.RecordDetail.RecordType == 'UPDATE_PROVISIONED_PRODUCT'; the emulator reports 'PROVISION_PRODUCT'. ListRecordHistory over the same provisioned product reports the same wrong type, since both read the one stored record.
