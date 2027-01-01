Issue-Source: trace-sweep-divergence
Issue-Trace: billing-get-billing-preferences-filter-value-charset-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: billing-get-billing-preferences-filter-value-charset-rejected billing-get-billing-preferences-filter-value-count-bound billing-get-billing-preferences-filter-value-length-bound-rejected billing-get-billing-preferences-filters-takes-exactly-one-filter billing-associate-source-views-billing-view-arn-pattern-rejected billing-get-billing-preferences-next-token-length billing-get-billing-preferences-next-token-off-pattern-refused billing-list-billing-view-segments-bounds-refused billing-redeem-credits-promo-code-refused
Issue-Shape-Id: com.amazonaws.billing#AWSBilling
Issue-Key: billing|GetBillingPreferences|4xx->2xx|$.__type
Issue-Key: billing|GetBillingPreferences|4xx->2xx|$.message
Issue-Key: billing|GetBillingPreferences|4xx->2xx|$.reason
Issue-Key: billing|GetBillingPreferences|4xx->2xx|status
Issue-Key: billing|GetBillingPreferences|4xx->2xx|$.fieldList
Issue-Key: billing|AssociateSourceViews|4xx->4xx|$.message
Issue-Key: billing|GetBillingPreferences|4xx->4xx|$.reason
Issue-Key: billing|ListBillingViewSegments|4xx->4xx|$.fieldList
Issue-Key: billing|ListBillingViewSegments|4xx->4xx|$.message
Issue-Key: billing|ListBillingViewSegments|4xx->4xx|$.reason
Issue-Key: billing|RedeemCredits|4xx->4xx|$.message
Issue-Related: 20261229T133651Z-billing-validationexception-fieldlist-names-the-element-path-instead.md
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Trace-Services: com.amazonaws.billing#AWSBilling
Issue-Commit: a5a1ceb100279bb4617592d0b000b6eba1ff2a95

# billing refusal messages are emulator-authored and two GetBillingPreferences filter refusals never fire

> _Note: this issue was identified against the code base at commit `a5a1ceb100279bb4617592d0b000b6eba1ff2a95`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetBillingPreferences

## Description
SIX net-new causes sharing one fault: billing refusals are authored by the emulator rather than reproduced as AWS words them — and in two of the six the refusal is not raised at all, so an invalid request is answered 200. Both halves break a client that branches on the error: the first changes the sentence it shows or matches, the second removes the error entirely.

Cause 1 of 6 — GetBillingPreferences serves 200 for an unresolvable credit-preference key instead of refusing it.
AWS: refuses 400 ValidationException with reason "fieldValidationFailed" and message "Invalid credit ID: <creditId>" — fixed text "Invalid credit ID: ", with the credit identifier taken verbatim from the request's filter value (the recording's 90000000000000000001 is one such value, not part of the template).
Emulator: answers 200 with a preferences page and no error members at all.
Why: a caller filtering CREDIT_PREFERENCE_OPTIONS by a credit id that does not exist is handed a success page instead of being told the id is wrong, so a typo silently reads as "no preferences set" rather than an error.
Fix: GetBillingPreferences' filter validation — resolve and refuse unknown PREFERENCE_KEY credit ids before building the page.
Traces: billing-get-billing-preferences-filter-value-charset-rejected#task#2 (cluster representative), also billing-get-billing-preferences-filter-value-count-bound#task#4, billing-get-billing-preferences-filter-value-length-bound-rejected#task#1, billing-get-billing-preferences-filters-takes-exactly-one-filter#task#3.

Cause 2 of 6 — GetBillingPreferences serves 200 for a filter sent against a feature that does not support filtering.
AWS: refuses 400 ValidationException with message "Filter input not allowed", reason "Filtering unsupported for this feature", and fieldList [{"name": "filters", "message": "unsupported"}] — all fixed text; the only variable part is which feature was asked for, which does not appear in the sentence.
Emulator: answers 200 with no error members.
Why: the caller believes its filter was applied and trusts a page that was in fact computed unfiltered — a silently wrong RESULT, not just a wrong message.
Fix: GetBillingPreferences' handler — gate `filters` on the requested feature before reading state.
Traces: billing-get-billing-preferences-filter-value-charset-rejected#task#3 (cluster representative), also billing-get-billing-preferences-filters-takes-exactly-one-filter#task#4.

Cause 3 of 6 — AssociateSourceViews' invalid-billing-view-arn refusal quotes the WRONG ARN.
AWS: the message is "[<arn>] is an invalid billing view arn" — fixed text "[", "] is an invalid billing view arn", with <arn> being the OFFENDING SOURCE VIEW ARN taken from the request's sourceViews entry (Smithy AssociateSourceViews.sourceViews, BillingViewSourceViewsList @length 1..10; the arn pattern is ^arn:aws[a-z-]*:(billing)::[0-9]{12}:billingview/[a-zA-Z0-9/:_\+=\.\-@]{0,75}[a-zA-Z0-9]$).
Emulator: substitutes the TARGET view's own `arn` instead — it echoes the request's `arn` member where AWS echoes the rejected sourceViews element.
Why: the caller is told the view it is editing is invalid rather than which source view it passed is invalid, so it cannot identify the bad element of its list. The ARN values themselves differ per environment; the requirement is WHICH request member the template is filled from.
Fix: AssociateSourceViews' validation — fill the message from the rejected sourceViews element, not from the request's arn.
Traces: billing-associate-source-views-billing-view-arn-pattern-rejected#task#2.

Cause 4 of 6 — GetBillingPreferences' invalid-pagination-token refusal is reworded and mis-reasoned.
AWS: message "The provided token is invalid." (fixed text, no variable part), the same sentence repeated in fieldList[0].message, and reason "fieldValidationFailed". Smithy PageToken: @length 1..4095, @pattern ^[-a-zA-Z0-9+=/_]+$.
Emulator: message "nextToken is not a token this service issued", fieldList[0].message "The pagination token is not valid.", reason "cannotParse" — three emulator-authored substitutions in one body.
Why: a client matching the refusal sentence (or branching on reason to tell "malformed" from "field invalid") takes the wrong arm, and the two different sentences in message vs fieldList are internally inconsistent in a way AWS never is.
Fix: GetBillingPreferences' nextToken validation — emit AWS's sentence in both places and classify the reason as fieldValidationFailed.
Traces: billing-get-billing-preferences-next-token-length#task#3 (cluster representative), also billing-get-billing-preferences-next-token-off-pattern-refused#task#2.

Cause 5 of 6 — ListBillingViewSegments' future-begin-date refusal is reworded and reclassified as a field violation.
AWS: message "Start timestamp cannot be in the future" (fixed text; the rejected instant is NOT quoted), reason "other", and NO fieldList. Smithy BillingViewSegmentTimeRange$beginDateInclusive documents "The inclusive start of the time range. This value can't be in the future."
Emulator: message "timeRange: beginDateInclusive can't be in the future", reason "fieldValidationFailed", and an invented fieldList [{"name": "timeRange", "message": "beginDateInclusive can't be in the future"}].
Why: the sentence differs, the reason mislabels a semantic refusal as a constraint failure, and a client that iterates fieldList sees an entry AWS does not send.
Fix: ListBillingViewSegments' timeRange validation — AWS's sentence, reason "other", no fieldList.
Traces: billing-list-billing-view-segments-bounds-refused#task#3.

Cause 6 of 6 — RedeemCredits conflates an off-pattern promoCode with an unredeemable one.
AWS: Smithy RedeemCredits.promoCode is required, @length 1..256, @pattern [^<>"&\%|'\n\t]*. A promoCode containing a forbidden character is a CONSTRAINT violation, refused with the shared template "1 validation error detected: Value '<promoCode>' at 'promoCode' failed to satisfy constraint: Member must satisfy regular expression pattern: [^<>\"&\\%|'\n\t]*" — fixed text as in the template, with the submitted code and the modelled pattern as its variable parts.
Emulator: answers the business-level sentence "The promotional code you entered is not valid", i.e. it skips the pattern check and reports the code as unredeemable.
Why: a caller is told its (well-formed-looking) code was rejected by the promotions system when in fact the SDK-level shape check should have fired, so it retries with support rather than fixing the character it sent.
Fix: RedeemCredits' validation — apply the promoCode @pattern/@length constraints before the redemption lookup.
Traces: billing-redeem-credits-promo-code-refused#task#1.

No open billing issue carries any of these replay keys. 20261209T094814Z-billing-contract-plane-not-found-refusals-reword-aws is the same FAMILY of defect (reworded refusals) but is resolved and covers the contract plane, not these operations.

## Evidence
Replay of simparity-wire-aws-v1 (score 82.1%, 38 mismatched steps of 212).

Cause 1 — service=billing|GetBillingPreferences|status=400->200, affected_count 4:
  status: expected 400, got 200
  $.__type: expected 'ValidationException', got None
  $.message: expected 'Invalid credit ID: 90000000000000000001', got None
  $.reason: expected 'fieldValidationFailed', got None

Cause 2 — service=billing|GetBillingPreferences|status=400->200, affected_count 2:
  status: expected 400, got 200
  $.__type: expected 'ValidationException', got None
  $.fieldList: expected [{"message": "unsupported", "name": "filters"}], got None
  $.message: expected 'Filter input not allowed', got None
  $.reason: expected 'Filtering unsupported for this feature', got None

Cause 3 — service=billing|AssociateSourceViews|status=404->404|keys=$.message:
  $.message: expected '[arn:aws:billing::000000000000:billingview/custom-sim2real-probe-billing-src-91c8059a] is an invalid billing view arn'
           got      '[arn:aws:billing::000000000000:billingview/custom-sim2real-probe-billing-view-d0109ceb] is an invalid billing view arn'
  (the ARN the template is filled from is the request's `arn` instead of the rejected sourceViews element; the ids themselves are per-run)

Cause 4 — service=billing|GetBillingPreferences|status=400->400|keys=$.fieldList[0].message,$.message,$.reason, affected_count 2:
  $.fieldList[0].message: expected 'The provided token is invalid.', got 'The pagination token is not valid.'
  $.message: expected 'The provided token is invalid.', got 'nextToken is not a token this service issued'
  $.reason: expected 'fieldValidationFailed', got 'cannotParse'

Cause 5 — service=billing|ListBillingViewSegments|status=400->400|keys=$.fieldList,$.message,$.reason:
  $.fieldList: expected None, got [{"name": "timeRange", "message": "beginDateInclusive can't be in the future"}]
  $.message: expected 'Start timestamp cannot be in the future', got "timeRange: beginDateInclusive can't be in the future"
  $.reason: expected 'other', got 'fieldValidationFailed'

Cause 6 — service=billing|RedeemCredits|status=400->400|keys=$.message:
  $.message: expected "1 validation error detected: Value 'PROMO<CODE' at 'promoCode' failed to satisfy constraint: Member must satisfy regular expression pattern: [^<>\"&\\%|'\n\t]*"
           got      'The promotional code you entered is not valid'

Model citations (services/service-com-amazonaws-billing-awsbilling/smithy-model/com-amazonaws-billing-awsbilling.json): GetBillingPreferences.nextToken -> PageToken @length 1..4095 @pattern ^[-a-zA-Z0-9+=/_]+$; GetBillingPreferences.filters -> BillingFeatureFilters @length 1..1, BillingFeatureFilter.name doc "Currently the only supported value is PREFERENCE_KEY"; AssociateSourceViews.sourceViews required, BillingViewSourceViewsList @length 1..10, BillingViewArn pattern; BillingViewSegmentTimeRange$beginDateInclusive doc "This value can't be in the future"; RedeemCredits.promoCode required @length 1..256 @pattern [^<>"&\%|'\n\t]*; ValidationException{message, reason, fieldList}.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: fixture billing-get-billing-preferences-filter-value-charset-rejected, step task#2 — GetBillingPreferences filtering CREDIT_PREFERENCE_OPTIONS by a credit id that was never created; expect 400 "Invalid credit ID: <id>", observe 200.
4. Cause 2: same fixture, step task#3 — GetBillingPreferences sending `filters` for a feature that does not support filtering; expect 400 "Filter input not allowed" with reason "Filtering unsupported for this feature", observe 200.
5. Cause 3: fixture billing-associate-source-views-billing-view-arn-pattern-rejected, step task#2 — AssociateSourceViews with an off-pattern sourceViews entry; check which ARN the message quotes.
6. Cause 4: fixture billing-get-billing-preferences-next-token-length, step task#3 — GetBillingPreferences with an unissued nextToken; compare $.message, $.fieldList[0].message and $.reason.
7. Cause 5: fixture billing-list-billing-view-segments-bounds-refused, step task#3 — ListBillingViewSegments with timeRange.beginDateInclusive in the future; expect message 'Start timestamp cannot be in the future', reason 'other', no fieldList.
8. Cause 6: fixture billing-redeem-credits-promo-code-refused, step task#1 — RedeemCredits with a promoCode containing a character the @pattern forbids; expect the constraint-violation sentence, observe the unredeemable-code sentence.
