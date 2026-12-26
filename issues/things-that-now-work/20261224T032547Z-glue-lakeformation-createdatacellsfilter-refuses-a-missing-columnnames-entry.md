Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__lakeformation.create-data-cells-filter-column-missing-from-table-rejected-until-glue-adds-it
Issue-Key: glue__lakeformation.create-data-cells-filter-column-missing-from-table-rejected-until-glue-adds-it|run#18|AssertionError|assert got == ("InvalidInputException", _MISSING), (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.lakeformation#AWSLakeFormation
Issue-Commit: afc168c906700287bfcb3de73f24da93b98e3a24

# glue__lakeformation: CreateDataCellsFilter refuses a missing ColumnNames entry with the exclude-list sentence instead of AWS's filter wording

> _Note: this issue was identified against the code base at commit `afc168c906700287bfcb3de73f24da93b98e3a24`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataCellsFilter

## Description
One net-new root cause on the Lake Formation data-cells-filter path: a message-text divergence on a refusal whose HTTP status (400) and error code (InvalidInputException) the emulator now gets right. ONE cause must be closed before this issue is submitted.

Cause 1 of 1 — CreateDataCellsFilter, given a TableData.ColumnNames entry the named Glue table does not have, is refused with the message AWS reserves for a bad ColumnWildcard.ExcludedColumnNames entry.
AWS: Smithy (com.amazonaws.lakeformation#CreateDataCellsFilter) models input TableData (@required, DataCellsFilter) and binds AccessDeniedException (403), AlreadyExistsException, EntityNotFoundException, InvalidInputException, OperationTimeoutException, ResourceNumberLimitExceededException (all 400) and InternalServiceException (500); the wording of the schema-validation refusal is recorded behavior only. The recording shows AWS words the two column lists DIFFERENTLY, each message entirely fixed text with no variable part (the offending column name is never echoed):
  - an INCLUDE list entry (TableData.ColumnNames) naming a column the table lacks -> HTTP 400, Error.Code=InvalidInputException, Error.Message="One or more columns in the filter does not exist."
  - an EXCLUDE list entry (TableData.ColumnWildcard.ExcludedColumnNames) naming a column the table lacks -> HTTP 400, Error.Code=InvalidInputException, Error.Message="One or more columns in the exclude columns list does not exist." (this is the wording pinned by the resolved issue 20261217T024533Z-lakeformation-lake-formation-data-cells-filter-ignores-excluded-column.md).
The surrounding behavior is already right and those assertions pass: the refused filter is not stored (GetDataCellsFilter answers EntityNotFoundException 'Entity Not Found'), and the identical request succeeds once Glue UpdateTable adds the column.
Emulator: answers HTTP 400 / InvalidInputException (code correct) with `One or more columns in the include columns list does not exist.` — an emulator-authored sentence built by mirroring the exclude-list wording onto the include list, which AWS does not use for either list.
Why: this message is the only detail distinguishing which of the two column lists a caller got wrong; a client (or a golden-output test, or a log-based alert) matching AWS's text sees an unknown sentence, cannot tell an include-list fault from an exclude-list fault, and schema-reconciliation code that keys on the message to decide whether to widen the table or prune the filter takes the wrong branch.
Fix: the message rendered by the CreateDataCellsFilter handler's schema validation for TableData.ColumnNames — a distinct constant for the include-list refusal ("One or more columns in the filter does not exist."), leaving the exclude-list constant untouched.
Traces: glue__lakeformation.create-data-cells-filter-column-missing-from-table-rejected-until-glue-adds-it. Related but not covering: the open issue 20261216T225108Z-glue-lakeformation-lake-formation-grants-are-not-enforced-in-glue.md covers filters being ACCEPTED against columns the table lacks (the emulator now refuses them) and owns a sibling check by its row-expression replay key; the include-list wording above is not pinned by it and stays wrong when it is closed.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 797/1018 passed. The failing check is listed under service heading 'glue__lakeformation' with NO 'OWNED by' owner and NO 'ALREADY FILED' marker.

[mismatch] glue__lakeformation.create-data-cells-filter-column-missing-from-table-rejected-until-glue-adds-it, check line 79:
  Setup: glue.create_database(DatabaseInput={'Name': db}); glue.create_table(DatabaseName=db, TableInput={'Name': 'accounts', 'TableType': 'EXTERNAL_TABLE', 'StorageDescriptor': {'Columns': [{'Name': 'account_id', 'Type': 'string'}, {'Name': 'tier', 'Type': 'string'}]}}); control filter over ['account_id','tier'] created and read back correctly.
  Request: lakeformation.create_data_cells_filter(TableData={'TableCatalogId': <account>, 'DatabaseName': db, 'TableName': 'accounts', 'Name': 'with_balance', 'ColumnNames': ['account_id', 'balance'], 'RowFilter': {'AllRowsWildcard': {}}}) — 'balance' is not a column of the table.
  Expected (AWS): HTTP 400, Error.Code='InvalidInputException', Error.Message='One or more columns in the filter does not exist.' (whole string fixed text).
  Actual (emulator): HTTP 400, Error.Code='InvalidInputException', Error.Message='One or more columns in the include columns list does not exist.'
  Replay line: `assert got == ("InvalidInputException", _MISSING)` -> AssertionError: a filter naming a column the table lacks answered ('InvalidInputException', 'One or more columns in the include columns list does not exist.').
  Assertions that pass after it would have run: get_data_cells_filter for the refused name -> ('EntityNotFoundException', 'Entity Not Found'), and the same create succeeding once glue.update_table adds 'balance'.

Model evidence (services/service-com-amazonaws-lakeformation-awslakeformation/smithy-model/com-amazonaws-lakeformation-awslakeformation.json): CreateDataCellsFilter input TableData @required -> DataCellsFilter; errors = [AccessDeniedException(403), AlreadyExistsException(400), EntityNotFoundException(400), InternalServiceException(500), InvalidInputException(400), OperationTimeoutException(400), ResourceNumberLimitExceededException(400)]; http POST /CreateDataCellsFilter.

## Steps to Reproduce
Boot the emulator built from this checkout and replay the check in trace_ids. Minimal repro:
1. glue.create_database(DatabaseInput={'Name': db}) and glue.create_table(DatabaseName=db, TableInput={'Name': 'accounts', 'TableType': 'EXTERNAL_TABLE', 'StorageDescriptor': {'Columns': [{'Name': 'account_id', 'Type': 'string'}, {'Name': 'tier', 'Type': 'string'}]}}).
2. lakeformation.create_data_cells_filter(TableData={'TableCatalogId': <account>, 'DatabaseName': db, 'TableName': 'accounts', 'Name': 'with_balance', 'ColumnNames': ['account_id', 'balance'], 'RowFilter': {'AllRowsWildcard': {}}}) and read Error.Code/Error.Message. Expected 400 InvalidInputException 'One or more columns in the filter does not exist.'; observed 'One or more columns in the include columns list does not exist.'
3. Regression guard for the other list, which must keep its own wording: create a filter with TableData.ColumnWildcard={'ExcludedColumnNames': ['not_a_column']} — that must still answer 400 InvalidInputException 'One or more columns in the exclude columns list does not exist.'
4. Confirm the rest of the check still holds: get_data_cells_filter for the refused name answers 400 EntityNotFoundException 'Entity Not Found', and after glue.update_table adds a 'balance' column the identical create succeeds and reads back ColumnNames ['account_id','balance'].
