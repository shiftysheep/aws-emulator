Issue-Source: trace-sweep-divergence
Issue-Trace: savingsplans-describe-plans-filter-name-validation
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: savingsplans-describe-plans-filter-name-validation savingsplans-describe-plans-state-value-validation savingsplans-offering-rates-usage-type-pattern-validation savingsplans-offerings-currency-enum-validation savingsplans-offerings-description-pattern savingsplans-offerings-payment-option-enum-validation savingsplans-plan-rates-filter-name-validation
Issue-Shape-Id: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Key: savingsplans|DescribeSavingsPlans|4xx->4xx|$.message
Issue-Key: savingsplans|DescribeSavingsPlansOfferingRates|4xx->4xx|$.message
Issue-Key: savingsplans|DescribeSavingsPlansOfferings|4xx->4xx|$.message
Issue-Key: savingsplans|DescribeSavingsPlanRates|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Trace-Services: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Commit: f60e2fcc266a10a5e790298b7bc604ba2cf53acd

# savingsplans ValidationException messages use generic constraint text instead of AWS wording

> _Note: this issue was identified against the code base at commit `f60e2fcc266a10a5e790298b7bc604ba2cf53acd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSavingsPlans

## Description
The savingsplans emulator rejects invalid input with the right HTTP status (400) and the right error shape (ValidationException), but it renders the `message` member from a generic Smithy constraint-validation serializer instead of the wording AWS uses. Four distinct causes, all of them a wrong `$.message` on a 400 ValidationException. Each must be closed before this issue is submitted.

Cause 1 of 4: DescribeSavingsPlans - unsupported `filters[].name` (and the sibling `states[]` value check in the same cluster).
AWS: Smithy: DescribeSavingsPlans.filters -> SavingsPlanFilterList -> SavingsPlanFilter.name -> enum SavingsPlansFilterName; error ValidationException (httpError 400, required member `message`). For this operation AWS does NOT emit the generic constraint text: the recording shows a service-worded message of the form "Validation error detected when calling the DescribeSavingsPlans operation: Unsupported filter '<name>' used. Allowed filters: [region, ec2-instance-family, commitment, upfront, term, savings-plan-type, payment-option, start, end]". Fixed text: "Validation error detected when calling the ", " operation: Unsupported filter '", "' used. Allowed filters: [...]". Variable parts: the operation name, and the rejected filter name taken verbatim from the request. Note the allowed-filter list AWS advertises here omits `instance-family`, even though the modelled enum carries it - so the advertised set is narrower than the enum (recorded behavior only). The `states` steps in this cluster (savingsplans-describe-plans-state-value-validation#task#2, #task#3) diverge the same way: the emulator serves generic enum-constraint text where the recording shows AWS's service-worded message; the exact expected text per step is in the fixture.
Emulator: "1 validation error detected: Value 'instance-type' at 'originalRequest.filters.1.member.name' failed to satisfy constraint: Member must satisfy enum value set: [region, ec2-instance-family, commitment, upfront, term, savings-plan-type, payment-option, start, end, instance-family]".
Why: a client that matches on AWS's message (or shows it to an operator) sees a message that names a different request path, a different sentence form, and advertises `instance-family` as accepted when AWS does not.
Fix: the DescribeSavingsPlans handler's filter/state validation in the savingsplans crate - this operation needs its own message formatter, ahead of the shared restJson1 constraint serializer.
Traces: savingsplans-describe-plans-filter-name-validation#task#1 (representative), #task#2, #task#4; savingsplans-describe-plans-state-value-validation#task#2, #task#3.

Cause 2 of 4: DescribeSavingsPlansOfferingRates - `usageTypes[]` pattern/length violation reported per-member instead of per-list.
AWS: Smithy: DescribeSavingsPlansOfferingRates.usageTypes -> SavingsPlanRateUsageTypeList, whose member has @length min 0 max 255 and @pattern ^[a-zA-Z0-9_ \/.:-]+$. AWS reports the violation against the LIST member, quoting the whole list rendered in brackets, at path 'baseRequest.usageTypes', and enumerates every member constraint in one bracketed group: "1 validation error detected: Value '[<list items>]' at 'baseRequest.usageTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: ^[a-zA-Z0-9_ \/.:-]+$]". Fixed text: the "1 validation error detected: Value '" / "' at '" / "' failed to satisfy constraint: Member must satisfy constraint: [...]" frame and the three constraint clauses with the limits taken from the model (255, 0, the pattern). Variable parts: the bracketed list value from the request and the input member name (`baseRequest.<member>`).
Emulator: "1 validation error detected: Value 'Example Usage/NoUsage@none_1.0-x' at 'originalRequest.usageTypes.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_ \/.:-]+$" - it indexes into the list, quotes only the offending element, uses the `originalRequest` prefix, and reports only the pattern constraint.
Why: a client parsing the path to highlight the bad field gets a path AWS never emits, and never learns the length bounds AWS reports alongside the pattern.
Fix: the shared restJson1 constraint-violation message serializer for the savingsplans crate - list-member violations must be collapsed onto the list member, use the `baseRequest.` prefix, and emit the member's full constraint group.
Traces: savingsplans-offering-rates-usage-type-pattern-validation#task#2 (representative), #task#3.

Cause 3 of 4: DescribeSavingsPlansOfferings - enum/pattern violations on `currencies`, `paymentOptions` and `descriptions` reported per-member and with the enum set in the wrong order.
AWS: Smithy: DescribeSavingsPlansOfferings.currencies -> CurrencyList of enum CurrencyCode; .paymentOptions -> SavingsPlanPaymentOptionList of enum SavingsPlanPaymentOption; .descriptions -> SavingsPlanDescriptionsList (member @pattern). As in cause 2, AWS reports the whole bracketed list at 'baseRequest.<member>' with a bracketed constraint group: "1 validation error detected: Value '[GBP]' at 'baseRequest.currencies' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [EUR, USD, CNY]]". The enum set is rendered in the order the recording shows (EUR, USD, CNY), which is NOT the model's declaration order (CNY, USD, EUR) - recorded behavior only. Fixed text: the frame plus "Member must satisfy constraint: [Member must satisfy enum value set: [...]]"; variable parts: the bracketed request value, the input member name, and the enum's accepted values.
Emulator: "1 validation error detected: Value 'GBP' at 'originalRequest.currencies.1.member' failed to satisfy constraint: Member must satisfy enum value set: [CNY, USD, EUR]" - per-member path, un-bracketed value, no constraint group, and the enum values in model order.
Why: same as cause 2 - the reported request path does not exist in AWS's output, and the advertised value set is ordered differently from the one AWS documents to callers.
Fix: the same restJson1 constraint-violation message serializer, plus the ordering of the accepted-value list it prints for savingsplans enums.
Traces: savingsplans-offerings-currency-enum-validation#task#1 (representative), #task#2; savingsplans-offerings-payment-option-enum-validation#task#1, #task#2; savingsplans-offerings-description-pattern#task#1, #task#2.

Cause 4 of 4: DescribeSavingsPlanRates - invalid `filters[].name` must use the short service message, not the constraint frame at all.
AWS: Smithy: DescribeSavingsPlanRates.filters -> SavingsPlanRateFilterList -> SavingsPlanRateFilter.name -> enum SavingsPlanRateFilterName (region, instanceType, productDescription, tenancy, productType, serviceCode, usageType, operation); error ValidationException 400. The recording shows AWS answering with the bare message "Invalid filter name <name>" - no "1 validation error detected" preamble, no request path, no constraint clause. Fixed text: "Invalid filter name "; variable part: the rejected filter name copied from the request.
Emulator: "1 validation error detected: Value 'instanceFamily' at 'originalRequest.filters.1.member.name' failed to satisfy constraint: Member must satisfy enum value set: [region, instanceType, productDescription, tenancy, productType, serviceCode, usageType, operation]".
Why: this operation's rejection is handler-level in AWS, so a client matching on AWS's short message never recognises the emulator's reply as the same error.
Fix: the DescribeSavingsPlanRates handler's filter validation in the savingsplans crate - validate filter names in the handler and emit the short message, bypassing the shared constraint serializer.
Traces: savingsplans-plan-rates-filter-name-validation#task#2 (representative), #task#3.

Not covered by the two open savingsplans issues (20261228T004421Z-savingsplans-does-not-retain-plan-tags-listtagsforresource-and.md and 20261228T004421Z-savingsplans-describesavingsplanrates-serves-the-wrong-ec2-rate-card.md), which own the tag-retention and rate-card divergences respectively.

## Evidence
All four causes: HTTP status 400 matches, ValidationException shape matches, only $.message diverges.

Cause 1 (savingsplans-describe-plans-filter-name-validation#task#1, DescribeSavingsPlans, 400 -> 400):
  expected $.message = "Validation error detected when calling the DescribeSavingsPlans operation: Unsupported filter 'instance-type' used. Allowed filters: [region, ec2-instance-family, commitment, upfront, term, savings-plan-type, payment-option, start, end]"
  actual   $.message = "1 validation error detected: Value 'instance-type' at 'originalRequest.filters.1.member.name' failed to satisfy constraint: Member must satisfy enum value set: [region, ec2-instance-family, commitment, upfront, term, savings-plan-type, payment-option, start, end, instance-family]"
  cluster also covers savingsplans-describe-plans-filter-name-validation#task#2,#task#4 and savingsplans-describe-plans-state-value-validation#task#2,#task#3 (5 steps).

Cause 2 (savingsplans-offering-rates-usage-type-pattern-validation#task#2, DescribeSavingsPlansOfferingRates, 400 -> 400):
  expected $.message = "1 validation error detected: Value '[Example Usage/NoUsage@none_1.0-x]' at 'baseRequest.usageTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 255, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: ^[a-zA-Z0-9_ \\/.:-]+$]"
  actual   $.message = "1 validation error detected: Value 'Example Usage/NoUsage@none_1.0-x' at 'originalRequest.usageTypes.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_ \\/.:-]+$"
  cluster covers 2 steps (#task#2, #task#3).

Cause 3 (savingsplans-offerings-currency-enum-validation#task#1, DescribeSavingsPlansOfferings, 400 -> 400):
  expected $.message = "1 validation error detected: Value '[GBP]' at 'baseRequest.currencies' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [EUR, USD, CNY]]"
  actual   $.message = "1 validation error detected: Value 'GBP' at 'originalRequest.currencies.1.member' failed to satisfy constraint: Member must satisfy enum value set: [CNY, USD, EUR]"
  cluster covers 6 steps across savingsplans-offerings-currency-enum-validation, savingsplans-offerings-payment-option-enum-validation and savingsplans-offerings-description-pattern (#task#1, #task#2 of each).

Cause 4 (savingsplans-plan-rates-filter-name-validation#task#2, DescribeSavingsPlanRates, 400 -> 400):
  expected $.message = "Invalid filter name instanceFamily"
  actual   $.message = "1 validation error detected: Value 'instanceFamily' at 'originalRequest.filters.1.member.name' failed to satisfy constraint: Member must satisfy enum value set: [region, instanceType, productDescription, tenancy, productType, serviceCode, usageType, operation]"
  cluster covers 2 steps (#task#2, #task#3).

Model evidence (services/service-com-amazonaws-savingsplans-awssavingsplan/smithy-model/com-amazonaws-savingsplans-awssavingsplan.json): SavingsPlansFilterName enum = [region, ec2-instance-family, commitment, upfront, term, savings-plan-type, payment-option, start, end, instance-family]; SavingsPlanRateFilterName enum = [region, instanceType, productDescription, tenancy, productType, serviceCode, usageType, operation]; CurrencyCode enum = [CNY, USD, EUR]; SavingsPlanRateUsageTypeList member @length 0..255 @pattern ^[a-zA-Z0-9_ \\/.:-]+$; ValidationException httpError 400 with required `message`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the savingsplans wire fixtures (replay_wire_corpus).
2. Cause 1: POST /DescribeSavingsPlans with filters=[{name: "instance-type", values: [...]}] (fixture savingsplans-describe-plans-filter-name-validation, step task#1) and inspect $.message on the 400 ValidationException.
3. Cause 2: POST /DescribeSavingsPlansOfferingRates with a usageTypes element containing a character outside ^[a-zA-Z0-9_ \\/.:-]+$ (fixture savingsplans-offering-rates-usage-type-pattern-validation, step task#2).
4. Cause 3: POST /DescribeSavingsPlansOfferings with currencies=["GBP"] (fixture savingsplans-offerings-currency-enum-validation, step task#1); repeat with an out-of-set paymentOptions value and an out-of-pattern descriptions value.
5. Cause 4: POST /DescribeSavingsPlanRates with filters=[{name: "instanceFamily", ...}] (fixture savingsplans-plan-rates-filter-name-validation, step task#2).
6. In each case the status is 400 and the shape is ValidationException, but $.message carries the generic constraint text instead of the message AWS returns.
