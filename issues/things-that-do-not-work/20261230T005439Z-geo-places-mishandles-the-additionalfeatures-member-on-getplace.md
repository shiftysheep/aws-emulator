Issue-Source: trace-sweep-divergence
Issue-Trace: get-place-additional-features-count-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-place-additional-features-count-rejected suggest-additional-features-count-bounds
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places|GetPlace|2xx->2xx|$.Phonemes.Address.Locality
Issue-Key: geo-places|GetPlace|2xx->2xx|$.Phonemes.Address.Region
Issue-Key: geo-places|GetPlace|2xx->2xx|$.Phonemes.Address.SubRegion
Issue-Key: geo-places|Suggest|2xx->2xx|$.ResultItems[*].Place.AccessPoints
Issue-Key: geo-places|Suggest|2xx->2xx|$.ResultItems[*].Place.CrossReferences
Issue-Key: geo-places|GetPlace|4xx->4xx|$.fieldList[*]
Issue-Related: 20261229T151115Z-geo-places-pricingbucket-tier-and-additionalfeatures-projection-are.md
Issue-Related: 20261229T151115Z-geo-places-validationexception-length-constraint-messages-reworded-must.md
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: fc6038e2c4846de9d58d6b5e6f77bcb1d9c30365

# geo-places mishandles the AdditionalFeatures member on GetPlace and Suggest

> _Note: this issue was identified against the code base at commit `fc6038e2c4846de9d58d6b5e6f77bcb1d9c30365`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPlace

## Description
Three causes, one subject: the AdditionalFeatures member of GetPlace and Suggest. On the success path the emulator accepts the member and then ignores it — neither projecting the extra result members it selects nor charging the request in the feature tier the x-amz-geo-pricing-bucket header announces. On the refusal path it over-reports, refusing an over-length list on a second rule AWS never evaluates. All three causes must be closed.

=== Cause 1 of 3: GetPlace ignores the Phonemes additional feature and announces the base tier ===
AWS: Smithy — GetPlaceRequest$AdditionalFeatures targets GetPlaceAdditionalFeatureList (@length min 1, max 6, @uniqueItems) and selects extra response members; GetPlaceResponse$Phonemes targets PhonemeDetails, whose $Address is an AddressComponentPhonemes carrying a PhonemeTranscription list (Value/Language/Preferred) per address component. GetPlaceResponse$PricingBucket is @required and bound to @httpHeader x-amz-geo-pricing-bucket; the model enumerates no tier tokens, so the token is recorded behavior only: a GetPlace call that asks for additional features is charged in the higher tier and the header reads 'Advanced'. Recorded: a GetPlace with Phonemes requested answers HTTP 200 with Phonemes.Address.Region, Phonemes.Address.SubRegion and Phonemes.Address.Locality each populated with per-language transcriptions, and the header 'Advanced'.
Emulator: HTTP 200, but Phonemes.Address.Region, .SubRegion and .Locality are all absent and the header reads 'Core' — the flat per-operation tier.
Why: a client that asks for pronunciations (voice guidance, screen readers) gets a success response silently missing them — no error and no indication the feature was dropped — and the call is attributed to the base tier, so cost reporting built on the header is wrong.
Fix: GetPlace's handler — the AdditionalFeatures projection onto the response (the Phonemes branch) — plus the service state's pricing-tier resolution, which must take the requested features into account instead of keying on the operation name alone.
Traces: get-place-additional-features-count-rejected#task#2 (fixture get-place-additional-features-count-rejected, step task#2). Related: the open issue 20261229T151115Z-geo-places-pricingbucket-tier-and-additionalfeatures-projection-are.md files the same tier-resolution root cause for Autocomplete, GetPlace/IntendedUse 'Stored', ReverseGeocode and Suggest, but carries neither this step nor the Phonemes projection.

=== Cause 2 of 3: Suggest ignores the Access and CrossReferences additional features and announces the wrong tier ===
AWS: Smithy — SuggestRequest$AdditionalFeatures targets SuggestAdditionalFeatureList (@length min 1, max 5, @uniqueItems); SuggestPlaceResult$AccessPoints (AccessPointList 0..100) and SuggestPlaceResult$CrossReferences (CrossReferenceList 0..100) are the members those features select — the model documents CrossReferences as "Requires the CrossReferences additional feature to be enabled". SuggestResponse$PricingBucket is @required/@httpHeader x-amz-geo-pricing-bucket; the tier token is recorded behavior only: a feature-bearing Suggest is charged 'Advanced'.
Emulator: HTTP 200 with the suggestion present but ResultItems[0].Place.AccessPoints and ResultItems[0].Place.CrossReferences both absent, and the header reads 'Label' — Suggest's flat per-operation tier.
Why: a client asking for access points (routing to a venue's entrance) or supplier cross-references (joining the place to third-party ids) receives neither, with nothing in the response saying so, and the call is booked in the wrong tier.
Fix: Suggest's handler — the AdditionalFeatures projection onto SuggestResultItem$Place (the AccessPoints and CrossReferences branches) — plus the same feature-aware pricing-tier resolution in the service state.
Traces: suggest-additional-features-count-bounds#task#1.

=== Cause 3 of 3: GetPlace refuses an over-length AdditionalFeatures list on an extra uniqueItems rule ===
AWS: Smithy — GetPlaceAdditionalFeatureList is @length(min 1, max 6) with @uniqueItems; a list that exceeds the max by repeating a value is refused 400 ValidationException on the LENGTH bound alone. The message's fixed text is "'<member>' must have length at most <N>"; the only variable parts are the member path ('AdditionalFeatures') and the bound (6), both taken from the request's member and the model's constraint. FieldList holds exactly ONE ValidationExceptionField for that member, whose message is the same sentence, and top-level Message holds exactly that one sentence.
Emulator: status 400 and fieldList[0].name match, but the top-level message is the semicolon-joined "'AdditionalFeatures' must have a length of at most 6; 'AdditionalFeatures' must not contain duplicate values" and fieldList carries a SECOND entry {name:'AdditionalFeatures', message:"'AdditionalFeatures' must not contain duplicate values"}.
Why: a client that renders FieldList per member shows two errors for one member and a rule the service never enforced; code keyed on the entry count or the message text diverges from production.
Fix: the service's shared input-validation layer — the @uniqueItems check that runs beside the @length check for GetPlace, and the message composer that semicolon-joins every violation found; it must report only the violation AWS refuses on.
Traces: get-place-additional-features-count-rejected#task#3. Related: 20261229T151115Z-geo-places-appends-a-uniqueitems-duplicate-values-violation.md files this same fault for Autocomplete, ReverseGeocode and Suggest but not GetPlace and does not carry this step; the reworded 'must have a length of at most N' half is the subject of 20261229T151115Z-geo-places-validationexception-length-constraint-messages-reworded-must.md.

## Evidence
Cause 1 (get-place-additional-features-count-rejected#task#2, HTTP 200 expected and returned): expected $.Phonemes.Address.Region = [{'Value','Language','Preferred'} per language], $.Phonemes.Address.SubRegion and $.Phonemes.Address.Locality likewise populated, and header x-amz-geo-pricing-bucket 'Advanced'; actual all three members None and the header 'Core'. (The recorded transcription strings and language tags are the fixture's catalog data; the requirement is that the requested feature populates the members and selects the higher tier.)
Cause 2 (suggest-additional-features-count-bounds#task#1, HTTP 200 expected and returned): expected $.ResultItems[0].Place.AccessPoints = [{Position: [...]}] and $.ResultItems[0].Place.CrossReferences = [{Source, SourcePlaceId, (SourceCategories)}...], header 'Advanced'; actual both members None and header 'Label'.
Cause 3 (get-place-additional-features-count-rejected#task#3, HTTP 400 expected and returned, reason and fieldList[0].name matching): expected $.message and $.fieldList[0].message both "'AdditionalFeatures' must have length at most 6" with no $.fieldList[1]; actual $.message "'AdditionalFeatures' must have a length of at most 6; 'AdditionalFeatures' must not contain duplicate values", $.fieldList[0].message "'AdditionalFeatures' must have a length of at most 6", and an extra $.fieldList[1] = {'name': 'AdditionalFeatures', 'message': "'AdditionalFeatures' must not contain duplicate values"}.
Source under services/service-com-amazonaws-geoplaces-placesservice/src: the per-operation pricing table and pricing_bucket in state.rs resolve the header from the operation name (and an "<operation>/Storage" variant) only; the GetPlace and Suggest handlers under ops/ read AdditionalFeatures without projecting it; the ValidationException composer in state.rs joins all violations it finds.

## Steps to Reproduce
1. Boot the emulator and point a geo-places client at it.
2. Cause 1: client.get_place(PlaceId=<a handle from a Geocode/SearchText result>, AdditionalFeatures=["Phonemes"]) -> observe Phonemes absent from the response and x-amz-geo-pricing-bucket 'Core' instead of 'Advanced'.
3. Cause 2: client.suggest(QueryText=<a POI prefix>, AdditionalFeatures=["Access","CrossReferences"]) -> observe ResultItems[0].Place with no AccessPoints and no CrossReferences, and the header 'Label' instead of 'Advanced'.
4. Cause 3: client.get_place(PlaceId=<handle>, AdditionalFeatures=[<7 entries containing a repeat>]) -> observe a 400 whose Message is semicolon-joined and whose FieldList has two entries for AdditionalFeatures.
5. Or replay the fixture steps named in Issue-Trace/Issue-Step and in trace_ids.
