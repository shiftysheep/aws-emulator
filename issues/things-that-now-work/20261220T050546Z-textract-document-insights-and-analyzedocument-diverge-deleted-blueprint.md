Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.start-document-insights-deleted-blueprint-rejected textract.start-document-insights-output-prefix-write-denied-rejected textract.analyze-document-combined-features-tables-and-forms
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.start-document-insights-deleted-blueprint-rejected|run#15|AssertionError|assert refused == (
Issue-Key: textract.start-document-insights-output-prefix-write-denied-rejected|run#29|AssertionError|assert "4471" in str(result["inference_result"].get("BinCode")), (
Issue-Key: textract.analyze-document-combined-features-tables-and-forms|run#14|AssertionError|assert any(expected in t for t in cell_texts), (
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: 90a6dcb45e82cd3397771ce9b37993129509b954

# Textract document-insights and AnalyzeDocument diverge: deleted blueprint answered ResourceNotFoundException instead of AccessDeniedException, blueprint inference returns null properties, and table-cell OCR misreads glyphs

> _Note: this issue was identified against the code base at commit `90a6dcb45e82cd3397771ce9b37993129509b954`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDocumentInsights

## Description
Three net-new defects in the Textract data plane, all reached from the behavioral suite. (Related open issues exist but cover none of these: 20261216T202127Z-textract-control-plane-refusals-carry-emulator-authored-message.md covers only Get/List/Delete Blueprint, GetDocumentInsights and Get/UpdateProject message TEXT, not StartDocumentInsights' error CODE; 20261216T202127Z-textract-document-results-diverge-insights-output-uri-is.md covers the insights output URI and the FORMS KEY_VALUE_SET structure, not the inference_result content nor the table-cell OCR; 20261217T001429Z-textract-document-plane-multi-page-tiffs-are-read.md owns the TIFF/LAYOUT checks, not these.)

Cause 1 of 3: StartDocumentInsights naming a DELETED blueprint is refused with the wrong error class and message.
AWS: Smithy: StartDocumentInsights models both AccessDeniedException and ResourceNotFoundException (errorKind client, httpError 400); StartDocumentInsightsRequest$Blueprints is a BlueprintItems list (@length 0..1000). The model does not fix the message, so recorded behavior only: a blueprint ARN the caller may not use — including one that was deleted — is answered as an authorization refusal, HTTP 400 with error code AccessDeniedException and Message "Not authorized to use the blueprint or it does not exist." That sentence is ENTIRELY FIXED TEXT for this error class: it deliberately names no ARN, so a caller cannot probe existence. AWS does NOT disclose the blueprint's absence with a not-found code on this operation (GetBlueprint, where the caller already owns the ARN, is the operation that answers ResourceNotFoundException / "The requested blueprint was not found." — and the emulator does that correctly, that assertion in the same check passes).
Emulator: answers HTTP 400 with code ResourceNotFoundException and Message "The requested blueprint was not found." — it reuses the GetBlueprint not-found refusal for the start path.
Why: a client that distinguishes an authorization failure from a missing resource routes this refusal wrongly: it retries or re-creates the blueprint on what AWS reports as a permissions problem, and error handlers keyed on AccessDeniedException (or on the fixed sentence) never fire. It also turns a deliberately non-disclosing refusal into an existence oracle.
Fix: StartDocumentInsights' handler/validation — the blueprint-resolution branch must raise AccessDeniedException with the authorization sentence for a blueprint ARN that does not resolve (or is not usable), instead of delegating to the shared blueprint-not-found refusal.
Traces: textract.start-document-insights-deleted-blueprint-rejected.

Cause 2 of 3: a SUCCEEDED document-insights job extracts nothing — every explicit blueprint property comes back null in the result object.
AWS: Smithy: StartDocumentInsights takes Blueprints and writes results to the OutputConfiguration S3 location; GetDocumentInsights reports Status SUCCEEDED when the extraction completed. The result object's JSON body is recorded behavior only: the job writes a job-metadata object whose output_metadata[0].segment_metadata[0].custom_path names a per-segment result object, and that result carries matched_blueprint.arn (the blueprint used) plus inference_result keyed by the blueprint schema's property names, each holding the value read off the page. For a schema property described as "The code printed after the words Bin code" against a page printing "Bin code: <code>", inference_result.<Property> is that printed code (the property names come from the submitted schema; the value comes from the document — never a literal from one run).
Emulator: the job reaches SUCCEEDED, writes both objects and names the right matched_blueprint.arn, but the result's inference_result has the schema's property present with value null — no property is ever extracted from the document.
Why: the whole point of a blueprint job is the extracted fields; a client reading inference_result gets nulls and concludes the document had no such field, so any downstream mapping, validation or persistence of the extracted values fails on a job the API reports as fully SUCCEEDED (a silent data loss, not a visible error).
Fix: the document-insights job runner — the blueprint inference step that fills inference_result from the page's recognized text for each explicit schema property, and the serializer of the per-segment result object.
Traces: textract.start-document-insights-output-prefix-write-denied-rejected (the check's AccessDeniedException refusal for the write-denied prefix, the .s3_access_check object and the SUCCEEDED control job all pass; only the extracted property is null).

Cause 3 of 3: AnalyzeDocument's table-cell OCR misrecognizes glyphs, so a CELL's child WORDs spell something other than what the page draws.
AWS: Smithy: AnalyzeDocument "[a]nalyzes an input document for relationships between detected items" and returns Blocks; with FeatureTypes [TABLES, FORMS] a rendered grid yields a TABLE block whose CHILD CELL blocks each have CHILD WORD blocks whose Text is the text drawn in that cell, character for character (header words and data words alike).
Emulator: the TABLE, the CELL grid and the KEY_VALUE_SET pair are produced, but the recognized characters are wrong for some cells: a cell drawing the word "Item" reads back as "IWM" (two glyphs collapsed into one and a letter substituted), while the neighbouring cells of the same render come back correctly. The same character-recognition fault is reported for DetectDocumentText (20261215T024552Z, 20261030T113700Z) and for AnalyzeDocument LINE text (20261216T202127Z-textract-document-results-diverge-...); none of those covers the TABLES cell path, so this is filed as its own cause.
Why: a client doing table extraction gets a corrupted header/field name and cannot key its columns, so the parsed table is unusable even though the grid geometry is right.
Fix: the glyph/word recognition the AnalyzeDocument handler runs over the rendered page before it assembles CELL child WORD blocks.
Traces: textract.analyze-document-combined-features-tables-and-forms.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against the emulator, 58/78 passed; these three checks are the net-new failures under ### textract.

- textract.start-document-insights-deleted-blueprint-rejected — AssertionError: starting a job with the deleted blueprint answered ('ResourceNotFoundException', 'The requested blueprint was not found.'); expected ('AccessDeniedException', 'Not authorized to use the blueprint or it does not exist.'). The preceding GetBlueprint assertion — ('ResourceNotFoundException', 'The requested blueprint was not found.') — passed, so only the start path's classification diverges.

- textract.start-document-insights-output-prefix-write-denied-rejected — AssertionError: BinCode extracted: {'BinCode': None}. The check asserts the schema property extracted from a page printing "Bin code: QX-4471" contains the printed code; the emulator's per-segment result object has inference_result {'BinCode': None}. Everything before it passed: the write-denied prefix was refused with ('AccessDeniedException', 'Access Denied. Check S3 URIs and read/write permissions.'), the allowed prefix got its .s3_access_check object and job metadata, the job ended SUCCEEDED and matched_blueprint.arn named the right blueprint.

- textract.analyze-document-combined-features-tables-and-forms — AssertionError: expected a table cell containing 'ITEM' rendered into the grid, got ['IWM', 'PRICE', 'WIDGET', '10.00'] (cell texts are the uppercased join of each CELL's child WORD Text). The page draws a 2x2 grid with header cells "Item"/"Price" and data cells "Widget"/"10.00"; three of four read back correctly, "Item" reads as "IWM".

Smithy consulted: textract StartDocumentInsights (errors AccessDeniedException, ResourceNotFoundException, ValidationException, InvalidParameterException — all client/400), GetDocumentInsights (Status required, OutputConfiguration), AnalyzeDocument (Document + FeatureTypes required, Blocks output).

## Steps to Reproduce
1. Cause 1: create two blueprints, DeleteBlueprint one of them, confirm GetBlueprint on it answers ResourceNotFoundException, then call StartDocumentInsights with Blueprints=[{BlueprintArn: <deleted arn>}] and an S3 input/output — the emulator answers ResourceNotFoundException "The requested blueprint was not found." where AWS answers AccessDeniedException "Not authorized to use the blueprint or it does not exist." (replay textract.start-document-insights-deleted-blueprint-rejected).
2. Cause 2: create a blueprint whose schema has one explicit string property, put a one-page PDF printing that property's labelled value into S3, StartDocumentInsights against it, poll GetDocumentInsights to SUCCEEDED, read the job-metadata object, follow output_metadata[0].segment_metadata[0].custom_path and inspect inference_result — the property is present with value null instead of the printed value (replay textract.start-document-insights-output-prefix-write-denied-rejected).
3. Cause 3: render a PNG containing a 2x2 bordered grid with cells "Item", "Price", "Widget", "10.00" plus a "Name: ..." line, call AnalyzeDocument with Document.Bytes and FeatureTypes=["TABLES","FORMS"], then join each CELL's child WORD Text — the "Item" cell reads "IWM" (replay textract.analyze-document-combined-features-tables-and-forms).
